//! Shell integration installation logic.
//!
//! This module handles installing and uninstalling shell integration scripts for
//! bash, zsh, and fish shells. It:
//! - Embeds shell scripts via `include_str!`
//! - Detects the current shell from $SHELL
//! - Writes scripts to `~/.config/par-term/shell_integration.{bash,zsh,fish}`
//! - Adds marker-wrapped source lines to RC files
//! - Supports clean uninstall that safely removes the marker blocks
//!
//! RC files are rewritten through [`write_rc_file`], which stages the new
//! contents in a sibling temp file and renames it into place while keeping the
//! file's existing mode. Everything else in this module writes par-term's own
//! reconstructable content and uses a plain `fs::write`.
//!
//! # Error Handling Convention
//!
//! Private helpers use `Result<(), String>` for simple string errors that are
//! surfaced to the caller for display. New code added to this module should
//! follow the same pattern.

use par_term_config::atomic_save::save_string_atomic_preserving_mode;
use par_term_config::{Config, ShellType};
use std::fs;
use std::path::{Path, PathBuf};

// Embedded shell integration scripts
const BASH_SCRIPT: &str = include_str!("../../shell_integration/par_term_shell_integration.bash");
const ZSH_SCRIPT: &str = include_str!("../../shell_integration/par_term_shell_integration.zsh");
const FISH_SCRIPT: &str = include_str!("../../shell_integration/par_term_shell_integration.fish");
const POWERSHELL_SCRIPT: &str =
    include_str!("../../shell_integration/par_term_shell_integration.ps1");

// Embedded file transfer utility scripts
const PT_DL_SCRIPT: &str = include_str!("../../shell_integration/pt-dl");
const PT_UL_SCRIPT: &str = include_str!("../../shell_integration/pt-ul");
const PT_IMGCAT_SCRIPT: &str = include_str!("../../shell_integration/pt-imgcat");

/// Marker comments for identifying our additions to RC files
const MARKER_START: &str = "# >>> par-term shell integration >>>";
const MARKER_END: &str = "# <<< par-term shell integration <<<";

/// Result of installation
#[derive(Debug)]
pub struct InstallResult {
    /// Shell type that was installed
    pub shell: ShellType,
    /// Path where the integration script was written
    pub script_path: PathBuf,
    /// Path to the RC file that was modified
    pub rc_file: PathBuf,
    /// Whether a shell restart is needed to activate
    pub needs_restart: bool,
}

/// Result of uninstallation
#[derive(Debug, Default)]
pub struct UninstallResult {
    /// RC files that were successfully cleaned
    pub cleaned: Vec<PathBuf>,
    /// RC files that need manual cleanup (markers found but couldn't remove)
    pub needs_manual: Vec<PathBuf>,
    /// Integration script files that were removed
    pub scripts_removed: Vec<PathBuf>,
}

/// Install file transfer utility scripts to the bin directory
///
/// Creates `~/.config/par-term/bin/` and writes `pt-dl`, `pt-ul`, `pt-imgcat`
/// with executable permissions.
fn install_utilities() -> Result<PathBuf, String> {
    let bin_dir = Config::shell_integration_dir().join("bin");
    fs::create_dir_all(&bin_dir)
        .map_err(|e| format!("Failed to create bin directory {:?}: {}", bin_dir, e))?;

    let utilities: &[(&str, &str)] = &[
        ("pt-dl", PT_DL_SCRIPT),
        ("pt-ul", PT_UL_SCRIPT),
        ("pt-imgcat", PT_IMGCAT_SCRIPT),
    ];

    for (name, content) in utilities {
        let path = bin_dir.join(name);
        fs::write(&path, content).map_err(|e| format!("Failed to write {:?}: {}", path, e))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o755);
            fs::set_permissions(&path, perms)
                .map_err(|e| format!("Failed to set permissions on {:?}: {}", path, e))?;
        }
    }

    Ok(bin_dir)
}

/// Install shell integration for detected or specified shell
///
/// # Arguments
/// * `shell` - Optional shell type override. If None, detects from $SHELL
///
/// # Returns
/// * `Ok(InstallResult)` - Installation succeeded
/// * `Err(String)` - Installation failed with error message
pub fn install(shell: Option<ShellType>) -> Result<InstallResult, String> {
    let shell = shell.unwrap_or_else(detected_shell);

    if shell == ShellType::Unknown {
        return Err(
            "Could not detect shell type. Please specify shell manually (bash, zsh, or fish)."
                .to_string(),
        );
    }

    // Get the script content for this shell
    let script_content = get_script_content(shell);

    // Get the integration directory
    let integration_dir = Config::shell_integration_dir();

    // Create the directory if it doesn't exist
    fs::create_dir_all(&integration_dir)
        .map_err(|e| format!("Failed to create directory {:?}: {}", integration_dir, e))?;

    // Write the script file
    let script_filename = format!("shell_integration.{}", shell.extension());
    let script_path = integration_dir.join(&script_filename);

    fs::write(&script_path, script_content)
        .map_err(|e| format!("Failed to write script to {:?}: {}", script_path, e))?;

    // Install file transfer utilities to bin directory
    install_utilities()?;

    // Get the RC file(s) and add the source block. Windows PowerShell 5.1
    // keeps its own profile tree (Documents\WindowsPowerShell\profile.ps1),
    // so a PowerShell install patches both editions; the 5.1 patch is
    // best-effort — the pwsh profile is the install result's rc_file.
    let rc_file = get_rc_file(shell)?;
    add_to_rc_file(&rc_file, shell)?;
    #[cfg(windows)]
    if shell == ShellType::PowerShell {
        if let Some(doc) = dirs::document_dir() {
            let five_one = doc.join("WindowsPowerShell").join("profile.ps1");
            if let Err(e) = add_to_rc_file(&five_one, ShellType::PowerShell) {
                log::warn!("PowerShell rc-file integration failed: {e}");
            }
        }
    }

    Ok(InstallResult {
        shell,
        script_path,
        rc_file,
        needs_restart: true,
    })
}

/// Uninstall shell integration for all supported shells
///
/// Removes integration scripts and cleans up RC files for bash, zsh, and fish.
///
/// # Returns
/// * `Ok(UninstallResult)` - Uninstallation completed (may have partial success)
/// * `Err(String)` - Critical error during uninstallation
pub fn uninstall() -> Result<UninstallResult, String> {
    let mut result = UninstallResult::default();

    // Clean up RC files for all shell types
    for shell in [
        ShellType::Bash,
        ShellType::Zsh,
        ShellType::Fish,
        ShellType::PowerShell,
    ] {
        if let Ok(rc_file) = get_rc_file(shell)
            && rc_file.exists()
        {
            match remove_from_rc_file(&rc_file) {
                Ok(true) => result.cleaned.push(rc_file),
                Ok(false) => { /* No markers found, nothing to do */ }
                Err(_) => result.needs_manual.push(rc_file),
            }
        }
    }

    // Remove integration script files
    let integration_dir = Config::shell_integration_dir();
    for shell in [
        ShellType::Bash,
        ShellType::Zsh,
        ShellType::Fish,
        ShellType::PowerShell,
    ] {
        let script_filename = format!("shell_integration.{}", shell.extension());
        let script_path = integration_dir.join(&script_filename);

        if script_path.exists() && fs::remove_file(&script_path).is_ok() {
            result.scripts_removed.push(script_path);
        }
    }

    // Remove bin directory with file transfer utilities
    let bin_dir = integration_dir.join("bin");
    if bin_dir.exists()
        && let Err(e) = fs::remove_dir_all(&bin_dir)
    {
        log::warn!("integration bin dir removal failed: {e}");
    }

    Ok(result)
}

/// Check if shell integration is installed for the detected shell
///
/// Returns true if:
/// - The integration script file exists
/// - The RC file contains our marker block
pub fn is_installed() -> bool {
    let shell = detected_shell();
    if shell == ShellType::Unknown {
        return false;
    }

    // Check if script file exists
    let integration_dir = Config::shell_integration_dir();
    let script_filename = format!("shell_integration.{}", shell.extension());
    let script_path = integration_dir.join(&script_filename);

    if !script_path.exists() {
        return false;
    }

    // Check if RC file has our markers
    if let Ok(rc_file) = get_rc_file(shell)
        && let Ok(content) = fs::read_to_string(&rc_file)
    {
        return content.contains(MARKER_START) && content.contains(MARKER_END);
    }

    false
}

/// Detect shell type from $SHELL environment variable
pub fn detected_shell() -> ShellType {
    ShellType::detect()
}

/// Get the script content for a given shell type
fn get_script_content(shell: ShellType) -> &'static str {
    match shell {
        ShellType::Bash => BASH_SCRIPT,
        ShellType::Zsh => ZSH_SCRIPT,
        ShellType::Fish => FISH_SCRIPT,
        ShellType::PowerShell => POWERSHELL_SCRIPT,
        ShellType::Unknown => BASH_SCRIPT, // Fallback to bash
    }
}

/// Get the RC file path for a given shell type
fn get_rc_file(shell: ShellType) -> Result<PathBuf, String> {
    let home = dirs::home_dir().ok_or("Could not determine home directory")?;

    let rc_file = match shell {
        ShellType::Bash => {
            // Prefer .bashrc if it exists, otherwise .bash_profile
            let bashrc = home.join(".bashrc");
            let bash_profile = home.join(".bash_profile");
            if bashrc.exists() {
                bashrc
            } else {
                bash_profile
            }
        }
        ShellType::Zsh => home.join(".zshrc"),
        ShellType::Fish => {
            // Fish config is at ~/.config/fish/config.fish
            let xdg_config = std::env::var("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|_| home.join(".config"));
            xdg_config.join("fish").join("config.fish")
        }
        ShellType::PowerShell => {
            // pwsh 7 on Windows: Documents\PowerShell\profile.ps1 (the
            // CurrentUserAllHosts profile). Cross-platform pwsh uses the
            // XDG config dir instead.
            #[cfg(windows)]
            {
                if let Some(doc) = dirs::document_dir() {
                    return Ok(doc.join("PowerShell").join("profile.ps1"));
                }
                return Err("Could not determine the Documents directory".to_string());
            }
            #[cfg(not(windows))]
            {
                let xdg_config = std::env::var("XDG_CONFIG_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|_| home.join(".config"));
                xdg_config.join("powershell").join("profile.ps1")
            }
        }
        ShellType::Unknown => return Err("Unknown shell type".to_string()),
    };

    Ok(rc_file)
}

/// Add the source line to the RC file, wrapped in markers
fn add_to_rc_file(rc_file: &Path, shell: ShellType) -> Result<(), String> {
    // Read existing content (or empty string if file doesn't exist)
    let existing_content = if rc_file.exists() {
        fs::read_to_string(rc_file).map_err(|e| format!("Failed to read {:?}: {}", rc_file, e))?
    } else {
        // Create parent directories if needed
        if let Some(parent) = rc_file.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create directory {:?}: {}", parent, e))?;
        }
        String::new()
    };

    // Check if our markers already exist
    let new_content = if existing_content.contains(MARKER_START) {
        // Remove existing block and add fresh one
        let cleaned = remove_marker_block(&existing_content);
        format!("{}\n{}", cleaned.trim_end(), generate_source_block(shell))
    } else if existing_content.is_empty() {
        generate_source_block(shell)
    } else if existing_content.ends_with('\n') {
        format!("{}\n{}", existing_content, generate_source_block(shell))
    } else {
        format!("{}\n\n{}", existing_content, generate_source_block(shell))
    };

    write_rc_file(rc_file, &new_content)
}

/// Replace an RC file's contents atomically, keeping the mode the user gave it.
///
/// This is a full rewrite of a file par-term did not author and cannot
/// reconstruct, so a partial write is the worst outcome in the module: a
/// truncated `.zshrc` breaks the user's login shell. The write is staged in a
/// sibling temp file and renamed, so a crash leaves either the old file or the
/// new one.
///
/// The mode is **preserved, not forced to `0o600`** — unlike par-term's own
/// state files, an rc file belongs to the user and may legitimately be
/// group-readable.
fn write_rc_file(rc_file: &Path, contents: &str) -> Result<(), String> {
    save_string_atomic_preserving_mode(rc_file, contents)
        .map_err(|e| format!("Failed to write {:?}: {:#}", rc_file, e))
}

/// Remove our marker block from an RC file
///
/// Returns Ok(true) if markers were found and removed,
/// Ok(false) if no markers were found,
/// Err if file couldn't be read/written
fn remove_from_rc_file(rc_file: &Path) -> Result<bool, String> {
    let content =
        fs::read_to_string(rc_file).map_err(|e| format!("Failed to read {:?}: {}", rc_file, e))?;

    if !content.contains(MARKER_START) {
        return Ok(false);
    }

    let cleaned = remove_marker_block(&content);

    // Only write if content changed
    if cleaned != content {
        write_rc_file(rc_file, &cleaned)?;
    }

    Ok(true)
}

/// Convert an absolute path to a `$HOME`-relative string when possible.
///
/// `/Users/alice/.config/par-term/bin` → `$HOME/.config/par-term/bin`
fn home_relative_str(path: &Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rel) = path.strip_prefix(&home)
    {
        return format!("$HOME/{}", rel.display());
    }
    path.display().to_string()
}

/// Escape `s` for a double-quoted POSIX shell string (bash/zsh).
///
/// Inside double quotes only `\`, `"`, `$`, and the backtick are special;
/// backslashing each makes it literal. The `$` escape is what stops a
/// hostile path from becoming `$(...)` command substitution (SEC-019).
fn posix_dq_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' | '$' | '`' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Escape `s` for a double-quoted fish string. Fish's special set inside
/// double quotes is `\`, `"`, and `$` (the backtick is literal there).
fn fish_dq_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' | '$' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Escape `s` for a double-quoted PowerShell string, where the backtick is
/// the escape character for `"`, `$`, and itself.
fn powershell_dq_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' | '$' | '`' => {
                out.push('`');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Render `path_str` (from [`home_relative_str`]) as one double-quoted shell
/// literal for `shell`, keeping the `$HOME` prefix expandable while escaping
/// every other character that could expand or close the string.
///
/// Without the escape (SEC-019) a quote, backtick, or `$()` inside the
/// configured path — e.g. a hostile `XDG_CONFIG_HOME` — became code executed
/// by every later shell startup. Ordinary paths pass through byte-for-byte,
/// so this changes nothing for the standard layout.
fn quote_path_for_shell(shell: ShellType, path_str: &str) -> String {
    let escape = |s: &str| match shell {
        ShellType::PowerShell => powershell_dq_escape(s),
        ShellType::Fish => fish_dq_escape(s),
        _ => posix_dq_escape(s),
    };
    let escaped = if let Some(rest) = path_str.strip_prefix("$HOME") {
        format!("$HOME{}", escape(rest))
    } else {
        escape(path_str)
    };
    format!("\"{escaped}\"")
}

/// Generate the source block with markers for a given shell
fn generate_source_block(shell: ShellType) -> String {
    let integration_dir = Config::shell_integration_dir();
    let script_filename = format!("shell_integration.{}", shell.extension());
    let script_path = integration_dir.join(&script_filename);
    let bin_dir = integration_dir.join("bin");

    let script_path_str = home_relative_str(&script_path);
    let bin_dir_str = home_relative_str(&bin_dir);
    build_source_block(shell, &script_path_str, &bin_dir_str)
}

/// Build the marked shell-source block from `$HOME`-relative path strings.
///
/// Pure helper so the escaping (SEC-019) can be tested without touching the
/// real config directory.
fn build_source_block(shell: ShellType, script_path_str: &str, bin_dir_str: &str) -> String {
    let script_q = quote_path_for_shell(shell, script_path_str);
    let bin_q = quote_path_for_shell(shell, bin_dir_str);

    match shell {
        ShellType::PowerShell => {
            // PowerShell block: PATH separator is ';' and sourcing is a dot
            format!(
                "{}\nif (Test-Path {}) {{\n    $env:PATH = {} + ';' + \"$env:PATH\"\n}}\nif (Test-Path {}) {{\n    . {}\n}}\n{}\n",
                MARKER_START, bin_q, bin_q, script_q, script_q, MARKER_END
            )
        }
        ShellType::Fish => {
            // Fish uses 'source' command with different syntax
            format!(
                "{}\nif test -d {}\n    set -gx PATH {} $PATH\nend\nif test -f {}\n    source {}\nend\n{}\n",
                MARKER_START, bin_q, bin_q, script_q, script_q, MARKER_END
            )
        }
        _ => {
            // Bash and Zsh use similar syntax
            format!(
                "{}\nif [ -d {} ]; then\n    export PATH={}:$PATH\nfi\nif [ -f {} ]; then\n    source {}\nfi\n{}\n",
                MARKER_START, bin_q, bin_q, script_q, script_q, MARKER_END
            )
        }
    }
}

/// Remove the marker block from content, preserving surrounding content
fn remove_marker_block(content: &str) -> String {
    let mut result = String::new();
    let mut in_block = false;
    let mut found_block = false;

    for line in content.lines() {
        if line.trim() == MARKER_START {
            in_block = true;
            found_block = true;
            continue;
        }
        if line.trim() == MARKER_END {
            in_block = false;
            continue;
        }
        if !in_block {
            result.push_str(line);
            result.push('\n');
        }
    }

    // If we found and removed a block, clean up extra blank lines
    if found_block {
        // Remove trailing blank lines that may have accumulated
        let trimmed = result.trim_end();
        if trimmed.is_empty() {
            String::new()
        } else {
            format!("{}\n", trimmed)
        }
    } else {
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SEC-019: a hostile path must reach the rc block as inert text in all
    /// three dialects. Every special character that could expand or close
    /// the double-quoted string inside the emitted block must be escaped.
    #[test]
    fn hostile_paths_are_escaped_in_every_shell_dialect() {
        let evil = "$HOME/'$(touch /tmp/pwned)`rm -rf /`\" x\"y\\z";

        for shell in [ShellType::Bash, ShellType::Zsh] {
            let block = build_source_block(shell, "$HOME/.\"$(evil)`b`/bin", "$HOME/bin");
            // The hostile path reaches the `source` line; every `"` `$` `` ` ``
            // `\` inside it must be backslashed there.
            let inner = block
                .lines()
                .find(|l| l.contains("source "))
                .expect("source line");
            assert!(
                !inner.contains("$HOME/.\""),
                "unescaped quote reached the {} block: {inner}",
                shell.extension()
            );
            assert!(
                inner.contains("\\$(evil)"),
                "the $ in the hostile path must be escaped: {inner}"
            );
            assert!(
                inner.contains("\\`b\\`"),
                "the backticks in the hostile path must be escaped: {inner}"
            );
        }

        let fish_block = build_source_block(ShellType::Fish, evil, "$HOME/.config/par-term/bin");
        assert!(
            !fish_block.contains("\\`"),
            "backtick must stay literal in fish: {fish_block}"
        );
        let ps_block =
            build_source_block(ShellType::PowerShell, "$HOME/.`whoami`/bin", "$HOME/bin");
        assert!(
            ps_block.contains("``whoami``"),
            "PowerShell backticks must be doubled (literal): {ps_block}"
        );
    }

    /// SEC-019: the PATH export for bash/zsh must not contain an unescaped
    /// `$(...)` when the path carries one.
    #[test]
    fn command_substitution_is_neutralized_in_posix_blocks() {
        let block = build_source_block(
            ShellType::Bash,
            "$HOME/.config/$(touch /tmp/pwned)/par-term/bin",
            "$HOME/.config/par-term/bin",
        );
        // The `$(` must arrive backslashed (inert inside double quotes), not
        // bare.
        assert!(
            block.contains("\\$(touch /tmp/pwned)"),
            "the command substitution must be escaped, not bare: {block}"
        );
        assert!(
            !block.contains("$HOME/.config/$("),
            "an unescaped command substitution reached the block: {block}"
        );
    }

    /// Ordinary paths emit the same block shape as before the fix.
    #[test]
    fn ordinary_paths_keep_the_block_shape() {
        let block = build_source_block(
            ShellType::Zsh,
            "$HOME/.config/par-term/shell_integration.zsh",
            "$HOME/.config/par-term/bin",
        );
        assert!(block.contains("export PATH=\"$HOME/.config/par-term/bin\":$PATH"));
        assert!(block.contains("source \"$HOME/.config/par-term/shell_integration.zsh\""));
        let fish = build_source_block(
            ShellType::Fish,
            "$HOME/.config/par-term/shell_integration.fish",
            "$HOME/.config/par-term/bin",
        );
        assert!(fish.contains("set -gx PATH \"$HOME/.config/par-term/bin\" $PATH"));
        let ps = build_source_block(
            ShellType::PowerShell,
            "$HOME/.config/par-term/shell_integration.ps1",
            "$HOME/.config/par-term/bin",
        );
        assert!(ps.contains("$env:PATH = \"$HOME/.config/par-term/bin\" + ';' + \"$env:PATH\""));
    }

    /// The escape helpers cover their dialect's special characters and leave
    /// ordinary text untouched.
    #[test]
    fn escape_helpers_cover_their_special_sets() {
        assert_eq!(posix_dq_escape("plain/path"), "plain/path");
        assert_eq!(posix_dq_escape("a\"b$c`d\\e"), "a\\\"b\\$c\\`d\\\\e");
        assert_eq!(fish_dq_escape("a\"b$c`d\\e"), "a\\\"b\\$c`d\\\\e");
        assert_eq!(powershell_dq_escape("a\"b$c`d\\e"), "a`\"b`$c``d\\e");
    }

    #[test]
    fn test_remove_marker_block() {
        let content = format!(
            "# existing content\n{}\nsource something\n{}\n# more content\n",
            MARKER_START, MARKER_END
        );
        let result = remove_marker_block(&content);
        assert!(!result.contains(MARKER_START));
        assert!(!result.contains(MARKER_END));
        assert!(result.contains("# existing content"));
        assert!(result.contains("# more content"));
        assert!(!result.contains("source something"));
    }

    #[test]
    fn test_remove_marker_block_no_markers() {
        let content = "# just some content\nno markers here\n";
        let result = remove_marker_block(content);
        assert_eq!(result, content);
    }

    #[test]
    fn test_generate_source_block_bash() {
        let block = generate_source_block(ShellType::Bash);
        assert!(block.contains(MARKER_START));
        assert!(block.contains(MARKER_END));
        assert!(block.contains("source"));
        assert!(block.contains(".bash"));
        assert!(block.contains("export PATH="));
        assert!(block.contains("$HOME/"));
    }

    #[test]
    fn test_generate_source_block_zsh() {
        let block = generate_source_block(ShellType::Zsh);
        assert!(block.contains(MARKER_START));
        assert!(block.contains(MARKER_END));
        assert!(block.contains("source"));
        assert!(block.contains(".zsh"));
        assert!(block.contains("export PATH="));
        assert!(block.contains("$HOME/"));
    }

    #[test]
    fn test_generate_source_block_fish() {
        let block = generate_source_block(ShellType::Fish);
        assert!(block.contains(MARKER_START));
        assert!(block.contains(MARKER_END));
        assert!(block.contains("source"));
        assert!(block.contains(".fish"));
        // Fish uses different syntax
        assert!(block.contains("if test -f"));
        assert!(block.contains("end"));
        assert!(block.contains("set -gx PATH"));
        assert!(block.contains("$HOME/"));
    }

    #[test]
    fn test_get_script_content() {
        // Just verify we get non-empty content
        assert!(!get_script_content(ShellType::Bash).is_empty());
        assert!(!get_script_content(ShellType::Zsh).is_empty());
        assert!(!get_script_content(ShellType::Fish).is_empty());
    }

    #[test]
    fn test_detected_shell() {
        // This will return whatever $SHELL is set to in the test environment
        // We just verify it doesn't panic
        let _shell = detected_shell();
    }

    /// The installer rewrites the whole file, so the user's own lines must come
    /// back byte-for-byte with only our block appended.
    #[test]
    fn test_add_to_rc_file_preserves_user_content() {
        let temp = tempfile::tempdir().expect("tempdir");
        let rc_file = temp.path().join(".zshrc");
        let original = "export EDITOR=vim\nalias ll='ls -la'\n";
        fs::write(&rc_file, original).expect("seed rc file");

        add_to_rc_file(&rc_file, ShellType::Zsh).expect("install into rc file");

        let updated = fs::read_to_string(&rc_file).expect("read rc file");
        assert!(updated.starts_with(original), "user content was altered");
        assert!(updated.contains(MARKER_START));
        assert!(updated.contains(MARKER_END));
    }

    /// The fish path on a machine with no fish config: the rc file and its
    /// parent directory both have to be created.
    #[test]
    fn test_add_to_rc_file_creates_a_missing_file_and_parent() {
        let temp = tempfile::tempdir().expect("tempdir");
        let rc_file = temp.path().join("fish").join("config.fish");

        add_to_rc_file(&rc_file, ShellType::Fish).expect("install into a missing rc file");

        let created = fs::read_to_string(&rc_file).expect("read rc file");
        assert!(created.starts_with(MARKER_START));
        assert!(created.contains("set -gx PATH"));
    }

    /// Installing twice must replace the block rather than stack a second copy.
    #[test]
    fn test_add_to_rc_file_is_idempotent() {
        let temp = tempfile::tempdir().expect("tempdir");
        let rc_file = temp.path().join(".zshrc");
        fs::write(&rc_file, "export EDITOR=vim\n").expect("seed rc file");

        add_to_rc_file(&rc_file, ShellType::Zsh).expect("first install");
        add_to_rc_file(&rc_file, ShellType::Zsh).expect("second install");

        let updated = fs::read_to_string(&rc_file).expect("read rc file");
        assert_eq!(updated.matches(MARKER_START).count(), 1);
        assert!(updated.contains("export EDITOR=vim"));
    }

    #[test]
    fn test_remove_from_rc_file_restores_user_content() {
        let temp = tempfile::tempdir().expect("tempdir");
        let rc_file = temp.path().join(".bashrc");
        fs::write(&rc_file, "export EDITOR=vim\n").expect("seed rc file");

        add_to_rc_file(&rc_file, ShellType::Bash).expect("install");
        assert!(remove_from_rc_file(&rc_file).expect("uninstall"));

        let updated = fs::read_to_string(&rc_file).expect("read rc file");
        assert_eq!(updated, "export EDITOR=vim\n");
    }

    /// An rc file is the user's, not par-term's: a group-readable `.zshrc` must
    /// stay group-readable after the installer rewrites it.
    #[cfg(unix)]
    #[test]
    fn test_rc_file_mode_is_preserved() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().expect("tempdir");
        let rc_file = temp.path().join(".zshrc");
        fs::write(&rc_file, "export EDITOR=vim\n").expect("seed rc file");
        fs::set_permissions(&rc_file, fs::Permissions::from_mode(0o644)).expect("chmod");

        add_to_rc_file(&rc_file, ShellType::Zsh).expect("install");

        let mode = fs::metadata(&rc_file)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o644, "expected 0644 to survive, got {mode:o}");
    }

    /// A rewrite must never leave debris beside the rc file for the next
    /// install to trip over.
    #[test]
    fn test_rc_file_rewrite_leaves_no_staging_file() {
        let temp = tempfile::tempdir().expect("tempdir");
        let rc_file = temp.path().join(".zshrc");
        fs::write(&rc_file, "export EDITOR=vim\n").expect("seed rc file");

        add_to_rc_file(&rc_file, ShellType::Zsh).expect("install");

        let entries: Vec<String> = fs::read_dir(temp.path())
            .expect("read_dir")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec![".zshrc".to_string()]);
    }

    #[test]
    fn test_utility_scripts_embedded() {
        // Verify that utility scripts are non-empty and start with shebang
        assert!(!PT_DL_SCRIPT.is_empty());
        assert!(!PT_UL_SCRIPT.is_empty());
        assert!(!PT_IMGCAT_SCRIPT.is_empty());
        assert!(PT_DL_SCRIPT.starts_with("#!/bin/sh"));
        assert!(PT_UL_SCRIPT.starts_with("#!/bin/sh"));
        assert!(PT_IMGCAT_SCRIPT.starts_with("#!/bin/sh"));
    }

    #[test]
    fn test_powershell_script_embedded() {
        assert!(!POWERSHELL_SCRIPT.is_empty());
        assert!(POWERSHELL_SCRIPT.contains("ShellIntegrationVersion=1;shell=powershell"));
        assert!(POWERSHELL_SCRIPT.contains("PSConsoleHostReadLine"));
    }

    #[test]
    fn test_generate_source_block_powershell() {
        let block = generate_source_block(ShellType::PowerShell);
        assert!(block.contains(MARKER_START));
        assert!(block.contains(MARKER_END));
        assert!(block.contains("Test-Path"));
        assert!(block.contains("$env:PATH"));
        assert!(block.contains(". \""));
        assert!(block.contains("$HOME/"));
    }
}
