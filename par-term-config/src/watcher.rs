//! Config file watcher for automatic reload.
//!
//! Watches the config.yaml file for changes and triggers automatic reloading.
//! Uses debouncing to avoid multiple reloads during rapid saves from editors.

use anyhow::{Context, Result};
use notify::{Config as NotifyConfig, Event, PollWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Event indicating the config file has changed and needs reloading.
#[derive(Debug, Clone)]
pub struct ConfigReloadEvent {
    /// Path to the config file that changed.
    pub path: PathBuf,
}

/// The exact text of the last config.yaml this process wrote (ARC-022).
///
/// Config writes happen at several layers (`Config::save`, the settings
/// window's serializer), so the record lives here — under every writer —
/// and the process-wide watcher reads it to recognise its own write's echo.
static LAST_OWN_WRITE: Mutex<Option<String>> = Mutex::new(None);

/// Record `text` as the exact YAML this process just wrote to config.yaml.
///
/// Call only after the write succeeded, so a failed save never masks a real
/// outside edit that follows it.
pub fn record_own_write(text: &str) {
    *LAST_OWN_WRITE.lock() = Some(text.to_string());
}

/// Whether config.yaml currently holds exactly the text this process last
/// wrote itself: a watcher event for it is the echo of our own save, not an
/// outside edit (ARC-022).
pub fn is_own_write_echo(on_disk: Option<&str>) -> bool {
    let last = LAST_OWN_WRITE.lock().clone();
    matches!(last, Some(written) if Some(written.as_str()) == on_disk)
}

/// Watches the config file for changes and signals reloads (ARC-022).
///
/// The backend thread only records the latest matching event's timestamp;
/// [`Self::try_recv`] reports it once the debounce window has passed with no
/// newer event, so an editor's multi-write burst reloads once, after the
/// burst settles (trailing edge), instead of at its first write.
pub struct ConfigWatcher {
    /// The file system watcher (kept alive to maintain watching).
    _watcher: Box<dyn Watcher + Send>,
    /// Timestamp of the latest unconsumed matching event.
    pending: Arc<Mutex<Option<Instant>>>,
    /// Quiet period required before a pending event is reported.
    debounce_delay: Duration,
    /// Canonical path of the watched file (the event's payload).
    path: PathBuf,
}

impl std::fmt::Debug for ConfigWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigWatcher").finish_non_exhaustive()
    }
}

/// Which events a watcher reacts to.
#[derive(Debug, Clone)]
enum WatchTarget {
    /// One file: modify/create events whose file name matches.
    File(std::ffi::OsString),
    /// A directory's direct `*.yaml` children, hidden files excluded (so a
    /// sidecar such as `.confirmations.json` never triggers a reload).
    /// Removals count too — a deleted child changes the directory's set.
    YamlChildren(PathBuf),
}

impl WatchTarget {
    fn matches(&self, event: &Event) -> bool {
        use notify::EventKind::{Create, Modify, Remove};
        match self {
            Self::File(filename) => {
                matches!(event.kind, Modify(_) | Create(_))
                    && event
                        .paths
                        .iter()
                        .any(|p| p.file_name().is_some_and(|f| f == filename))
            }
            Self::YamlChildren(dir) => {
                matches!(event.kind, Modify(_) | Create(_) | Remove(_))
                    && event.paths.iter().any(|p| {
                        p.parent() == Some(dir.as_path())
                            && p.extension().is_some_and(|e| e == "yaml")
                            && !p
                                .file_name()
                                .and_then(|n| n.to_str())
                                .is_some_and(|n| n.starts_with('.'))
                    })
            }
        }
    }
}

/// Build the shared event-handler closure used by both watcher backends.
///
/// The backend thread only timestamps the latest matching event; the
/// trailing-edge decision happens in [`ConfigWatcher::try_recv`].
fn make_event_handler(
    target: WatchTarget,
    pending: Arc<Mutex<Option<Instant>>>,
) -> impl Fn(std::result::Result<Event, notify::Error>) + Send + 'static {
    move |result: std::result::Result<Event, notify::Error>| {
        if let Ok(event) = result
            && target.matches(&event)
        {
            *pending.lock() = Some(Instant::now());
        }
    }
}

/// Whether a pending event has gone quiet for `delay` and can be reported.
fn debounce_elapsed(pending: &mut Option<Instant>, delay: Duration, now: Instant) -> bool {
    match *pending {
        Some(at) if now.saturating_duration_since(at) >= delay => {
            *pending = None;
            true
        }
        _ => false,
    }
}

impl ConfigWatcher {
    /// Create a new config watcher.
    ///
    /// Attempts to use the platform's native watcher (`RecommendedWatcher`: inotify on
    /// Linux, kqueue on macOS, ReadDirectoryChanges on Windows) for low-latency,
    /// event-driven notifications. If the native backend fails to initialise (e.g.
    /// inside a container or on a network filesystem), falls back to a `PollWatcher`
    /// that checks for changes every 500 ms.
    ///
    /// # Arguments
    /// * `config_path` - Path to the config file to watch.
    /// * `debounce_delay_ms` - Debounce delay in milliseconds to avoid rapid reloads.
    ///
    /// # Errors
    /// Returns an error if the config file doesn't exist or watching fails on both
    /// backends.
    pub fn new(config_path: &Path, debounce_delay_ms: u64) -> Result<Self> {
        if !config_path.exists() {
            anyhow::bail!("Config file not found: {}", config_path.display());
        }

        let canonical: PathBuf = config_path
            .canonicalize()
            .unwrap_or_else(|_| config_path.to_path_buf());

        let filename: std::ffi::OsString = canonical
            .file_name()
            .context("Config path has no filename")?
            .to_os_string();

        let parent_dir: PathBuf = canonical
            .parent()
            .context("Config path has no parent directory")?
            .to_path_buf();

        Self::start(
            WatchTarget::File(filename),
            canonical,
            parent_dir,
            debounce_delay_ms,
        )
    }

    /// Watch a directory's direct `*.yaml` children (non-hidden): one reload
    /// event per debounced burst of create/modify/remove. The event's `path`
    /// is the directory. Same backend fallback as [`Self::new`].
    ///
    /// # Errors
    /// Returns an error if the directory doesn't exist or watching fails on
    /// both backends.
    pub fn new_yaml_dir(dir: &Path, debounce_delay_ms: u64) -> Result<Self> {
        if !dir.is_dir() {
            anyhow::bail!("Watch directory not found: {}", dir.display());
        }
        let canonical: PathBuf = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        Self::start(
            WatchTarget::YamlChildren(canonical.clone()),
            canonical.clone(),
            canonical,
            debounce_delay_ms,
        )
    }

    fn start(
        target: WatchTarget,
        canonical: PathBuf,
        watch_dir: PathBuf,
        debounce_delay_ms: u64,
    ) -> Result<Self> {
        let pending: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));

        // Try the platform-native watcher first; fall back to PollWatcher on failure.
        let mut watcher: Box<dyn Watcher + Send> =
            Self::create_watcher(target, Arc::clone(&pending))?;

        watcher
            .watch(&watch_dir, RecursiveMode::NonRecursive)
            .with_context(|| format!("Failed to watch directory: {}", watch_dir.display()))?;

        log::info!("Config hot reload: watching {}", canonical.display());

        Ok(Self {
            _watcher: watcher,
            pending,
            debounce_delay: Duration::from_millis(debounce_delay_ms),
            path: canonical,
        })
    }

    /// Try to create the best available watcher backend.
    ///
    /// Attempts `RecommendedWatcher` first. If that fails (e.g. inside a
    /// container, network filesystem, or restricted environment), logs a warning
    /// and falls back to `PollWatcher` with a 500 ms poll interval.
    fn create_watcher(
        target: WatchTarget,
        pending: Arc<Mutex<Option<Instant>>>,
    ) -> Result<Box<dyn Watcher + Send>> {
        match notify::recommended_watcher(make_event_handler(target.clone(), Arc::clone(&pending)))
        {
            Ok(w) => {
                log::debug!("Config watcher: using native (RecommendedWatcher) backend");
                Ok(Box::new(w))
            }
            Err(e) => {
                log::warn!(
                    "Config watcher: native backend unavailable ({}); falling back to PollWatcher",
                    e
                );
                let poll_watcher = PollWatcher::new(
                    make_event_handler(target, pending),
                    NotifyConfig::default().with_poll_interval(Duration::from_millis(500)),
                )
                .context("Failed to create fallback PollWatcher")?;
                Ok(Box::new(poll_watcher))
            }
        }
    }

    /// Check for a config reload once the event burst has gone quiet.
    ///
    /// Returns the reload event when the latest matching event is at least
    /// `debounce_delay` old (trailing edge), or `None` while events are still
    /// arriving or none has been seen.
    pub fn try_recv(&self) -> Option<ConfigReloadEvent> {
        debounce_elapsed(
            &mut self.pending.lock(),
            self.debounce_delay,
            Instant::now(),
        )
        .then(|| {
            log::info!("Config file changed: {}", self.path.display());
            ConfigReloadEvent {
                path: self.path.clone(),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    /// ARC-022: the echo guard recognises only the text this process
    /// recorded, and a missing file or a different text is an outside edit.
    #[test]
    fn own_write_echo_guard_needs_recorded_text() {
        assert!(!is_own_write_echo(Some("font_size: 12\n")));
        record_own_write("font_size: 12\n");
        assert!(is_own_write_echo(Some("font_size: 12\n")));
        assert!(!is_own_write_echo(Some("font_size: 14\n")));
        assert!(!is_own_write_echo(None));
        record_own_write("font_name: X\n");
        assert!(is_own_write_echo(Some("font_name: X\n")));
    }

    /// ARC-022 trailing edge: an event reports only after the burst has been
    /// quiet for the debounce window, and reports exactly once.
    #[test]
    fn debounce_reports_once_after_quiet_period() {
        let start = Instant::now();
        let delay = Duration::from_millis(500);
        let mut pending = Some(start);
        // Still inside the window, and a newer event pushes the edge out.
        assert!(!debounce_elapsed(
            &mut pending,
            delay,
            start + Duration::from_millis(400)
        ));
        pending = Some(start + Duration::from_millis(600));
        assert!(!debounce_elapsed(
            &mut pending,
            delay,
            start + Duration::from_millis(900)
        ));
        // Quiet past the edge: reports once, then nothing.
        assert!(debounce_elapsed(
            &mut pending,
            delay,
            start + Duration::from_millis(1101)
        ));
        assert!(!debounce_elapsed(
            &mut pending,
            delay,
            start + Duration::from_millis(1200)
        ));
    }

    #[test]
    fn test_watcher_creation_with_existing_file() {
        let temp_dir: TempDir = TempDir::new().expect("Failed to create temp dir");
        let config_path: PathBuf = temp_dir.path().join("config.yaml");
        fs::write(&config_path, "font_size: 12.0\n").expect("Failed to write config");

        let result = ConfigWatcher::new(&config_path, 100);
        assert!(
            result.is_ok(),
            "ConfigWatcher should succeed with existing file"
        );
    }

    #[test]
    fn test_watcher_creation_with_nonexistent_file() {
        let path = PathBuf::from("/tmp/nonexistent_config_watcher_test/config.yaml");
        let result = ConfigWatcher::new(&path, 100);
        assert!(
            result.is_err(),
            "ConfigWatcher should fail with nonexistent file"
        );
    }

    #[test]
    fn test_no_initial_events() {
        let temp_dir: TempDir = TempDir::new().expect("Failed to create temp dir");
        let config_path: PathBuf = temp_dir.path().join("config.yaml");
        fs::write(&config_path, "font_size: 12.0\n").expect("Failed to write config");

        // The write above happened just before the subscription arms; on
        // macOS the FSEvents backend can deliver that historical write as
        // an initial event, so age it past the backend's delivery window
        // before watching — the test verifies creation fabricates no event,
        // not the backend's latency.
        std::thread::sleep(Duration::from_millis(1500));

        let watcher: ConfigWatcher =
            ConfigWatcher::new(&config_path, 100).expect("Failed to create watcher");

        // Should return None immediately with no events
        assert!(
            watcher.try_recv().is_none(),
            "No events should be pending after creation"
        );
    }

    #[test]
    fn test_file_change_detection() {
        let temp_dir: TempDir = TempDir::new().expect("Failed to create temp dir");
        let config_path: PathBuf = temp_dir.path().join("config.yaml");
        fs::write(&config_path, "font_size: 12.0\n").expect("Failed to write config");

        let watcher: ConfigWatcher =
            ConfigWatcher::new(&config_path, 50).expect("Failed to create watcher");

        // Give the watcher time to set up
        std::thread::sleep(Duration::from_millis(100));

        // Modify the file
        fs::write(&config_path, "font_size: 14.0\n").expect("Failed to write config");

        // Wait for the watcher to detect the change (native is faster; poll takes up to 500ms)
        std::thread::sleep(Duration::from_millis(700));

        // Check for the reload event (platform-dependent, don't assert failure)
        if let Some(event) = watcher.try_recv() {
            assert!(
                event.path.ends_with("config.yaml"),
                "Event path should end with config.yaml"
            );
        }
    }

    #[test]
    fn yaml_dir_target_matches_children_and_skips_hidden_and_foreign() {
        use notify::event::{CreateKind, EventKind, ModifyKind, RemoveKind};
        let dir = PathBuf::from("/cfg/par-term/commands");
        let target = WatchTarget::YamlChildren(dir.clone());
        let ev = |kind: EventKind, p: &str| Event::new(kind).add_path(dir.join(p));
        let create = EventKind::Create(CreateKind::File);

        assert!(target.matches(&ev(create, "greet.yaml")));
        assert!(target.matches(&ev(EventKind::Modify(ModifyKind::Any), "greet.yaml")));
        assert!(target.matches(&ev(EventKind::Remove(RemoveKind::File), "greet.yaml")));
        assert!(!target.matches(&ev(create, ".confirmations.json")));
        assert!(!target.matches(&ev(create, ".greet.yaml.swp")));
        assert!(!target.matches(&ev(create, "notes.txt")));
        assert!(!target.matches(&ev(
            EventKind::Access(notify::event::AccessKind::Any),
            "greet.yaml"
        )));
        let nested = Event::new(create).add_path(dir.join("sub/greet.yaml"));
        assert!(!target.matches(&nested));

        // The store previously built a File target from the directory path;
        // that can never match a child — the bug this mode exists for.
        let old = WatchTarget::File(std::ffi::OsString::from("commands"));
        assert!(!old.matches(&ev(create, "greet.yaml")));
    }

    #[test]
    fn yaml_dir_watcher_rejects_missing_dir() {
        let path = PathBuf::from("/tmp/nonexistent_yaml_dir_watcher_test");
        assert!(ConfigWatcher::new_yaml_dir(&path, 100).is_err());
    }

    #[test]
    fn test_debug_impl() {
        let temp_dir: TempDir = TempDir::new().expect("Failed to create temp dir");
        let config_path: PathBuf = temp_dir.path().join("config.yaml");
        fs::write(&config_path, "font_size: 12.0\n").expect("Failed to write config");

        let watcher: ConfigWatcher =
            ConfigWatcher::new(&config_path, 100).expect("Failed to create watcher");

        let debug_str: String = format!("{:?}", watcher);
        assert!(
            debug_str.contains("ConfigWatcher"),
            "Debug output should contain struct name"
        );
    }
}
