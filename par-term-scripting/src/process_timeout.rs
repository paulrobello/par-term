//! Subprocess capture with one deadline for exit and both output streams.

use std::io::{self, Read};
#[cfg(unix)]
use std::os::fd::AsRawFd as PipeHandle;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle as PipeHandle;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use super::error::ScriptError;

const POLL_INTERVAL: Duration = Duration::from_millis(10);
const MAX_PIPE_BYTES: usize = 4 * 1024 * 1024;

/// Captured result of a subprocess that exited within its deadline.
#[derive(Debug)]
pub struct BoundedOutput {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

/// Capture both streams and exit status under one deadline. Each stream is
/// limited to 4 MiB. A nonzero exit is returned in the output, not as an error.
pub fn output_with_timeout(
    cmd: &mut Command,
    timeout: Duration,
) -> Result<BoundedOutput, ScriptError> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let started = Instant::now();
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ScriptError::Process(format!("failed to spawn: {e}")))?;
    let result = collect_output(&mut child, started, timeout);
    if result.is_err() {
        terminate_and_reap(child);
    }
    result.map_err(ScriptError::Process)
}

fn collect_output(
    child: &mut Child,
    started: Instant,
    timeout: Duration,
) -> Result<BoundedOutput, String> {
    let mut stdout = child.stdout.take().ok_or("stdout pipe unavailable")?;
    let mut stderr = child.stderr.take().ok_or("stderr pipe unavailable")?;
    let mut out = Vec::new();
    let mut err = Vec::new();
    let (mut out_eof, mut err_eof) = (false, false);
    loop {
        if started.elapsed() >= timeout {
            return Err(format!("timed out after {:.1}s", timeout.as_secs_f64()));
        }
        let mut progress = false;
        if !out_eof {
            (out_eof, progress) = drain_pipe(&mut stdout, &mut out, "stdout")?;
        }
        if !err_eof {
            let (eof, read) = drain_pipe(&mut stderr, &mut err, "stderr")?;
            err_eof = eof;
            progress |= read;
        }
        // Do not reap the leader while pipe collection can still fail. An
        // unreaped PID cannot be recycled before we signal its process group.
        if out_eof
            && err_eof
            && let Some(status) = child
                .try_wait()
                .map_err(|e| format!("failed while waiting: {e}"))?
        {
            return Ok(BoundedOutput {
                status,
                stdout: String::from_utf8_lossy(&out).into_owned(),
                stderr: String::from_utf8_lossy(&err).into_owned(),
            });
        }
        if !progress {
            std::thread::sleep(POLL_INTERVAL.min(timeout.saturating_sub(started.elapsed())));
        }
    }
}

fn drain_pipe(
    pipe: &mut (impl Read + PipeHandle),
    output: &mut Vec<u8>,
    name: &str,
) -> Result<(bool, bool), String> {
    let mut buf = [0; 8192];
    match read_ready(pipe, &mut buf) {
        Ok(Some(0)) => Ok((true, true)),
        Ok(Some(n)) => {
            if output.len() + n > MAX_PIPE_BYTES {
                return Err(format!("{name} exceeded {MAX_PIPE_BYTES} captured bytes"));
            }
            output.extend_from_slice(&buf[..n]);
            Ok((false, true))
        }
        Ok(None) => Ok((false, false)),
        Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok((false, true)),
        Err(e) => Err(format!("failed to read {name}: {e}")),
    }
}

#[cfg(unix)]
fn read_ready(pipe: &mut (impl Read + PipeHandle), buf: &mut [u8]) -> io::Result<Option<usize>> {
    let mut fd = libc::pollfd {
        fd: pipe.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: fd is live and this is the only reader of the pipe.
    match unsafe { libc::poll(&mut fd, 1, 0) } {
        -1 => Err(io::Error::last_os_error()),
        0 => Ok(None),
        _ => pipe.read(buf).map(Some),
    }
}

#[cfg(windows)]
fn read_ready(pipe: &mut (impl Read + PipeHandle), buf: &mut [u8]) -> io::Result<Option<usize>> {
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED};
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;

    let mut available = 0;
    // SAFETY: the handle is live and the only non-null output points to a u32.
    let ok = unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            &mut available,
            null_mut(),
        )
    };
    if ok == 0 {
        let e = io::Error::last_os_error();
        if matches!(
            e.raw_os_error().map(|code| code as u32),
            Some(ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED)
        ) {
            return Ok(Some(0));
        }
        return Err(e);
    }
    if available == 0 {
        return Ok(None);
    }
    let count = buf.len().min(available as usize);
    pipe.read(&mut buf[..count]).map(Some)
}

fn terminate_and_reap(mut child: Child) {
    #[cfg(unix)]
    {
        // SAFETY: the unreaped child owns the group ID established at spawn.
        if unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) } != 0 {
            let _ = child.kill();
        }
    }
    #[cfg(not(unix))]
    let _ = child.kill();

    if !matches!(child.try_wait(), Ok(Some(_))) {
        // Killing and reaping are separate operations. The OS wait must not
        // extend the caller's deadline.
        let _ = std::thread::Builder::new()
            .name("subprocess-reaper".into())
            .spawn(move || {
                if let Err(e) = child.wait() {
                    log::warn!("failed to reap subprocess: {e}");
                }
            });
    }
}

/// Run `cmd` and return its trimmed stdout, or `Err` on spawn failure, non-zero
/// exit, or timeout.
pub fn stdout_with_timeout(cmd: &mut Command, timeout: Duration) -> Result<String, ScriptError> {
    let out = output_with_timeout(cmd, timeout)?;
    if !out.status.success() {
        return Err(ScriptError::Process(format!("exited with {}", out.status)));
    }
    Ok(out.stdout.trim().to_string())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn captures_stdout_within_deadline() {
        let mut cmd = Command::new("echo");
        cmd.arg("hello");
        let out = stdout_with_timeout(&mut cmd, Duration::from_secs(5)).expect("echo should run");
        assert_eq!(out, "hello");
    }

    #[test]
    fn preserves_both_streams_and_nonzero_exit() {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "printf 'stdout'; printf 'stderr' >&2; exit 7"]);
        let out = output_with_timeout(&mut cmd, Duration::from_secs(5)).unwrap();
        assert_eq!(out.stdout, "stdout");
        assert_eq!(out.stderr, "stderr");
        assert_eq!(out.status.code(), Some(7));
    }

    #[test]
    fn kills_a_command_that_outlives_the_deadline() {
        let mut cmd = Command::new("sleep");
        cmd.arg("30");
        let start = Instant::now();
        let err = stdout_with_timeout(&mut cmd, Duration::from_millis(150))
            .expect_err("sleep 30 must not complete");
        assert!(
            err.to_string().contains("timed out"),
            "unexpected error: {err}"
        );
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn reports_spawn_failure() {
        let mut cmd = Command::new("par-term-no-such-binary-xyz");
        let err = stdout_with_timeout(&mut cmd, Duration::from_secs(1))
            .expect_err("missing binary must fail");
        assert!(
            err.to_string().contains("failed to spawn"),
            "unexpected error: {err}"
        );
    }
}
