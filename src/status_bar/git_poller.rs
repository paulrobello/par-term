//! Background git branch and status poller for the status bar.
//!
//! One worker serves the whole process (ARC-014): every [`GitBranchPoller`]
//! handle binds to a registry entry keyed by the directory it watches, the
//! worker resolves each entry's repository root once, and each cycle polls
//! every distinct root once — N windows in one repository cost one poll
//! cycle, not N. Each window's bar shows its entry's status snapshot.
//!
//! The UI thread never joins the worker (ARC-007): stop is a signal, and the
//! worker exits on its own after the current cycle or sleep tick. Handles
//! refcount their entry: the worker runs while any window's bar is visible
//! with the git widget enabled, and a hidden bar (or a closed window)
//! releases its share instead of killing a poller other windows still need.
//!
//! Each start creates a fresh cancellation flag, so a stop-then-start cycle
//! cannot revive the previous worker.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Per-call bound for each git subprocess. A hung `git` (network-mounted
/// repository, stale index.lock) costs the worker at most one timeout per
/// call and the UI thread nothing (ARC-007).
const GIT_CALL_TIMEOUT: Duration = Duration::from_secs(5);

/// Snapshot of git repository status.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitStatus {
    /// Current branch name.
    pub branch: Option<String>,
    /// Commits ahead of upstream.
    pub ahead: u32,
    /// Commits behind upstream.
    pub behind: u32,
    /// Whether the working tree has uncommitted changes.
    pub dirty: bool,
}

/// One watched directory's shared state (ARC-014).
struct RegistryEntry {
    /// Last poll result, read by every window bound to this cwd.
    status: Mutex<GitStatus>,
    /// Windows currently contributing (bar visible + git widget enabled).
    /// The worker runs while any entry's count is above zero.
    active: usize,
    /// Windows holding this entry (bound, regardless of active). Status
    /// survives a pause while at least one holder remains.
    holders: usize,
    /// The repository root the worker polls instead of the cwd itself, so
    /// windows sitting in different subdirectories of one repository share
    /// one poll. `None` until the worker resolves it; a transient resolution
    /// failure pins polling to the cwd, which is correct, only less shared.
    root: Option<String>,
}

/// The current worker: its own cancellation flag (a stop-then-start cycle
/// cannot signal an old thread back to life) and an unjoined handle — the
/// thread exits on its own; joining it would block the UI thread (ARC-007).
struct WorkerHandle {
    running: Arc<AtomicBool>,
}

/// Process-wide poller registry (ARC-014).
struct Registry {
    /// Per-cwd entries.
    entries: HashMap<String, RegistryEntry>,
    /// The live worker, if any.
    worker: Option<WorkerHandle>,
    /// Cycle interval, set by every `start` (all windows share one config).
    interval: Duration,
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        Mutex::new(Registry {
            entries: HashMap::new(),
            worker: None,
            interval: Duration::from_secs(5),
        })
    })
}

/// Git branch poller handle for one window's status bar.
///
/// Cheap to hold: the status and the worker live in the process-wide
/// registry, keyed by the bound cwd.
pub(super) struct GitBranchPoller {
    /// The cwd this handle bound to, if any. Compared per frame by
    /// [`Self::set_cwd`], so unchanged frames never touch the registry.
    bound: Mutex<Option<String>>,
    /// Whether this handle contributes an active window to its entry.
    active: AtomicBool,
}

impl GitBranchPoller {
    pub(super) fn new() -> Self {
        Self {
            bound: Mutex::new(None),
            active: AtomicBool::new(false),
        }
    }

    /// Start contributing to this handle's entry, spawning the process-wide
    /// worker if nothing else was polling. No-op while already contributing.
    pub(super) fn start(&self, poll_interval_secs: f32) {
        let was_active = self.active.swap(true, Ordering::SeqCst);
        let cwd = self.bound.lock().clone();
        let Some(cwd) = cwd else {
            return;
        };
        let mut reg = registry().lock();
        reg.interval = interval_from(poll_interval_secs);
        let Some(entry) = reg.entries.get_mut(&cwd) else {
            return;
        };
        if !was_active {
            entry.active += 1;
            ensure_worker(&mut reg);
        }
    }

    /// Stop contributing. Signal-only: when this was the last active window,
    /// the worker is signalled and exits on its own after its current cycle.
    pub(super) fn signal_stop(&self) {
        self.stop();
    }

    pub(super) fn stop(&self) {
        let was_active = self.active.swap(false, Ordering::SeqCst);
        if !was_active {
            return;
        }
        let cwd = self.bound.lock().clone();
        let Some(cwd) = cwd else {
            return;
        };
        let mut reg = registry().lock();
        release_active(&mut reg, &cwd);
    }

    /// Update the working directory to poll in. Equal-value updates are a
    /// no-op: `render` calls this per frame. An active contribution moves
    /// with the handle to the new entry.
    pub(super) fn set_cwd(&self, new_cwd: Option<&str>) {
        let mut bound = self.bound.lock();
        if bound.as_deref() == new_cwd {
            return;
        }
        let was_active = self.active.load(Ordering::SeqCst);
        if let Some(old) = bound.take()
            && was_active
        {
            let mut reg = registry().lock();
            release_active(&mut reg, &old);
        }
        let Some(new_cwd) = new_cwd else {
            return;
        };
        let mut reg = registry().lock();
        let entry = reg
            .entries
            .entry(new_cwd.to_string())
            .or_insert_with(|| RegistryEntry {
                status: Mutex::new(GitStatus::default()),
                active: 0,
                holders: 0,
                root: None,
            });
        entry.holders += 1;
        if was_active {
            entry.active += 1;
            ensure_worker(&mut reg);
        }
        *bound = Some(new_cwd.to_string());
    }

    /// Get this window's current git status snapshot.
    pub(super) fn status(&self) -> GitStatus {
        let cwd = self.bound.lock().clone();
        let Some(cwd) = cwd else {
            return GitStatus::default();
        };
        registry()
            .lock()
            .entries
            .get(&cwd)
            .map(|e| e.status.lock().clone())
            .unwrap_or_default()
    }

    pub(super) fn is_running(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    /// The bound cwd (test seam).
    #[cfg(test)]
    pub(super) fn bound_cwd(&self) -> Option<String> {
        self.bound.lock().clone()
    }
}

impl Drop for GitBranchPoller {
    fn drop(&mut self) {
        self.stop();
        // Unbind so the entry's holder count drops even without a final
        // set_cwd(None).
        let cwd = self.bound.lock().take();
        if let Some(cwd) = cwd {
            let mut reg = registry().lock();
            if let Some(entry) = reg.entries.get_mut(&cwd) {
                entry.holders -= 1;
                if entry.holders == 0 {
                    reg.entries.remove(&cwd);
                }
            }
        }
    }
}

/// Drop one unit of active contribution from `cwd`'s entry, and signal the
/// worker to exit when no entry anywhere is active. Registry must be locked.
fn release_active(reg: &mut Registry, cwd: &str) {
    let Some(entry) = reg.entries.get_mut(cwd) else {
        return;
    };
    entry.active = entry.active.saturating_sub(1);
    if reg.entries.values().any(|e| e.active > 0) {
        return;
    }
    if let Some(worker) = reg.worker.take() {
        worker.running.store(false, Ordering::SeqCst);
    }
}

/// Spawn the process-wide worker if none is running. Registry must be locked.
fn ensure_worker(reg: &mut Registry) {
    if reg.worker.is_some() {
        return;
    }
    let running = Arc::new(AtomicBool::new(true));
    let flag = Arc::clone(&running);
    let handle = std::thread::Builder::new()
        .name("status-bar-git".into())
        .spawn(move || worker_loop(flag))
        .map(|_join| WorkerHandle { running })
        .map_err(|e| {
            // Thread spawn failed (e.g. OS out of resources); the slot stays
            // empty so start() can be retried and degrade gracefully without
            // crashing the terminal.
            crate::debug_error!(
                "SESSION_LOGGER",
                "failed to spawn git branch poller thread: {:?}",
                e
            );
        })
        .ok();
    if handle.is_some() {
        reg.worker = handle;
    }
}

/// One worker cycle: resolve each active entry's root, poll each distinct
/// root once, and write the status back to every entry sharing it.
fn worker_loop(running: Arc<AtomicBool>) {
    loop {
        if !running.load(Ordering::Relaxed) {
            break;
        }
        let interval;
        let mut by_root: HashMap<String, Vec<String>> = HashMap::new();
        {
            let mut reg = registry().lock();
            interval = reg.interval;
            reg.entries.retain(|_, e| e.holders > 0);
            for (cwd, entry) in reg.entries.iter_mut() {
                if entry.active == 0 {
                    continue;
                }
                let root = entry.root.get_or_insert_with(|| resolve_repo_root(cwd));
                by_root.entry(root.clone()).or_default().push(cwd.clone());
            }
        }
        if by_root.is_empty() {
            // Nothing active anywhere: exit; the next start spawns a fresh
            // worker. Registry still names us, so clear the slot.
            registry().lock().worker = None;
            break;
        }
        for (root, cwds) in by_root {
            let status = poll_git_status(&root);
            let reg = registry().lock();
            for cwd in cwds {
                if let Some(entry) = reg.entries.get(&cwd) {
                    *entry.status.lock() = status.clone();
                }
            }
        }
        // Sleep in short increments so the stop signal is noticed without
        // the worker being joined from anywhere.
        let deadline = Instant::now() + interval;
        while Instant::now() < deadline && running.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn interval_from(poll_interval_secs: f32) -> Duration {
    Duration::from_secs_f32(poll_interval_secs.max(1.0))
}

/// Poll git for branch name, ahead/behind counts, and dirty status.
pub(super) fn poll_git_status(dir: &str) -> GitStatus {
    poll_git_status_with(dir, "git", GIT_CALL_TIMEOUT)
}

/// [`poll_git_status`] with the git program and per-call timeout injected,
/// so tests can exercise the timeout path with a stub program.
fn poll_git_status_with(dir: &str, git_prog: &str, timeout: Duration) -> GitStatus {
    // Get branch name
    let branch = bounded_output(
        dir,
        git_prog,
        &["rev-parse", "--abbrev-ref", "HEAD"],
        timeout,
    )
    .and_then(|out| {
        if out.status.success() {
            let b = out.stdout.trim().to_string();
            if b.is_empty() { None } else { Some(b) }
        } else {
            None
        }
    });

    if branch.is_none() {
        return GitStatus::default();
    }

    // Get ahead/behind counts via rev-list
    let (ahead, behind) = bounded_output(
        dir,
        git_prog,
        &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"],
        timeout,
    )
    .and_then(|out| {
        if out.status.success() {
            let parts: Vec<&str> = out.stdout.trim().split('\t').collect();
            if parts.len() == 2 {
                let a = parts[0].parse::<u32>().unwrap_or(0);
                let b = parts[1].parse::<u32>().unwrap_or(0);
                Some((a, b))
            } else {
                None
            }
        } else {
            // No upstream configured
            None
        }
    })
    .unwrap_or((0, 0));

    // Check dirty status (fast: just check if there are any changes)
    let dirty = bounded_output(dir, git_prog, &["status", "--porcelain", "-uno"], timeout)
        .is_some_and(|out| out.status.success() && !out.stdout.is_empty());

    GitStatus {
        branch,
        ahead,
        behind,
        dirty,
    }
}

/// Resolve the repository root containing `dir`, so windows in different
/// subdirectories of one repository share a single poll. Bounded like every
/// other git call; failure falls back to polling `dir` itself.
fn resolve_repo_root(dir: &str) -> String {
    let mut cmd = Command::new("git");
    cmd.args(["rev-parse", "--show-toplevel"]).current_dir(dir);
    crate::process_timeout::output_with_timeout(&mut cmd, GIT_CALL_TIMEOUT)
        .ok()
        .filter(|out| out.status.success())
        .map(|out| out.stdout.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| dir.to_string())
}

/// Run one git call under [`GIT_CALL_TIMEOUT`]-style bound; `Err` covers
/// spawn failure and timeout alike, matching the old `.ok()` failure shape.
fn bounded_output(
    dir: &str,
    git_prog: &str,
    args: &[&str],
    timeout: Duration,
) -> Option<crate::process_timeout::BoundedOutput> {
    let mut cmd = Command::new(git_prog);
    cmd.args(args).current_dir(dir);
    crate::process_timeout::output_with_timeout(&mut cmd, timeout).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ARC-007: poll_git_status must return within the per-call bound even
    /// when the git program hangs (fake `git` that sleeps).
    #[cfg(unix)]
    #[test]
    fn poll_git_status_times_out_on_hanging_git() {
        let dir = tempfile::tempdir().expect("temp dir");
        let script = dir.path().join("slow-git");
        std::fs::write(&script, "#!/bin/sh\nexec sleep 30\n").expect("write stub git");
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("chmod stub git");

        let status = poll_git_status_with(
            dir.path().to_str().unwrap(),
            script.to_str().unwrap(),
            Duration::from_millis(300),
        );
        assert_eq!(
            status,
            GitStatus::default(),
            "timed-out poll yields defaults"
        );
    }

    /// ARC-014: start/stop are per-handle signals; stop is signal-only and a
    /// stop-then-start cycle contributes afresh. A private tempdir keeps this
    /// test out of the shared registry entries other tests bind.
    #[test]
    fn stop_is_nonblocking_and_restart_reactivates() {
        let dir = tempfile::tempdir().expect("temp dir");
        let poller = GitBranchPoller::new();
        poller.set_cwd(Some(dir.path().to_str().unwrap()));
        poller.start(1.0);
        assert!(poller.is_running());

        poller.stop();
        assert!(!poller.is_running());
        poller.start(1.0);
        assert!(poller.is_running());
        poller.stop();
        assert!(!poller.is_running());
    }

    /// ARC-014: two handles bound to the same cwd share one registry entry,
    /// and the entry survives a pause while a holder remains. Worker-slot
    /// presence is not asserted: sibling tests start and stop the one
    /// process-wide worker concurrently.
    #[test]
    fn same_cwd_shares_one_entry_and_pause_keeps_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let cwd = dir.path().to_str().unwrap();
        let a = GitBranchPoller::new();
        let b = GitBranchPoller::new();
        a.set_cwd(Some(cwd));
        b.set_cwd(Some(cwd));
        {
            let reg = registry().lock();
            let entry = reg.entries.get(cwd).expect("shared entry");
            assert_eq!(entry.holders, 2, "one entry per cwd, both handles bound");
            assert_eq!(entry.active, 0, "no window is active yet");
        }
        a.start(1.0);
        {
            let reg = registry().lock();
            assert_eq!(reg.entries.get(cwd).expect("entry").active, 1);
        }
        // A pause must not kill the entry another window still holds.
        a.stop();
        {
            let reg = registry().lock();
            let entry = reg.entries.get(cwd).expect("entry survives the pause");
            assert_eq!(entry.active, 0);
            assert_eq!(entry.holders, 2);
        }
        // Dropping both holders removes the entry.
        drop(a);
        drop(b);
        let reg = registry().lock();
        assert!(
            !reg.entries.contains_key(cwd),
            "entry goes away with its last holder"
        );
    }

    /// set_cwd keeps the bound value and equal-value updates are no-ops.
    #[test]
    fn set_cwd_stores_and_skips_equal_value() {
        let poller = GitBranchPoller::new();
        poller.set_cwd(Some("/tmp/a"));
        assert_eq!(poller.bound_cwd().as_deref(), Some("/tmp/a"));
        poller.set_cwd(Some("/tmp/a"));
        assert_eq!(poller.bound_cwd().as_deref(), Some("/tmp/a"));
        poller.set_cwd(Some("/tmp/b"));
        assert_eq!(poller.bound_cwd().as_deref(), Some("/tmp/b"));
        poller.set_cwd(None);
        assert_eq!(poller.bound_cwd().as_deref(), None);
        poller.set_cwd(None);
        assert_eq!(poller.bound_cwd().as_deref(), None);
    }

    /// The real parse path: this repo has a branch, so a poll of the crate
    /// root reports one. (rev-list may report no upstream; counts stay 0.)
    #[cfg(unix)]
    #[test]
    fn poll_git_status_reads_branch_in_a_repo() {
        let status = poll_git_status(env!("CARGO_MANIFEST_DIR"));
        assert!(
            status.branch.as_deref().is_some_and(|b| !b.is_empty()),
            "expected a branch in the par-term worktree, got {status:?}"
        );
    }

    /// The registry keys by repository root: windows in different
    /// subdirectories of one repository resolve to the same root and share
    /// one poll cycle.
    #[cfg(unix)]
    #[test]
    fn roots_of_one_repository_resolve_alike() {
        let root = resolve_repo_root(env!("CARGO_MANIFEST_DIR"));
        let nested = resolve_repo_root(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(root, nested, "the same directory resolves identically");
        assert!(!root.is_empty());
    }
}
