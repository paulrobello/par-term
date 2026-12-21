//! Startup validation for the `--par-term-bin` path (PT-012).
//!
//! An unusable path used to be accepted silently, so the agent's par-term
//! MCP tools were unavailable with no warning at all. The harness now fails
//! fast, naming the path and the reason.

use std::path::Path;

/// Validate that `path` names an executable file that can host the
/// `par-term mcp-server` subprocess.
pub fn validate_par_term_bin(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("par-term binary not found: {}", path.display()));
    }
    if !path.is_file() {
        return Err(format!("par-term binary is not a file: {}", path.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path)
            .map_err(|e| format!("cannot stat {}: {e}", path.display()))?
            .permissions()
            .mode();
        if mode & 0o111 == 0 {
            return Err(format!(
                "par-term binary is not executable: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pt012_nonexistent_bin_rejected() {
        let err = validate_par_term_bin(Path::new("/nonexistent/par-term"))
            .expect_err("nonexistent path must be rejected");
        assert!(err.contains("not found"), "err: {err}");
        assert!(
            err.contains("/nonexistent/par-term"),
            "err must name path: {err}"
        );
    }

    #[test]
    fn pt012_directory_bin_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let err = validate_par_term_bin(dir.path()).expect_err("directory must be rejected");
        assert!(err.contains("not a file"), "err: {err}");
    }

    /// PT-012: a plain file without the executable bit must be rejected.
    #[test]
    #[cfg(unix)]
    fn pt012_non_executable_bin_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("par-term");
        std::fs::write(&path, "#!/bin/sh\n").expect("write");
        let err = validate_par_term_bin(&path).expect_err("must be rejected");
        assert!(err.contains("not executable"), "err: {err}");
    }

    #[test]
    fn pt012_valid_executable_accepted() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("par-term");
        std::fs::write(&path, "#!/bin/sh\n").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        validate_par_term_bin(&path).expect("valid executable must be accepted");
    }
}
