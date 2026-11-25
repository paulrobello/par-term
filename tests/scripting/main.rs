//! Integration tests for the scripting system.
//!
//! Covers: script configuration, integration with manager/process,
//! command dispatch, observer bridge, and protocol serialization.

/// The Python interpreter to drive from tests.
///
/// Resolved rather than hardcoded to `python3`: the official Windows
/// distribution installs `python.exe` and `py.exe` but no `python3`, so a
/// literal `"python3"` fails there even when Python is correctly installed.
/// Uses the same resolution as production code.
///
/// The first call also runs the interpreter once and waits for its answer.
/// A host can hold back a process start for longer than
/// [`SCRIPT_OUTPUT_TIMEOUT`]: the windows-latest CI runner has taken more
/// than 30 seconds to start Python. That wait is paid here, once, with its
/// own budget, instead of by whichever tests happen to start scripts first.
pub fn python_cmd() -> &'static str {
    static PYTHON: std::sync::OnceLock<Result<&'static str, String>> = std::sync::OnceLock::new();
    match PYTHON.get_or_init(|| {
        let python = par_term_scripting::manager::python_interpreter()
            .ok_or_else(|| "no Python interpreter (python3/python/py) on PATH".to_string())?;
        warm_until_output(python, WARMUP_ARGS, WARMUP_TIMEOUT, WARMUP_ATTEMPTS)?;
        Ok(python)
    }) {
        Ok(python) => python,
        Err(message) => panic!("scripting tests need a Python interpreter that answers: {message}"),
    }
}

/// How long to wait for a spawned script to produce the output a test expects.
///
/// Generous on purpose. These tests used to sleep a fixed 500 ms, which is
/// shorter than a cold Python start on a Windows CI runner — interpreter
/// startup plus Defender scanning the interpreter and the stdlib it imports.
/// That made the whole scripting suite pass or fail depending on whether
/// something else had already warmed Python, which is what made Windows CI
/// look flaky. Waiting for the output itself is faster in the common case. A
/// start slower than this is handled once by [`python_cmd`] before any test
/// runs.
pub const SCRIPT_OUTPUT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Interval between polls while waiting for script output.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// The interpreter run [`python_cmd`] makes to prove the interpreter answers.
const WARMUP_ARGS: &[&str] = &["-c", "import sys; print(sys.version_info[0], flush=True)"];

/// How long one interpreter warm-up attempt waits for the first output line.
const WARMUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Interpreter starts attempted before the tests give up on the host. A silent
/// start is killed and tried again, so a stalled host is outlasted, not fought.
const WARMUP_ATTEMPTS: u32 = 3;

/// The most stderr kept from a process that ended before it answered.
const STDERR_HEAD_BYTES: u64 = 2048;

/// Drain `read` repeatedly until `enough` accepts what has accumulated, or
/// [`SCRIPT_OUTPUT_TIMEOUT`] expires.
///
/// Accumulates across polls because the `read_commands`/`read_errors` pair
/// drains its buffer — a script's output can arrive split over several reads,
/// and a single late read would lose the earlier half.
///
/// Returns whatever was collected; on timeout that is the partial output, so
/// the caller's assertion reports the real shortfall rather than a timeout.
pub fn drain_until<T>(mut read: impl FnMut() -> Vec<T>, enough: impl Fn(&[T]) -> bool) -> Vec<T> {
    let deadline = std::time::Instant::now() + SCRIPT_OUTPUT_TIMEOUT;
    let mut collected = Vec::new();
    loop {
        collected.extend(read());
        if enough(&collected) || std::time::Instant::now() >= deadline {
            return collected;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Wait for `cond` to hold, up to [`SCRIPT_OUTPUT_TIMEOUT`].
///
/// Returns whether it held, so callers assert on the result.
pub fn wait_until(mut cond: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + SCRIPT_OUTPUT_TIMEOUT;
    loop {
        if cond() {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

mod script_auto_start_tests;
mod script_command_dispatch_tests;
mod script_integration_tests;
mod script_manager_tests;
mod script_observer_tests;
mod script_process_tests;
mod script_protocol_tests;
mod scripting_config_tests;

#[derive(Debug, PartialEq, Eq)]
enum NoOutput {
    /// The process could not be started.
    Spawn(String),
    /// The process ended before it printed a line.
    Exited { code: Option<i32>, stderr: String },
    /// The process was still silent when its wait ended, so it was killed.
    TimedOut,
}

/// Start `command` with `args` and return its first stdout line, waiting up to
/// `timeout` for it.
fn first_output_line(
    command: &str,
    args: &[&str],
    timeout: std::time::Duration,
) -> Result<String, NoOutput> {
    use std::io::{BufRead, BufReader, Read};
    use std::sync::mpsc;
    use std::time::Instant;

    let mut child = std::process::Command::new(command)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| NoOutput::Spawn(e.to_string()))?;

    let stdout = child.stdout.take().expect("stdout is piped");
    let (line_tx, line_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(stdout).read_line(&mut line);
        let _ = line_tx.send(line);
    });

    let stderr = child.stderr.take().expect("stderr is piped");
    let stderr_head = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let sink = std::sync::Arc::clone(&stderr_head);
    let stderr_thread = std::thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut head = Vec::new();
        let _ = (&mut reader).take(STDERR_HEAD_BYTES).read_to_end(&mut head);
        *sink.lock().unwrap_or_else(|e| e.into_inner()) =
            String::from_utf8_lossy(&head).into_owned();
        // Keep draining so the child never blocks on a full stderr pipe.
        let _ = reader.read_to_end(&mut Vec::new());
    });

    let deadline = Instant::now() + timeout;
    loop {
        match line_rx.recv_timeout(POLL_INTERVAL) {
            Ok(line) if !line.is_empty() => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(line);
            }
            // End of stdout without a line: the process is ending or has ended.
            Ok(_) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                let code = child.wait().ok().and_then(|status| status.code());
                let _ = stderr_thread.join();
                let stderr = stderr_head
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                return Err(NoOutput::Exited { code, stderr });
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(NoOutput::TimedOut);
                }
            }
        }
    }
}

/// Start `command` up to `attempts` times and wait up to `timeout` each time
/// for a start that prints a line.
///
/// A start that stays silent is killed and tried again, so a host that stalls
/// process starts for a while is outlasted by a later start. A start that ends
/// or cannot be made is reported at once.
fn warm_until_output(
    command: &str,
    args: &[&str],
    timeout: std::time::Duration,
    attempts: u32,
) -> Result<(), String> {
    for attempt in 1..=attempts {
        match first_output_line(command, args, timeout) {
            Ok(_) => return Ok(()),
            Err(NoOutput::Spawn(e)) => return Err(format!("could not start '{command}': {e}")),
            Err(NoOutput::Exited { code, stderr }) => {
                return Err(format!(
                    "'{command}' ended before it printed a line (exit status {code:?}): {}",
                    stderr.trim()
                ));
            }
            Err(NoOutput::TimedOut) => eprintln!(
                "scripting tests: '{command}' printed nothing within {timeout:?} (attempt {attempt} of {attempts})"
            ),
        }
    }
    Err(format!(
        "'{command}' printed nothing within {timeout:?} in {attempts} attempt(s), so this host is not starting it"
    ))
}

#[cfg(test)]
mod interpreter_warmup_tests {
    use super::*;

    fn python() -> &'static str {
        par_term_scripting::manager::python_interpreter()
            .expect("these tests require a Python interpreter (python3/python/py) on PATH")
    }

    fn marker(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "par-term-warmup-{name}-{}.marker",
            std::process::id()
        ))
    }

    /// Prints `ready` once the marker file exists. Before that it creates the
    /// marker and stays silent.
    const ANSWER_ON_SECOND_RUN: &str = "import sys, time, pathlib\nmarker = pathlib.Path(sys.argv[1])\nif marker.exists():\n    print('ready', flush=True)\nelse:\n    marker.write_text('1')\n    time.sleep(30)\n";

    #[test]
    fn first_output_line_waits_for_a_process_that_answers_late() {
        let started = std::time::Instant::now();
        let line = first_output_line(
            python(),
            &[
                "-c",
                "import time; time.sleep(1); print('ready', flush=True)",
            ],
            std::time::Duration::from_secs(20),
        )
        .expect("the interpreter answers within the wait");
        assert!(line.contains("ready"), "got {:?}", line);
        assert!(
            started.elapsed() >= std::time::Duration::from_secs(1),
            "returned before the process could answer"
        );
    }

    #[test]
    fn first_output_line_reports_a_silent_process_when_the_wait_ends() {
        let started = std::time::Instant::now();
        let result = first_output_line(
            python(),
            &["-c", "import time; time.sleep(30)"],
            std::time::Duration::from_millis(500),
        );
        assert_eq!(result, Err(NoOutput::TimedOut));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "a silent process must not be waited out: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn first_output_line_reports_an_early_exit_with_its_status_and_stderr() {
        let result = first_output_line(
            python(),
            &[
                "-c",
                "import sys; print('boom', file=sys.stderr, flush=True); sys.exit(3)",
            ],
            std::time::Duration::from_secs(20),
        );
        match result {
            Err(NoOutput::Exited { code, stderr }) => {
                assert_eq!(code, Some(3));
                assert!(stderr.contains("boom"), "stderr was {:?}", stderr);
            }
            other => panic!("expected an early exit, got {:?}", other),
        }
    }

    #[test]
    fn first_output_line_reports_a_process_that_cannot_start() {
        let result = first_output_line(
            "par-term-no-such-interpreter",
            &["-c", "print('x')"],
            std::time::Duration::from_secs(1),
        );
        assert!(
            matches!(result, Err(NoOutput::Spawn(_))),
            "got {:?}",
            result
        );
    }

    #[test]
    fn warm_until_output_tries_again_after_a_silent_attempt() {
        let path = marker("retry");
        let _ = std::fs::remove_file(&path);
        let started = std::time::Instant::now();
        // The first start must reach its marker write before the wait ends,
        // and a Windows CI runner needs about a second to start Python.
        let wait = std::time::Duration::from_secs(3);
        let result = warm_until_output(
            python(),
            &["-c", ANSWER_ON_SECOND_RUN, path.to_str().unwrap()],
            wait,
            2,
        );
        let _ = std::fs::remove_file(&path);
        assert!(
            result.is_ok(),
            "the second attempt should have answered: {:?}",
            result
        );
        assert!(
            started.elapsed() >= wait,
            "the silent first attempt must use its whole wait"
        );
    }

    #[test]
    fn warm_until_output_gives_up_after_the_last_attempt() {
        let path = marker("give-up");
        let _ = std::fs::remove_file(&path);
        let result = warm_until_output(
            python(),
            &["-c", ANSWER_ON_SECOND_RUN, path.to_str().unwrap()],
            std::time::Duration::from_millis(300),
            1,
        );
        let _ = std::fs::remove_file(&path);
        match result {
            Err(message) => assert!(
                message.contains("1 attempt") && message.contains(python()),
                "message was {:?}",
                message
            ),
            Ok(()) => panic!("one silent attempt must not pass"),
        }
    }
}
