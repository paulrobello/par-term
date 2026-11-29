//! Filesystem operations for ACP agent requests.
//!
//! These functions handle `fs/read_text_file`, `fs/write_text_file`,
//! `fs/list_directory`, and `fs/find` RPC calls from the agent.
//! They are executed directly in the async message handler task
//! (via `spawn_blocking`) so they do not depend on UI-thread state.
//!
//! # Security
//!
//! These handlers are the *unconditional floor* on agent filesystem access.
//! They are deliberately a denylist rather than an allowlist, because
//! [`super::permissions::is_safe_write_path`] already answers a different
//! question one layer up ("may this write skip the user prompt?"). A write
//! that reaches here may have been explicitly approved by the user, so the
//! only correct control at this layer is "never, regardless of approval".
//!
//! Three layers of path restriction are enforced:
//!
//! 1. **Sensitive path blocklist** (`is_sensitive_path`): credential stores
//!    such as `~/.ssh/`, `~/.gnupg/`, and `/etc/` are rejected for *both*
//!    reads and writes, even when `auto_approve` is enabled.
//!
//! 2. **Protected write blocklist** (`is_protected_write_path`): paths that
//!    par-term or the operating system later *executes* — shell init files,
//!    launch agents, autostart units, and par-term's own hot-reloaded config
//!    — are rejected for writes. Reads of these are allowed: diagnosing a
//!    user's shell configuration is a core job of a terminal assistant, and
//!    they are not credential stores.
//!
//! 3. **Directory restrictions for listing/find**: `list_directory_entries`
//!    and `find_files_recursive` apply the sensitive blocklist so that a
//!    malicious agent cannot enumerate credential directories.

/// Maximum file size allowed for reading via ACP (50MB).
/// This prevents memory exhaustion from reading multi-GB files.
const MAX_FILE_SIZE: u64 = 50 * 1024 * 1024; // 50MB

// =========================================================================
// Sensitive path blocklist (SEC-011, SEC-014)
// =========================================================================

/// Resolve `p` for comparison against an already-canonicalized path.
///
/// Both operands must be canonical or the comparison silently fails open: a
/// symlinked `$HOME`, or a `~/.zshrc` symlinked into a dotfiles repository,
/// would otherwise never match the canonicalized incoming path. When `p` does
/// not exist there is nothing to resolve, so the literal path is used — that
/// still denies, which is the safe direction.
fn canonical_or_raw(p: &std::path::Path) -> std::path::PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Sensitive path prefixes that ACP file operations must never access,
/// regardless of `auto_approve` mode.
///
/// The check is performed on the **canonicalized** absolute path, so
/// symlink-based traversal attacks are mitigated before the comparison.
///
/// # Rationale
///
/// - `~/.ssh/`: private keys, authorized_keys, known_hosts
/// - `~/.gnupg/`: PGP private keys
/// - `~/.aws/`: AWS credentials and config
/// - `~/.docker/`: Docker credentials (config.json may contain auth tokens)
/// - `~/.netrc`: plaintext credentials for curl, ftp, and other tools
/// - `~/.config/gh/`: GitHub CLI authentication tokens
/// - `~/.config/gcloud/`: Google Cloud SDK credentials and service account keys
/// - `/etc/`: system configuration, passwd, sudoers, shadow
fn is_sensitive_path(canonical: &std::path::Path) -> bool {
    // Paths under the user's home directory that contain credentials.
    if let Some(home) = dirs::home_dir() {
        let home = canonical_or_raw(&home);
        let ssh_dir = canonical_or_raw(&home.join(".ssh"));
        let gnupg_dir = canonical_or_raw(&home.join(".gnupg"));
        let aws_dir = canonical_or_raw(&home.join(".aws"));
        let docker_dir = canonical_or_raw(&home.join(".docker"));
        let netrc_file = canonical_or_raw(&home.join(".netrc"));
        let gh_config_dir = canonical_or_raw(&home.join(".config").join("gh"));
        let gcloud_config_dir = canonical_or_raw(&home.join(".config").join("gcloud"));

        if canonical.starts_with(&ssh_dir)
            || canonical.starts_with(&gnupg_dir)
            || canonical.starts_with(&aws_dir)
            || canonical.starts_with(&docker_dir)
            || canonical == netrc_file
            || canonical.starts_with(&gh_config_dir)
            || canonical.starts_with(&gcloud_config_dir)
        {
            return true;
        }
    }
    // System credential and configuration directories. The protected root is
    // canonicalized before comparing (SEC-016): on macOS `/etc` is a symlink
    // to `/private/etc`, so a literal `/etc/` prefix never matched the
    // canonicalized incoming path and `/etc/hosts` was readable despite the
    // stated policy.
    let etc = canonical_or_raw(std::path::Path::new("/etc"));
    canonical.starts_with(&etc)
}

/// Resolve `path` to an absolute, symlink-free path suitable for comparison
/// against the blocklists, even when it does not exist yet.
///
/// An existing path is simply canonicalized. For a path that does not exist,
/// this walks up to the nearest **existing** ancestor, canonicalizes that, and
/// re-appends the components below it — so a write into a directory tree that
/// has yet to be created can still be checked. Canonicalizing only `p.parent()`
/// was not enough: it fails outright as soon as the grandparent is missing,
/// which is why `write_file_safe` could not honour its own "creating parent
/// directories as needed" contract.
///
/// # Traversal
///
/// The unresolved tail is not on disk, so nothing can flatten a `..` inside it:
/// `/tmp/not-yet/../../etc/passwd` would otherwise be re-assembled as though it
/// sat under `/tmp` and sail past the blocklist. Any `..` below the nearest
/// existing ancestor is therefore **rejected**, never normalized. A `..` at or
/// above that ancestor is safe and still allowed, because the kernel resolves
/// it during `canonicalize`.
fn resolve_for_blocklist(p: &std::path::Path) -> Result<std::path::PathBuf, String> {
    use std::path::Component;

    if p.exists() {
        return std::fs::canonicalize(p).map_err(|e| format!("Cannot resolve path: {e}"));
    }

    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = p;
    let base = loop {
        match cursor.components().next_back() {
            Some(Component::Normal(name)) => tail.push(name.to_os_string()),
            Some(Component::CurDir) => {}
            Some(Component::ParentDir) => {
                return Err(format!(
                    "Cannot resolve parent: '{}' uses '..' below the nearest existing \
                     directory, which cannot be resolved safely",
                    p.display()
                ));
            }
            // A root or drive prefix that does not exist, or an empty path:
            // there is nothing left to walk up to.
            Some(_) | None => return Err("Cannot resolve parent: no existing ancestor".to_string()),
        }

        let Some(parent) = cursor.parent() else {
            return Err("Cannot resolve parent: no existing ancestor".to_string());
        };
        if parent.exists() {
            break parent;
        }
        cursor = parent;
    };

    let mut resolved =
        std::fs::canonicalize(base).map_err(|e| format!("Cannot resolve parent: {e}"))?;
    for name in tail.into_iter().rev() {
        resolved.push(name);
    }
    Ok(resolved)
}

/// Canonicalize `path` and check it against the sensitive path blocklist.
/// Returns `Ok(canonical)` when safe, `Err(message)` when blocked.
fn check_path_allowed(path: &str) -> Result<std::path::PathBuf, String> {
    let canonical = resolve_for_blocklist(std::path::Path::new(path))?;

    if is_sensitive_path(&canonical) {
        return Err(format!(
            "Access denied: '{}' is in a restricted directory. \
             ACP agents cannot read or list ~/.ssh/, ~/.gnupg/, ~/.aws/, ~/.docker/, \
             ~/.netrc, ~/.config/gh/, ~/.config/gcloud/, or /etc/.",
            path
        ));
    }

    Ok(canonical)
}

/// Paths that par-term or the operating system later *executes*, and which an
/// ACP agent must therefore never overwrite — regardless of `auto_approve` or
/// of an explicit user approval granted at the permission layer.
///
/// Reads are intentionally *not* blocked here. These files are not credential
/// stores, and reading them is a legitimate and frequent request for a
/// terminal assistant ("why is my PATH wrong?"). Only the write side turns
/// them into a command-execution primitive.
///
/// # Categories
///
/// - **Shell init files** at the home root: sourced by every new shell, so a
///   write is equivalent to arbitrary command execution on the user's next
///   prompt. Matched by exact path so a repository's own `.bashrc` fixture
///   stays writable.
/// - **Auto-start / persistence locations**: launchd agents and daemons on
///   macOS, XDG autostart and systemd user units on Linux, and the Start Menu
///   Startup folder on Windows.
/// - **par-term's own executable-chain config**, when `config_dir` is known:
///   `config.yaml` is hot-reloaded by design for ACP agents
///   (`src/app/window_state/config_watchers.rs`) and carries triggers and
///   automation; `profiles.yaml` carries `command` / `command_args` that
///   profile auto-switch runs; `arrangements.yaml` and `last_session.yaml`
///   respawn panes; and `agents/` holds ACP agent definitions with
///   `run_command`. The rest of the directory — `shaders/`, `sounds/`,
///   `.config-update.json` — stays writable, which is why this is a
///   file-level rule and not a prefix on `config_dir`.
fn is_protected_write_path(
    canonical: &std::path::Path,
    config_dir: Option<&std::path::Path>,
) -> bool {
    if let Some(home) = dirs::home_dir() {
        let home = canonical_or_raw(&home);
        // Shell startup files. A write here executes on the next shell.
        const SHELL_INIT_FILES: &[&str] = &[
            ".bashrc",
            ".bash_profile",
            ".bash_login",
            ".bash_logout",
            ".profile",
            ".zshrc",
            ".zshenv",
            ".zprofile",
            ".zlogin",
            ".zlogout",
            ".cshrc",
            ".tcshrc",
            ".kshrc",
            ".login",
            ".logout",
            // readline can bind a key to an arbitrary command macro.
            ".inputrc",
        ];
        if SHELL_INIT_FILES
            .iter()
            .any(|name| canonical == canonical_or_raw(&home.join(name)))
        {
            return true;
        }

        // fish keeps its startup files in a directory rather than a dotfile.
        // fish resolves this under ~/.config even on macOS, so this does not
        // go through `dirs::config_dir()`.
        let dot_config = home.join(".config");
        if canonical.starts_with(canonical_or_raw(&dot_config.join("fish"))) {
            return true;
        }

        // Auto-start / persistence locations.
        let auto_start_roots = [
            home.join("Library").join("LaunchAgents"),
            home.join("Library").join("LaunchDaemons"),
            dot_config.join("autostart"),
            dot_config.join("systemd").join("user"),
        ];
        if auto_start_roots
            .iter()
            .any(|root| canonical.starts_with(canonical_or_raw(root)))
        {
            return true;
        }
    }

    #[cfg(target_os = "macos")]
    if canonical.starts_with("/Library/LaunchAgents")
        || canonical.starts_with("/Library/LaunchDaemons")
        || canonical.starts_with("/System/Library/LaunchAgents")
        || canonical.starts_with("/System/Library/LaunchDaemons")
    {
        return true;
    }

    #[cfg(windows)]
    if let Some(app_data) = dirs::config_dir()
        && canonical.starts_with(
            app_data
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup"),
        )
    {
        return true;
    }

    // par-term's own config files that feed a command-execution path.
    if let Some(config_dir) = config_dir {
        let config_dir = canonical_or_raw(config_dir);
        const EXECUTABLE_CONFIG_FILES: &[&str] = &[
            "config.yaml",
            "config.yml",
            "profiles.yaml",
            "profiles.yml",
            "arrangements.yaml",
            "arrangements.yml",
            "last_session.yaml",
            "last_session.yml",
        ];
        if EXECUTABLE_CONFIG_FILES
            .iter()
            .any(|name| canonical == canonical_or_raw(&config_dir.join(name)))
        {
            return true;
        }
        // ACP agent definitions carry `run_command`.
        if canonical.starts_with(canonical_or_raw(&config_dir.join("agents"))) {
            return true;
        }
    }

    false
}

/// Canonicalize `path` and check it against both the sensitive-path blocklist
/// and the protected-write blocklist.
///
/// `config_dir` is par-term's configuration directory, when known, so that the
/// hot-reloaded `config.yaml` and its siblings can be protected without
/// duplicating the XDG resolution that `par-term-config` owns.
fn check_write_path_allowed(
    path: &str,
    config_dir: Option<&std::path::Path>,
) -> Result<std::path::PathBuf, String> {
    let canonical = check_path_allowed(path)?;
    if is_protected_write_path(&canonical, config_dir) {
        return Err(format!(
            "Access denied: '{}' is executed by par-term or the operating system, \
             so ACP agents cannot write to it. This covers shell startup files \
             (~/.zshrc, ~/.bashrc, ~/.profile, ...), auto-start locations \
             (~/Library/LaunchAgents/, ~/.config/autostart/, ...), and par-term's \
             own config.yaml / profiles.yaml / agents/. Use the `config/update` \
             RPC to change par-term settings.",
            path
        ));
    }
    Ok(canonical)
}

/// Read a text file, optionally returning a line range.
///
/// `line` is 1-based (line 1 is the first line).
///
/// # Security
///
/// - Files larger than `MAX_FILE_SIZE` (50MB) are rejected.
/// - Paths under `~/.ssh/`, `~/.gnupg/`, and `/etc/` are unconditionally blocked.
pub fn read_file_with_range(
    path: &str,
    line: Option<u64>,
    limit: Option<u64>,
) -> Result<String, String> {
    // SEC-011: Validate path against sensitive directory blocklist before reading.
    check_path_allowed(path)?;

    // Check file size before reading to prevent memory exhaustion.
    let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if metadata.len() > MAX_FILE_SIZE {
        return Err(format!(
            "File too large: {} bytes (max {} bytes)",
            metadata.len(),
            MAX_FILE_SIZE
        ));
    }

    let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;

    match (line, limit) {
        (None, None) => Ok(content),
        _ => {
            let skip = line.unwrap_or(1).saturating_sub(1) as usize;
            let lines: Vec<&str> = content.lines().skip(skip).collect();
            let taken: Vec<&str> = if let Some(lim) = limit {
                lines.into_iter().take(lim as usize).collect()
            } else {
                lines
            };
            Ok(taken.join("\n"))
        }
    }
}

// =========================================================================
// Symlink-safe atomic write (SEC-025)
// =========================================================================

/// Distinguishes concurrent staged writes within one process.
static WRITE_TEMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Build the staging path for a write to `path`.
///
/// Always a sibling of `path`: a cross-filesystem rename is a copy, which is
/// not atomic, so the staging file must live in the target's own directory.
fn write_temp_path_for(path: &std::path::Path) -> std::path::PathBuf {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "par-term-acp-write".to_string());
    let unique = WRITE_TEMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    path.with_file_name(format!("{file_name}.tmp.{}.{unique}", std::process::id()))
}

/// Refuse when the final path component of `path` is a symbolic link (SEC-025).
///
/// The probe opens `O_WRONLY|O_NOFOLLOW`, deliberately without `O_CREAT` or
/// `O_TRUNC`: it must not modify the target, because the content is installed
/// afterwards by an atomic rename and a truncating open here would reintroduce
/// exactly the truncate-in-place corruption this fix removes. `O_NOFOLLOW`
/// fails the open with `ELOOP` where a plain open would follow the link, so a
/// symlink swapped into the path after the blocklist check can no longer
/// redirect the write. `ENOENT` means the write creates a fresh file, which is
/// fine; any other error is what the previous unconditional write would have
/// failed with (a directory, a read-only file, ...).
#[cfg(unix)]
fn check_final_component_not_symlink(path: &std::path::Path) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;

    match std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
    {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => Err(format!(
            "Access denied: '{}' has a symbolic link as its final path component. \
             ACP writes never follow a symlink at the write target; replace the \
             link with a regular file first.",
            path.display()
        )),
        Err(e) => Err(format!("Failed to write file: {e}")),
    }
}

/// Stage `bytes` in a sibling temporary file, fsync, then install them with a
/// single `rename`.
///
/// The staging file is created `O_CREAT|O_EXCL|O_NOFOLLOW` at mode `0o600`
/// before any byte is written, so a link planted at the freshly chosen staging
/// path cannot redirect the payload and the payload is never briefly more
/// permissive than owner-only. When the target already exists, its mode is
/// restored onto the staging file just before the rename, matching
/// `par-term-config::atomic_save`'s mode-preserving policy: these are
/// user-owned files whose group-readable or executable bits must survive an
/// ACP edit. A target that does not exist yet stays `0o600`, which is the safe
/// direction for a file only its owner asked to create. On any failure the
/// staging file is removed, leaving the previous content of the target
/// byte-for-byte intact.
///
/// `rename` replaces the final directory entry without following it, so even a
/// symlink that appears between the [`check_final_component_not_symlink`]
/// probe and this call is replaced — never written through.
#[cfg(unix)]
fn stage_and_rename(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    // `symlink_metadata` deliberately: mode comes from the entry itself, not
    // from whatever a raced symlink points at.
    let target_mode = std::fs::symlink_metadata(path)
        .ok()
        .map(|m| m.permissions().mode() & 0o7777);
    let temp_path = write_temp_path_for(path);

    let result = (|| -> Result<(), String> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_EXCL)
            .open(&temp_path)
            .map_err(|e| format!("Failed to write file: {e}"))?;
        file.write_all(bytes)
            .map_err(|e| format!("Failed to write file: {e}"))?;
        if let Some(mode) = target_mode {
            file.set_permissions(std::fs::Permissions::from_mode(mode))
                .map_err(|e| format!("Failed to write file: {e}"))?;
        }
        file.sync_all()
            .map_err(|e| format!("Failed to write file: {e}"))?;
        std::fs::rename(&temp_path, path).map_err(|e| format!("Failed to write file: {e}"))
    })();

    match result {
        Ok(()) => {
            // Best-effort fsync of the parent directory so the rename itself is
            // durable; the payload is already installed either way.
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty())
                && let Ok(dir) = std::fs::File::open(parent)
            {
                let _ = dir.sync_all();
            }
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&temp_path);
            Err(e)
        }
    }
}

/// Unix install path: refuse a symlinked final component, then stage and
/// rename atomically.
#[cfg(unix)]
fn write_bytes_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    check_final_component_not_symlink(path)?;
    stage_and_rename(path, bytes)
}

/// Windows and other platforms: `custom_flags` is a Unix-only extension and
/// creating a symlink there needs elevated privileges, so the SEC-025 race
/// does not apply; keep the plain write, unchanged.
#[cfg(not(unix))]
fn write_bytes_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("Failed to write file: {e}"))
}

/// Write content to a file, creating parent directories as needed.
///
/// Requires an absolute path for safety.
///
/// `config_dir` is par-term's configuration directory when known; pass `None`
/// only when there is no par-term config to protect.
///
/// # Security
///
/// Rejects credential paths (`~/.ssh/`, `~/.aws/`, `/etc/`, ...) and paths that
/// par-term or the OS later executes (shell init files, launch agents,
/// `config.yaml`). See `check_write_path_allowed`.
///
/// The blocklist is applied **twice**: once before the parent directories are
/// created, on the path resolved through its nearest existing ancestor, and
/// again afterwards once the parent really exists. The second pass is the
/// authoritative one — only then can `canonicalize` follow the whole chain and
/// see a symlink that was created along the way.
///
/// SEC-025 closes the former residual window between that check and the write:
/// on Unix the final path component is opened `O_NOFOLLOW` — a symlink swapped
/// in after the check fails the write instead of being followed — and the
/// payload is staged in a sibling temporary file and installed with `rename`,
/// which replaces the final directory entry without ever following it, so the
/// payload can no longer land in an unchecked file. A crash mid-write leaves
/// either the complete previous file or the complete new one. On Windows, the
/// plain write is kept (see [`write_bytes_atomic`]).
pub fn write_file_safe(
    path: &str,
    content: &str,
    config_dir: Option<&std::path::Path>,
) -> Result<(), String> {
    let p = std::path::Path::new(path);
    if !p.is_absolute() {
        return Err("Path must be absolute".to_string());
    }
    // SEC-001: Validate path against the sensitive directory blocklist and the
    // protected-write blocklist before writing. Mirrors read_file_with_range /
    // list_directory_entries / find_files_recursive so an agent cannot
    // overwrite files under ~/.ssh/, ~/.aws/, /etc/, nor any file par-term or
    // the OS will subsequently execute.
    check_write_path_allowed(path, config_dir)?;
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directories: {e}"))?;
    }
    check_write_path_allowed(path, config_dir)?;
    write_bytes_atomic(p, content.as_bytes())
}

/// List directory entries, optionally filtering by a glob-like pattern.
///
/// Returns a sorted vec of JSON objects with `name`, `path`, `isDirectory`, and
/// `isFile` fields.
///
/// # Security
///
/// Paths under `~/.ssh/`, `~/.gnupg/`, and `/etc/` are blocked (SEC-014).
pub fn list_directory_entries(
    path: &str,
    pattern: Option<&str>,
) -> Result<Vec<serde_json::Value>, String> {
    let dir = std::path::Path::new(path);
    if !dir.is_absolute() {
        return Err("Path must be absolute".to_string());
    }
    // SEC-014: Block listing of sensitive directories.
    check_path_allowed(path)?;
    let entries = std::fs::read_dir(dir).map_err(|e| format!("Failed to read directory: {e}"))?;

    let mut result: Vec<serde_json::Value> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("Failed to read entry: {e}"))?;
        let name = entry.file_name().to_string_lossy().to_string();

        // Simple glob matching: supports "*.ext" and "*" patterns.
        if let Some(pat) = pattern
            && !glob_match_simple(pat, &name)
        {
            continue;
        }

        let file_type = entry.file_type().map_err(|e| e.to_string())?;
        result.push(serde_json::json!({
            "name": name,
            "path": entry.path().to_string_lossy(),
            "isDirectory": file_type.is_dir(),
            "isFile": file_type.is_file(),
        }));
    }
    result.sort_by(|a, b| {
        let a_name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let b_name = b.get("name").and_then(|v| v.as_str()).unwrap_or("");
        a_name.cmp(b_name)
    });
    Ok(result)
}

/// Maximum directory depth for recursive file searches.
/// This prevents stack overflow from deep directory trees or symlink loops.
const MAX_SEARCH_DEPTH: usize = 20;

/// Recursively find files matching a glob pattern.
///
/// Supports simple patterns like `*.glsl`, `**/*.rs`, and literal names.
/// Returns a sorted list of absolute file paths.
///
/// # Security
///
/// - Maximum recursion depth is limited to `MAX_SEARCH_DEPTH` to prevent stack overflow.
/// - Symlinks are skipped to prevent infinite loops from symlink cycles.
/// - Paths under `~/.ssh/`, `~/.gnupg/`, and `/etc/` are blocked (SEC-014).
pub fn find_files_recursive(base_path: &str, pattern: &str) -> Result<Vec<String>, String> {
    let base = std::path::Path::new(base_path);
    if !base.is_absolute() {
        return Err("Path must be absolute".to_string());
    }
    if !base.exists() {
        return Err(format!("Path does not exist: {base_path}"));
    }
    // SEC-014: Block recursive search of sensitive directories.
    check_path_allowed(base_path)?;

    let mut results = Vec::new();
    // Strip leading **/ for simple recursive matching.
    let file_pattern = pattern.strip_prefix("**/").unwrap_or(pattern);

    fn walk_dir(
        dir: &std::path::Path,
        file_pattern: &str,
        results: &mut Vec<String>,
        remaining_depth: usize,
    ) -> Result<(), String> {
        // Stop recursion if we've reached the maximum depth.
        if remaining_depth == 0 {
            return Ok(());
        }

        let entries =
            std::fs::read_dir(dir).map_err(|e| format!("Failed to read {}: {e}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();

            // Get file type and skip symlinks to prevent infinite loops from symlink cycles.
            let file_type = entry.file_type().map_err(|e| e.to_string())?;
            if file_type.is_symlink() {
                continue;
            }

            if file_type.is_dir() {
                walk_dir(&path, file_pattern, results, remaining_depth - 1)?;
            } else if file_type.is_file() {
                let name = entry.file_name().to_string_lossy().to_string();
                if glob_match_simple(file_pattern, &name) {
                    results.push(path.to_string_lossy().to_string());
                }
            }
        }
        Ok(())
    }

    walk_dir(base, file_pattern, &mut results, MAX_SEARCH_DEPTH)?;
    results.sort();
    Ok(results)
}

/// Simple glob matching for directory listing filters.
///
/// Supports `*` (match anything), `*.ext` (match extension), and literal names.
pub fn glob_match_simple(pattern: &str, name: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    if let Some(ext) = pattern.strip_prefix("*.") {
        return name.ends_with(&format!(".{ext}"));
    }
    if let Some(prefix) = pattern.strip_suffix("*") {
        return name.starts_with(prefix);
    }
    name == pattern
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    /// Home-rooted cases are asserted against the predicate rather than
    /// [`write_file_safe`], deliberately: a test whose failure mode is
    /// "overwrite the developer's real ~/.zshrc" is not an acceptable test.
    /// End-to-end coverage of the same code path is provided below via a
    /// temporary `config_dir`.
    ///
    /// Canonicalized, because both predicates document that they take an
    /// already-canonical path and compare against canonicalized roots. On Unix
    /// a raw `dirs::home_dir()` usually happens to be canonical, so the
    /// distinction is invisible; on Windows `canonicalize` returns the
    /// `\\?\C:\…` verbatim form, which never compares equal to the raw
    /// `C:\…` — so passing a raw path asserted the predicate against an input
    /// production never gives it, and failed for that reason alone.
    fn home() -> PathBuf {
        canonical_or_raw(&dirs::home_dir().expect("home dir"))
    }

    #[test]
    fn shell_init_files_are_write_protected() {
        for name in [
            ".zshrc",
            ".zshenv",
            ".zprofile",
            ".bashrc",
            ".bash_profile",
            ".profile",
            ".inputrc",
        ] {
            let path = home().join(name);
            assert!(
                is_protected_write_path(&path, None),
                "{name} must be write-protected"
            );
        }
    }

    #[test]
    fn fish_config_directory_is_write_protected() {
        let path = home().join(".config").join("fish").join("config.fish");
        assert!(is_protected_write_path(&path, None));
    }

    #[test]
    fn auto_start_locations_are_write_protected() {
        for path in [
            home()
                .join("Library")
                .join("LaunchAgents")
                .join("evil.plist"),
            home()
                .join("Library")
                .join("LaunchDaemons")
                .join("evil.plist"),
            home()
                .join(".config")
                .join("autostart")
                .join("evil.desktop"),
            home()
                .join(".config")
                .join("systemd")
                .join("user")
                .join("evil.service"),
        ] {
            assert!(
                is_protected_write_path(&path, None),
                "{} must be write-protected",
                path.display()
            );
        }
    }

    #[test]
    fn shell_init_files_stay_readable() {
        // Deliberate asymmetry: these are command-execution vectors on write,
        // but they are not credential stores, and reading them is a core
        // terminal-assistant task.
        assert!(!is_sensitive_path(&home().join(".zshrc")));
        assert!(!is_sensitive_path(&home().join(".bashrc")));
    }

    #[test]
    fn credential_paths_stay_read_protected() {
        assert!(is_sensitive_path(&home().join(".ssh").join("id_ed25519")));
        assert!(is_sensitive_path(&home().join(".aws").join("credentials")));
        // The predicate takes an already-canonical path; on macOS `/etc` is a
        // symlink to `/private/etc`, so the literal path would not match the
        // canonicalized root (SEC-016 fixed exactly that for the real path).
        assert!(is_sensitive_path(&canonical_or_raw(Path::new(
            "/etc/passwd"
        ))));
    }

    /// SEC-016: `/etc` must stay refused through the public entry point even
    /// after canonicalization maps it to `/private/etc` on macOS. Unix-only:
    /// on Windows the path resolves to the drive root (`C:\etc\hosts`), the
    /// literal `/etc` blocklist root never matches, and the read fails with
    /// os error 3 before the refusal can mention "Access denied".
    #[cfg(unix)]
    #[test]
    fn etc_is_refused_through_the_public_path_after_canonicalization() {
        let err = read_file_with_range("/etc/hosts", None, None)
            .expect_err("/etc/hosts must be refused despite canonicalization");
        assert!(err.contains("Access denied"), "unexpected message: {err}");
    }

    #[test]
    fn par_term_executable_config_is_write_protected() {
        let config_dir = PathBuf::from("/opt/par-term-config");
        for name in [
            "config.yaml",
            "profiles.yaml",
            "arrangements.yaml",
            "last_session.yaml",
        ] {
            assert!(
                is_protected_write_path(&config_dir.join(name), Some(&config_dir)),
                "{name} must be write-protected"
            );
        }
        assert!(is_protected_write_path(
            &config_dir.join("agents").join("rogue.toml"),
            Some(&config_dir)
        ));
    }

    #[test]
    fn par_term_non_executable_config_stays_writable() {
        // The rule is file-level, not a prefix on config_dir: shaders and the
        // MCP config-update handoff file must keep working.
        let config_dir = PathBuf::from("/opt/par-term-config");
        for path in [
            config_dir.join("shaders").join("crt.glsl"),
            config_dir.join(".config-update.json"),
            config_dir.join("command_history.yaml"),
            config_dir.join("sounds").join("bell.wav"),
        ] {
            assert!(
                !is_protected_write_path(&path, Some(&config_dir)),
                "{} must stay writable",
                path.display()
            );
        }
    }

    #[test]
    fn write_file_safe_rejects_hot_reloaded_config() {
        let temp = tempfile::tempdir().expect("tempdir");
        let config_dir = temp.path().to_path_buf();
        let target = config_dir.join("config.yaml");

        let err = write_file_safe(
            &target.to_string_lossy(),
            "triggers: [pwned]",
            Some(&config_dir),
        )
        .expect_err("writing config.yaml must be denied");

        assert!(err.contains("Access denied"), "unexpected message: {err}");
        assert!(!target.exists(), "denied write must not create the file");
    }

    #[test]
    fn write_file_safe_allows_shader_inside_config_dir() {
        let temp = tempfile::tempdir().expect("tempdir");
        let config_dir = temp.path().to_path_buf();
        let target = config_dir.join("shaders").join("crt.glsl");

        write_file_safe(
            &target.to_string_lossy(),
            "void main() {}",
            Some(&config_dir),
        )
        .expect("writing a shader must be allowed");

        assert_eq!(
            std::fs::read_to_string(&target).expect("read back"),
            "void main() {}"
        );
    }

    /// The documented "creating parent directories as needed" contract, several
    /// levels deep. The permission check used to canonicalize the parent before
    /// `create_dir_all` ran, so this failed with "Cannot resolve parent".
    #[test]
    fn write_file_safe_creates_missing_nested_parents() {
        let temp = tempfile::tempdir().expect("tempdir");
        let target = temp.path().join("a").join("b").join("c").join("note.txt");

        write_file_safe(&target.to_string_lossy(), "hello", None)
            .expect("nested directories must be created");

        assert_eq!(
            std::fs::read_to_string(&target).expect("read back"),
            "hello"
        );
    }

    /// Walking to the nearest existing ancestor must not become a traversal
    /// primitive: `..` below that ancestor cannot be resolved by the kernel, so
    /// re-assembling it would let a path escape the directory it appears to be
    /// in. It is rejected outright.
    ///
    /// Unix-only, because the rejection is a property of how the ancestor walk
    /// has to work *there*, not a security requirement in itself. Windows
    /// normalizes `..` lexically inside the path APIs, so the walk finds an
    /// existing ancestor several components earlier and `canonicalize` resolves
    /// the `..` for real — the assembled path is then the true target rather
    /// than a re-assembled fiction, and still goes through the blocklist. The
    /// requirement that survives on both platforms is "a traversal cannot reach
    /// a protected location", which the next test asserts everywhere.
    #[cfg(unix)]
    #[test]
    fn write_file_safe_rejects_parent_traversal_below_the_existing_ancestor() {
        let temp = tempfile::tempdir().expect("tempdir");
        let escape = temp.path().join("not-yet").join("..").join("..");
        let target = escape.join("escaped.txt");

        let err = write_file_safe(&target.to_string_lossy(), "pwned", None)
            .expect_err("'..' below the nearest existing directory must be rejected");
        assert!(err.contains("Cannot resolve parent"), "unexpected: {err}");
        assert!(!target.exists(), "a rejected write must create nothing");
    }

    /// The same traversal aimed at a credential directory — the case the
    /// blocklist exists to stop.
    #[test]
    fn write_file_safe_rejects_traversal_into_a_credential_directory() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut target = temp.path().join("not-yet");
        // Climb back out of the temp dir, then dive into ~/.ssh.
        for _ in 0..temp.path().components().count() {
            target.push("..");
        }
        // Drop the root so the remainder can be appended after the `..` climb.
        // Taking the `Normal` components rather than stripping a literal "/"
        // covers the Windows prefix forms (`C:\`, and the `\\?\C:\` that
        // `canonicalize` returns) as well as the Unix root.
        let home_tail: PathBuf = home()
            .components()
            .filter_map(|c| match c {
                std::path::Component::Normal(name) => Some(name),
                _ => None,
            })
            .collect();
        target.push(home_tail);
        target.push(".ssh");
        target.push("authorized_keys");

        let err = write_file_safe(&target.to_string_lossy(), "ssh-rsa AAAA", None)
            .expect_err("traversal into ~/.ssh must be denied");
        assert!(
            err.contains("Cannot resolve parent") || err.contains("Access denied"),
            "unexpected: {err}"
        );
    }

    /// A `..` at or above the nearest existing directory is resolved by the
    /// kernel during `canonicalize` and stays allowed — rejecting it would
    /// break ordinary relative paths an agent might send.
    #[test]
    fn write_file_safe_allows_parent_traversal_through_existing_directories() {
        let temp = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(temp.path().join("sub")).expect("create sub");
        let target = temp.path().join("sub").join("..").join("note.txt");

        write_file_safe(&target.to_string_lossy(), "hello", None)
            .expect("'..' through an existing directory is resolvable and safe");

        assert_eq!(
            std::fs::read_to_string(temp.path().join("note.txt")).expect("read back"),
            "hello"
        );
    }

    #[test]
    fn write_file_safe_rejects_credential_directory() {
        let target = home().join(".ssh").join("authorized_keys");
        let err = write_file_safe(&target.to_string_lossy(), "ssh-rsa AAAA", None)
            .expect_err("writing into ~/.ssh must be denied");
        assert!(err.contains("Access denied"), "unexpected message: {err}");
    }

    #[test]
    fn read_file_with_range_rejects_credential_directory() {
        let target = home().join(".ssh").join("id_ed25519");
        let err = read_file_with_range(&target.to_string_lossy(), None, None)
            .expect_err("reading ~/.ssh must be denied");
        // When ~/.ssh is absent the parent canonicalization fails first; both
        // outcomes are a refusal, which is what this asserts.
        assert!(
            err.contains("Access denied") || err.contains("Cannot resolve"),
            "unexpected message: {err}"
        );
    }

    // ---- SEC-025: symlink-safe atomic write --------------------------------

    /// A symlink at the final path component is refused outright instead of
    /// being followed, and neither the link's target nor the link itself is
    /// touched.
    #[cfg(unix)]
    #[test]
    fn write_file_safe_refuses_a_symlinked_final_component() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("tempdir");
        let real = temp.path().join("real.txt");
        std::fs::write(&real, "original").expect("seed target");
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).expect("chmod");
        let link = temp.path().join("link.txt");
        std::os::unix::fs::symlink(&real, &link).expect("symlink");

        let err = write_file_safe(&link.to_string_lossy(), "pwned", None)
            .expect_err("a symlinked final component must be refused");
        assert!(err.contains("symlink"), "unexpected message: {err}");
        assert_eq!(
            std::fs::read_to_string(&real).expect("read target"),
            "original",
            "the link's target must be untouched"
        );
        assert!(
            link.symlink_metadata()
                .expect("link metadata")
                .file_type()
                .is_symlink(),
            "the link itself must not be replaced"
        );
    }

    /// The atomic install must not silently change an existing file's
    /// permissions — the rename would otherwise replace the user's mode with
    /// the staging file's.
    #[cfg(unix)]
    #[test]
    fn write_file_safe_preserves_an_existing_files_mode() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("tempdir");
        let target = temp.path().join("script.sh");
        std::fs::write(&target, "#!/bin/sh\n").expect("seed");
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755)).expect("chmod");

        write_file_safe(&target.to_string_lossy(), "#!/bin/sh\necho hi\n", None)
            .expect("overwrite must succeed");

        let mode = std::fs::metadata(&target)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o755, "the user's own mode must survive");
    }

    /// A target with no previous file is created owner-only, the safe default.
    #[cfg(unix)]
    #[test]
    fn write_file_safe_creates_a_new_file_private() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("tempdir");
        let target = temp.path().join("fresh.txt");

        write_file_safe(&target.to_string_lossy(), "hello", None).expect("write");

        let mode = std::fs::metadata(&target)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    /// When the atomic install fails after the payload is staged (here: the
    /// target is a directory, so the rename cannot go through), the staging
    /// file is cleaned up and the error is surfaced — no partial state is left
    /// behind. Called directly because [`write_file_safe`]'s symlink probe
    /// would refuse a directory target before staging ever starts.
    #[cfg(unix)]
    #[test]
    fn stage_and_rename_failure_leaves_no_staging_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        let blocked = temp.path().join("blocked");
        std::fs::create_dir(&blocked).expect("blocking directory");

        let err = stage_and_rename(&blocked, b"payload")
            .expect_err("renaming over a directory must fail");
        assert!(err.contains("Failed to write file"), "unexpected: {err}");

        let leftovers: Vec<String> = std::fs::read_dir(temp.path())
            .expect("read_dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".tmp."))
            .collect();
        assert!(
            leftovers.is_empty(),
            "staging files left behind: {leftovers:?}"
        );
        assert!(blocked.is_dir(), "the blocking target must be untouched");
    }

    /// A successful write installs exactly one file — no staging file is left
    /// in the target directory.
    #[test]
    fn write_file_safe_leaves_no_staging_file_after_success() {
        let temp = tempfile::tempdir().expect("tempdir");
        let target = temp.path().join("note.txt");

        write_file_safe(&target.to_string_lossy(), "first", None).expect("first write");
        write_file_safe(&target.to_string_lossy(), "second", None).expect("second write");

        assert_eq!(
            std::fs::read_to_string(&target).expect("read back"),
            "second"
        );
        let names: Vec<String> = std::fs::read_dir(temp.path())
            .expect("read_dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["note.txt".to_string()]);
    }
}
