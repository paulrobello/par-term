//! Single script subprocess management.
//!
//! [`ScriptProcess`] manages the lifecycle of a single script subprocess, providing
//! piped stdin/stdout/stderr communication. Stdout lines are parsed as JSON
//! [`ScriptCommand`] objects, and stderr lines are collected for error reporting.
//!
//! ## Bounded channels (SEC-007)
//!
//! Event delivery never touches the caller's thread: [`ScriptProcess::send_event`]
//! queues the serialized event into a bounded channel that a dedicated writer
//! thread drains into the child's stdin. A child that stops reading therefore
//! backpressures only the writer thread — the queue fills, further events are
//! dropped with a rate-limited warning, and the terminal UI keeps running. The
//! child's stdout and stderr are read with length caps, and the command and
//! error buffers enforce count and byte caps with a drop-newest policy, so a
//! chatty or malicious child cannot grow memory or the log without limit.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use super::error::ScriptError;
use super::protocol::{ScriptCommand, ScriptEvent};

/// Liveness of a script process, polled each frame.
///
/// `Exited` is sticky: once the OS reports an exit, the outcome is remembered so
/// the supervisor observes exactly one running→exited transition rather than a
/// stream of identical exits every frame. [`ScriptProcess::poll_status`] reaps
/// the child on the first `Exited` and records the outcome here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptStatus {
    /// Still alive.
    Running,
    /// Exited. `success` mirrors [`std::process::ExitStatus::success`].
    Exited { success: bool },
}

/// Maximum bytes of a single stdout line the reader will accept. A longer line
/// is consumed and discarded whole (the stream stays line-aligned); nothing of
/// it is parsed or buffered.
const MAX_STDOUT_LINE_BYTES: usize = 1024 * 1024;

/// Maximum bytes of a single stderr line the reader will accept.
const MAX_STDERR_LINE_BYTES: usize = 4 * 1024;

/// Maximum number of parsed commands held between UI drains.
const MAX_QUEUED_COMMANDS: usize = 256;

/// Maximum total bytes of parsed commands held between UI drains.
const MAX_QUEUED_COMMAND_BYTES: usize = 4 * 1024 * 1024;

/// Maximum number of stderr lines held between UI drains.
const MAX_QUEUED_ERROR_LINES: usize = 256;

/// Maximum commands or error lines returned by one drain call, bounding the
/// work the UI performs per tick. Leftovers stay queued for the next tick.
const MAX_DRAIN_PER_CALL: usize = 128;

/// Maximum events queued for the stdin writer thread. When full, new events
/// are dropped (SEC-007 drop policy) rather than blocking the caller.
const EVENT_QUEUE_CAP: usize = 64;

/// Chunk size used to drain (and discard) the tail of an oversized line, so
/// the discard loop itself allocates a bounded buffer.
const OVERSIZE_DRAIN_CHUNK: usize = 64 * 1024;

/// Outcome of one capped line read from a child pipe.
enum LineRead {
    /// A complete line within the cap, EOL stripped.
    Line(Vec<u8>),
    /// A line over the cap: fully consumed from the stream and discarded,
    /// so the reader stays aligned to line boundaries.
    Skipped(u64),
    /// End of stream.
    Eof,
}

/// Parsed commands plus the byte accounting the enqueue caps need.
#[derive(Debug, Default)]
struct CommandQueue {
    entries: Vec<(usize, ScriptCommand)>,
    total_bytes: usize,
    /// Commands refused at the caps, for the rate-limited warn.
    dropped: u64,
}

/// stderr lines plus the drop counter the cap policy logs from.
#[derive(Debug, Default)]
struct ErrorBuffer {
    lines: Vec<String>,
    dropped: u64,
}

/// Log the first drop and then each power-of-two occurrence, so a flooded
/// child cannot flood the log while the running total stays visible.
fn should_log_drop(count: u64) -> bool {
    count == 1 || count.is_power_of_two()
}

/// Read one `\n`-terminated line from `reader`, capped at `max` bytes.
///
/// A line longer than `max` is consumed to its newline in bounded chunks and
/// reported as [`LineRead::Skipped`]. A stream that ends without a newline
/// while holding fewer than `max` bytes is reported as a [`LineRead::Line`]
/// (EOF-terminated), matching the behaviour of [`std::io::BufRead::lines`].
fn read_capped_line(reader: &mut impl BufRead, max: usize) -> std::io::Result<LineRead> {
    let mut buf = Vec::with_capacity(128);
    let n = reader
        .by_ref()
        .take(max as u64)
        .read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(LineRead::Eof);
    }
    if buf.last() == Some(&b'\n') {
        strip_eol(&mut buf);
        return Ok(LineRead::Line(buf));
    }
    if buf.len() < max {
        // EOF terminated a short line; process it like `lines()` would.
        strip_eol(&mut buf);
        return Ok(LineRead::Line(buf));
    }
    // `buf` holds exactly `max` bytes with no newline: the line continues.
    // Drain the remainder in bounded chunks; the sink never exceeds one chunk.
    let mut discarded = buf.len() as u64;
    loop {
        let mut sink = Vec::new();
        let mut chunk = reader.by_ref().take(OVERSIZE_DRAIN_CHUNK as u64);
        let m = chunk.read_until(b'\n', &mut sink)?;
        discarded += m as u64;
        if m == 0 || sink.last() == Some(&b'\n') {
            break;
        }
    }
    Ok(LineRead::Skipped(discarded))
}

/// Strip a trailing `\n` and any `\r` before it, as `BufRead::lines` does.
fn strip_eol(buf: &mut Vec<u8>) {
    if buf.last() == Some(&b'\n') {
        buf.pop();
    }
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
}

/// Manages a single script subprocess with JSON-line communication.
///
/// The subprocess receives [`ScriptEvent`] objects serialized as JSON lines on stdin,
/// and emits [`ScriptCommand`] objects as JSON lines on stdout. Stderr is captured
/// separately for error reporting.
pub struct ScriptProcess {
    /// The child process handle, if still alive.
    child: Option<Child>,
    /// Serialized events queued for the writer thread, bounded at
    /// [`EVENT_QUEUE_CAP`]. Dropping the last sender tells the writer thread
    /// to deliver what it holds and then close stdin (EOF).
    event_tx: Option<std::sync::mpsc::SyncSender<String>>,
    /// Buffer of parsed commands read from the child's stdout, capped.
    command_buffer: Arc<Mutex<CommandQueue>>,
    /// Buffer of error lines read from the child's stderr, capped.
    error_buffer: Arc<Mutex<ErrorBuffer>>,
    /// Events dropped because the stdin queue was full, for rate-limited warns.
    dropped_events: u64,
    /// Handle to the background thread reading stdout.
    _stdout_thread: Option<JoinHandle<()>>,
    /// Handle to the background thread reading stderr.
    _stderr_thread: Option<JoinHandle<()>>,
    /// Handle to the dedicated stdin writer thread.
    _writer_thread: Option<JoinHandle<()>>,
    /// Sticky exit outcome. `None` while running or before the first poll.
    exit: Option<ScriptStatus>,
}

impl ScriptProcess {
    /// Spawn a script subprocess with piped stdin/stdout/stderr.
    ///
    /// Starts background threads to read stdout (parsing JSON into [`ScriptCommand`])
    /// and stderr (collecting error lines), and a dedicated writer thread that
    /// drains the bounded event queue into the child's stdin, so a child that
    /// stops reading never blocks the caller.
    ///
    /// # Arguments
    /// * `command` - The command to execute (e.g., "python3").
    /// * `args` - Arguments to pass to the command.
    /// * `env_vars` - Additional environment variables to set for the subprocess.
    ///
    /// # Errors
    /// Returns an error if the subprocess cannot be spawned.
    pub fn spawn(
        command: &str,
        args: &[&str],
        env_vars: &HashMap<String, String>,
    ) -> Result<Self, ScriptError> {
        let mut cmd = Command::new(command);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .envs(env_vars);

        let mut child = cmd
            .spawn()
            .map_err(|e| ScriptError::Process(format!("Failed to spawn '{}': {}", command, e)))?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| ScriptError::Process("Failed to capture stdout".to_string()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| ScriptError::Process("Failed to capture stderr".to_string()))?;

        let command_buffer: Arc<Mutex<CommandQueue>> =
            Arc::new(Mutex::new(CommandQueue::default()));
        let error_buffer: Arc<Mutex<ErrorBuffer>> = Arc::new(Mutex::new(ErrorBuffer::default()));

        // Stdout reader thread: parse JSON lines into ScriptCommand.
        let cmd_buf = Arc::clone(&command_buffer);
        let stdout_thread = std::thread::Builder::new()
            .name("script-stdout-reader".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut oversized: u64 = 0;
                loop {
                    let outcome = match read_capped_line(&mut reader, MAX_STDOUT_LINE_BYTES) {
                        Ok(outcome) => outcome,
                        Err(e) => {
                            log::warn!("ScriptProcess: error reading stdout: {}", e);
                            break;
                        }
                    };
                    match outcome {
                        LineRead::Line(bytes) => {
                            let text = match String::from_utf8(bytes) {
                                Ok(text) => text,
                                Err(_) => continue,
                            };
                            if text.is_empty() {
                                continue;
                            }
                            let line_len = text.len();
                            match serde_json::from_str::<ScriptCommand>(&text) {
                                Ok(cmd) => {
                                    let mut buf = cmd_buf.lock().unwrap_or_else(|e| {
                                        log::warn!("command_buffer mutex poisoned, recovering");
                                        e.into_inner()
                                    });
                                    if buf.entries.len() >= MAX_QUEUED_COMMANDS
                                        || buf.total_bytes + line_len > MAX_QUEUED_COMMAND_BYTES
                                    {
                                        buf.dropped += 1;
                                        if should_log_drop(buf.dropped) {
                                            log::warn!(
                                                "ScriptProcess: command buffer full \
                                                 ({} commands, {} bytes cap); {} dropped total",
                                                MAX_QUEUED_COMMANDS,
                                                MAX_QUEUED_COMMAND_BYTES,
                                                buf.dropped
                                            );
                                        }
                                    } else {
                                        buf.entries.push((line_len, cmd));
                                        buf.total_bytes += line_len;
                                    }
                                }
                                Err(e) => {
                                    // The raw line is untrusted child output; name its
                                    // length and log a short prefix, never the whole line.
                                    let prefix: String = text.chars().take(200).collect();
                                    log::warn!(
                                        "ScriptProcess: failed to parse stdout line as \
                                         ScriptCommand ({} bytes, prefix {:?}): {}",
                                        line_len,
                                        prefix,
                                        e
                                    );
                                }
                            }
                        }
                        LineRead::Skipped(bytes) => {
                            oversized += 1;
                            if should_log_drop(oversized) {
                                log::warn!(
                                    "ScriptProcess: stdout line over {}-byte cap discarded \
                                     ({} bytes this line, {} lines discarded total)",
                                    MAX_STDOUT_LINE_BYTES,
                                    bytes,
                                    oversized
                                );
                            }
                        }
                        LineRead::Eof => break,
                    }
                }
            })
            .map_err(|e| {
                ScriptError::Process(format!("Failed to spawn stdout reader thread: {}", e))
            })?;

        // Stderr reader thread: collect error lines, capped.
        let err_buf = Arc::clone(&error_buffer);
        let stderr_thread = std::thread::Builder::new()
            .name("script-stderr-reader".into())
            .spawn(move || {
                let mut reader = BufReader::new(stderr);
                let mut oversized: u64 = 0;
                loop {
                    let outcome = match read_capped_line(&mut reader, MAX_STDERR_LINE_BYTES) {
                        Ok(outcome) => outcome,
                        Err(e) => {
                            log::warn!("ScriptProcess: error reading stderr: {}", e);
                            break;
                        }
                    };
                    match outcome {
                        LineRead::Line(bytes) => {
                            let text = match String::from_utf8(bytes) {
                                Ok(text) => text,
                                Err(_) => continue,
                            };
                            if text.is_empty() {
                                continue;
                            }
                            let mut buf = err_buf.lock().unwrap_or_else(|e| {
                                log::warn!("error_buffer mutex poisoned, recovering");
                                e.into_inner()
                            });
                            if buf.lines.len() >= MAX_QUEUED_ERROR_LINES {
                                buf.dropped += 1;
                                if should_log_drop(buf.dropped) {
                                    log::warn!(
                                        "ScriptProcess: error buffer full ({} line cap); \
                                         {} lines dropped total",
                                        MAX_QUEUED_ERROR_LINES,
                                        buf.dropped
                                    );
                                }
                            } else {
                                buf.lines.push(text);
                            }
                        }
                        LineRead::Skipped(bytes) => {
                            oversized += 1;
                            if should_log_drop(oversized) {
                                log::warn!(
                                    "ScriptProcess: stderr line over {}-byte cap discarded \
                                     ({} bytes this line, {} lines discarded total)",
                                    MAX_STDERR_LINE_BYTES,
                                    bytes,
                                    oversized
                                );
                            }
                        }
                        LineRead::Eof => break,
                    }
                }
            })
            .map_err(|e| {
                ScriptError::Process(format!("Failed to spawn stderr reader thread: {}", e))
            })?;

        // Dedicated stdin writer thread: the only place that writes to the
        // child's pipe. A child that stops reading blocks this thread, not
        // the caller; the bounded queue turns that backpressure into drops.
        let (event_tx, event_rx) = sync_channel::<String>(EVENT_QUEUE_CAP);
        let stdin = child.stdin.take();
        let writer_thread = std::thread::Builder::new()
            .name("script-stdin-writer".into())
            .spawn(move || {
                let Some(mut stdin) = stdin else {
                    return;
                };
                while let Ok(json) = event_rx.recv() {
                    let result = stdin
                        .write_all(json.as_bytes())
                        .and_then(|_| stdin.write_all(b"\n"))
                        .and_then(|_| stdin.flush());
                    if let Err(e) = result {
                        // Child gone (EPIPE) or its stdin closed. Stop delivery;
                        // later sends observe the disconnect via a dropped channel.
                        log::warn!("ScriptProcess: stdin writer stopped: {}", e);
                        break;
                    }
                }
            })
            .map_err(|e| {
                ScriptError::Process(format!("Failed to spawn stdin writer thread: {}", e))
            })?;

        Ok(Self {
            child: Some(child),
            event_tx: Some(event_tx),
            command_buffer,
            error_buffer,
            dropped_events: 0,
            _stdout_thread: Some(stdout_thread),
            _stderr_thread: Some(stderr_thread),
            _writer_thread: Some(writer_thread),
            exit: None,
        })
    }

    /// Poll the process liveness, classifying an exit as clean or failed.
    ///
    /// The first observed exit is sticky: [`ScriptStatus::Exited`] is recorded
    /// and the child handle is dropped, so later calls are cheap and the
    /// supervisor sees the transition exactly once. [`Self::is_running`] is
    /// defined in terms of this.
    pub fn poll_status(&mut self) -> ScriptStatus {
        if let Some(status) = self.exit {
            return status;
        }
        // Compute the outcome in a scope where `self.child` is borrowed, then
        // release that borrow before mutating `self` below.
        let polled = match self.child.as_mut() {
            Some(child) => match child.try_wait() {
                Ok(Some(s)) => Some(ScriptStatus::Exited {
                    success: s.success(),
                }),
                Ok(None) => None,
                Err(_) => Some(ScriptStatus::Exited { success: false }),
            },
            // No handle and no recorded exit: treat as a clean exit so a stray
            // poll on an already-cleared slot does not loop.
            None => Some(ScriptStatus::Exited { success: true }),
        };
        match polled {
            Some(status) => {
                // Release the reaped child handle. The exit is now sticky in
                // `self.exit`; the writer thread observes the death on its next
                // write (EPIPE) or when the channel disconnects.
                self.child.take();
                self.exit = Some(status);
                status
            }
            None => ScriptStatus::Running,
        }
    }

    /// Check if the child process is still alive.
    ///
    /// Returns `false` once the process has exited (cleanly or otherwise).
    pub fn is_running(&mut self) -> bool {
        matches!(self.poll_status(), ScriptStatus::Running)
    }

    /// Queue a [`ScriptEvent`] for delivery to the child's stdin.
    ///
    /// The event is serialized here and handed to the dedicated writer thread
    /// through a bounded queue, so this call never blocks on the child. When
    /// the queue is full (a child that stopped reading stdin) the event is
    /// dropped with a rate-limited warning and an error is returned; when the
    /// writer thread has stopped (child stdin closed or failed write) the
    /// channel is torn down and the error is reported to every later send.
    ///
    /// # Errors
    /// Returns an error if the writer is gone, the queue is full and the event
    /// was dropped, or serialization fails.
    pub fn send_event(&mut self, event: &ScriptEvent) -> Result<(), ScriptError> {
        let json = serde_json::to_string(event)
            .map_err(|e| ScriptError::Process(format!("Failed to serialize event: {}", e)))?;

        let Some(tx) = self.event_tx.as_ref() else {
            return Err(ScriptError::Process(
                "stdin writer is not available".to_string(),
            ));
        };

        match tx.try_send(json) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => {
                self.dropped_events += 1;
                if should_log_drop(self.dropped_events) {
                    log::warn!(
                        "ScriptProcess: stdin event queue full ({} events cap); \
                         {} events dropped total",
                        EVENT_QUEUE_CAP,
                        self.dropped_events
                    );
                }
                Err(ScriptError::Process(format!(
                    "event queue full; event dropped ({} total)",
                    self.dropped_events
                )))
            }
            Err(TrySendError::Disconnected(_)) => {
                // The writer thread exited; drop the sender so the thread's
                // resources can be reclaimed and report the loss from now on.
                self.event_tx = None;
                Err(ScriptError::Process("script stdin closed".to_string()))
            }
        }
    }

    /// Drain pending commands from the command buffer.
    ///
    /// Returns at most [`MAX_DRAIN_PER_CALL`] commands parsed from the child's
    /// stdout since the last call, bounding the work one UI tick performs;
    /// anything beyond that stays queued for the next tick.
    pub fn read_commands(&self) -> Vec<ScriptCommand> {
        let mut buf = self.command_buffer.lock().unwrap_or_else(|e| {
            log::warn!("command_buffer mutex poisoned, recovering");
            e.into_inner()
        });
        let n = buf.entries.len().min(MAX_DRAIN_PER_CALL);
        let drained_bytes: usize = buf.entries[..n].iter().map(|(len, _)| *len).sum();
        buf.total_bytes = buf.total_bytes.saturating_sub(drained_bytes);
        buf.entries.drain(..n).map(|(_, cmd)| cmd).collect()
    }

    /// Drain pending error lines from the error buffer.
    ///
    /// Returns at most [`MAX_DRAIN_PER_CALL`] lines read from the child's
    /// stderr since the last call, bounding the work one UI tick performs.
    pub fn read_errors(&self) -> Vec<String> {
        let mut buf = self.error_buffer.lock().unwrap_or_else(|e| {
            log::warn!("error_buffer mutex poisoned, recovering");
            e.into_inner()
        });
        let n = buf.lines.len().min(MAX_DRAIN_PER_CALL);
        buf.lines.drain(..n).collect()
    }

    /// Stop the subprocess.
    ///
    /// Drops the event sender (the writer thread delivers what it holds and
    /// then closes stdin, sending EOF), kills the child process if it's still
    /// running, and waits for it to exit.
    pub fn stop(&mut self) {
        // Disconnect the writer thread; it flushes queued events and EOFs stdin.
        self.event_tx.take();

        if let Some(ref mut child) = self.child {
            // Try to kill the child process
            let _ = child.kill();
            // Wait for the child to exit
            let _ = child.wait();
        }
        self.child.take();
    }
}

impl Drop for ScriptProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::Cursor;
    use std::time::{Duration, Instant};

    fn no_env() -> HashMap<String, String> {
        HashMap::new()
    }

    fn simple_event() -> ScriptEvent {
        ScriptEvent {
            kind: "bell_rang".to_string(),
            data: super::super::protocol::ScriptEventData::Empty {},
        }
    }

    #[test]
    fn poll_status_running_for_live_process() {
        let mut p = ScriptProcess::spawn("sleep", &["2"], &no_env()).expect("spawn sleep");
        assert_eq!(p.poll_status(), ScriptStatus::Running);
        p.stop();
    }

    /// Generous ceiling for subprocess-exit waits: CI machines can be slow,
    /// while a genuinely stuck child fails assertions on the returned status
    /// instead of hanging.
    const EXIT_POLL_DEADLINE: Duration = Duration::from_secs(5);

    /// Poll until the child exits or the deadline passes, returning the last
    /// observed status. A child that has not exited by then reads as Running,
    /// so assertions on Exited fail cleanly rather than a fixed sleep
    /// deciding whether the child "has" exited.
    fn poll_until_exited(p: &mut ScriptProcess, deadline: Duration) -> ScriptStatus {
        let start = Instant::now();
        loop {
            match p.poll_status() {
                ScriptStatus::Running if start.elapsed() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                final_status => return final_status,
            }
        }
    }

    #[test]
    fn poll_status_exited_clean_for_exit_zero() {
        let mut p = ScriptProcess::spawn("true", &[], &no_env()).expect("spawn true");
        assert_eq!(
            poll_until_exited(&mut p, EXIT_POLL_DEADLINE),
            ScriptStatus::Exited { success: true }
        );
        // sticky: a second poll reports the same outcome without re-querying the OS
        assert_eq!(p.poll_status(), ScriptStatus::Exited { success: true });
    }

    #[test]
    fn poll_status_exited_failure_for_nonzero_exit() {
        let mut p = ScriptProcess::spawn("false", &[], &no_env()).expect("spawn false");
        assert_eq!(
            poll_until_exited(&mut p, EXIT_POLL_DEADLINE),
            ScriptStatus::Exited { success: false }
        );
    }

    #[test]
    fn is_running_false_after_exit() {
        let mut p = ScriptProcess::spawn("true", &[], &no_env()).expect("spawn true");
        poll_until_exited(&mut p, EXIT_POLL_DEADLINE);
        assert!(!p.is_running());
    }

    /// Regression guard for the nightly flake: a child that exits after more
    /// than the old fixed 50 ms sleep is still detected, with the correct
    /// success flag.
    #[test]
    fn poll_status_detects_exit_after_more_than_50ms() {
        let mut p = ScriptProcess::spawn("sh", &["-c", "sleep 0.2; exit 3"], &no_env())
            .expect("spawn sh -c 'sleep 0.2; exit 3'");
        assert_eq!(
            poll_until_exited(&mut p, EXIT_POLL_DEADLINE),
            ScriptStatus::Exited { success: false }
        );
    }

    /// A child that never exits stays bounded: the helper reports Running at
    /// the deadline instead of hanging, so an Exited assertion fails cleanly.
    #[test]
    fn poll_until_exited_returns_running_at_deadline_for_live_child() {
        let mut p = ScriptProcess::spawn("sleep", &["30"], &no_env()).expect("spawn sleep");
        assert_eq!(
            poll_until_exited(&mut p, Duration::from_millis(300)),
            ScriptStatus::Running
        );
        p.stop();
    }

    /// A child that never reads stdin cannot make send_event block: once the
    /// OS pipe buffer and the bounded queue are both full, further sends fail
    /// fast with a drop error instead of blocking the caller.
    #[test]
    fn send_event_never_blocks_on_a_child_that_never_reads() {
        let mut p = ScriptProcess::spawn("sleep", &["30"], &no_env()).expect("spawn sleep");
        let event = simple_event();
        let mut full_errors = 0;
        // Enough events to fill any OS pipe buffer plus the bounded queue
        // (the pipe alone holds hundreds of these small events).
        for _ in 0..(EVENT_QUEUE_CAP + 2000) {
            match p.send_event(&event) {
                Ok(()) => {}
                Err(msg) => {
                    assert!(
                        msg.to_string().contains("queue full"),
                        "unexpected error: {msg}"
                    );
                    full_errors += 1;
                }
            }
        }
        assert!(
            full_errors >= 1,
            "overflow past pipe+queue must drop, not block"
        );
        p.stop();
    }

    /// An event actually reaches the child's stdin through the writer thread.
    #[test]
    fn send_event_delivers_to_child_stdin() {
        let path = std::env::temp_dir().join(format!(
            "par-term-scripting-test-{}-{}",
            std::process::id(),
            line!()
        ));
        let script = format!("read line; printf '%s' \"$line\" > '{}'", path.display());
        let mut p = ScriptProcess::spawn("sh", &["-c", &script], &no_env()).expect("spawn sh");
        let event = simple_event();
        p.send_event(&event).expect("send queued");

        let expected = serde_json::to_string(&event).expect("serialize");
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut contents = String::new();
        while Instant::now() < deadline {
            if let Ok(text) = std::fs::read_to_string(&path) {
                contents = text;
                if contents == expected {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            contents, expected,
            "child should receive the event verbatim"
        );
        let _ = std::fs::remove_file(&path);
        p.stop();
    }

    /// A stdout line over the cap is discarded whole, and parsing resumes with
    /// the next line.
    #[test]
    fn oversized_stdout_line_is_discarded_without_poisoning_the_stream() {
        // 2 MiB of 'a' (no newline), then a newline, then a valid command.
        let script = concat!(
            "head -c 2097152 </dev/zero | tr '\\0' 'a'; echo; ",
            "echo '{\"type\":\"Log\",\"level\":\"warn\",\"message\":\"after-big-line\"}'"
        );
        let mut p = ScriptProcess::spawn("sh", &["-c", script], &no_env()).expect("spawn sh");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut cmds = Vec::new();
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
            cmds = p.read_commands();
            if !cmds.is_empty() {
                break;
            }
            if !p.is_running() {
                // Give the reader thread a moment to see EOF, then re-check.
                std::thread::sleep(Duration::from_millis(100));
                cmds = p.read_commands();
                if !cmds.is_empty() {
                    break;
                }
                break;
            }
        }
        assert_eq!(
            cmds.len(),
            1,
            "only the post-oversize command should survive"
        );
        p.stop();
    }

    /// The command buffer honors both caps: 300 emitted commands leave the
    /// first 256 queued (drop-newest), and each drain returns at most
    /// [`MAX_DRAIN_PER_CALL`].
    #[test]
    fn command_buffer_caps_count_and_drain_size() {
        let script = concat!(
            "i=0; while [ \"$i\" -lt 300 ]; do ",
            "echo '{\"type\":\"Log\",\"level\":\"warn\",\"message\":\"m\"}'; ",
            "i=$((i+1)); done"
        );
        let mut p = ScriptProcess::spawn("sh", &["-c", script], &no_env()).expect("spawn sh");
        // Deterministic: nothing is lost while waiting (the buffers are
        // drop-newest at their caps), so wait for the child to finish before
        // draining at all — draining mid-write would make the first drain a
        // partial count and the assertions timing-dependent.
        let deadline = Instant::now() + Duration::from_secs(10);
        while p.is_running() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        // Settle: give the reader thread time to reach EOF on the closed pipe.
        std::thread::sleep(Duration::from_millis(300));
        let first = p.read_commands();
        let second = p.read_commands();
        // 300 emitted, 44 dropped at the 256-entry cap: nothing left after the
        // two full drains.
        let rest = p.read_commands();
        assert_eq!(first.len(), MAX_DRAIN_PER_CALL);
        assert_eq!(second.len(), MAX_DRAIN_PER_CALL);
        assert!(rest.is_empty(), "buffer should be empty after full drains");
        p.stop();
    }

    /// The error buffer honors its line cap and the per-call drain cap.
    #[test]
    fn error_buffer_caps_lines_and_drain_size() {
        let script = "i=0; while [ \"$i\" -lt 400 ]; do echo \"err $i\" >&2; i=$((i+1)); done";
        let mut p = ScriptProcess::spawn("sh", &["-c", script], &no_env()).expect("spawn sh");
        // Same determinism rule as the command-buffer test: wait for exit,
        // settle for the reader thread's EOF, then drain.
        let deadline = Instant::now() + Duration::from_secs(10);
        while p.is_running() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(300));
        let first_call = p.read_errors();
        let mut total = first_call.len();
        loop {
            let drained = p.read_errors();
            total += drained.len();
            if drained.is_empty() {
                break;
            }
        }
        assert_eq!(first_call.len(), MAX_DRAIN_PER_CALL);
        assert_eq!(total, MAX_QUEUED_ERROR_LINES, "drop-newest at the cap");
        p.stop();
    }

    #[test]
    fn should_log_drop_first_and_powers_of_two() {
        assert!(should_log_drop(1));
        assert!(should_log_drop(2));
        assert!(!should_log_drop(3));
        assert!(should_log_drop(4));
        assert!(!should_log_drop(1000));
        assert!(should_log_drop(1024));
    }

    // ── read_capped_line ────────────────────────────────────────────────

    fn read_line_from(data: &[u8], max: usize) -> std::io::Result<LineRead> {
        let mut cursor = Cursor::new(data.to_vec());
        read_capped_line(&mut cursor, max)
    }

    #[test]
    fn capped_line_reads_a_normal_line() {
        let mut cursor = Cursor::new(b"hello\nworld\n".to_vec());
        match read_capped_line(&mut cursor, 1024).expect("read") {
            LineRead::Line(bytes) => assert_eq!(bytes, b"hello"),
            _ => panic!("expected a line"),
        }
    }

    #[test]
    fn capped_line_strips_crlf() {
        let mut cursor = Cursor::new(b"hello\r\n".to_vec());
        match read_capped_line(&mut cursor, 1024).expect("read") {
            LineRead::Line(bytes) => assert_eq!(bytes, b"hello"),
            _ => panic!("expected a line"),
        }
    }

    #[test]
    fn capped_line_accepts_eof_terminated_short_line() {
        match read_line_from(b"tail", 1024).expect("read") {
            LineRead::Line(bytes) => assert_eq!(bytes, b"tail"),
            _ => panic!("expected a line"),
        }
    }

    #[test]
    fn capped_line_reports_eof_on_empty_stream() {
        match read_line_from(b"", 1024).expect("read") {
            LineRead::Eof => {}
            _ => panic!("expected eof"),
        }
    }

    #[test]
    fn capped_line_skips_an_oversized_line_and_stays_aligned() {
        let long = vec![b'a'; 64];
        let mut data = long.clone();
        data.push(b'\n');
        data.extend_from_slice(b"next\n");
        let mut cursor = Cursor::new(data);
        match read_capped_line(&mut cursor, 16).expect("read") {
            LineRead::Skipped(discarded) => assert_eq!(discarded, 65),
            _ => panic!("expected a skipped oversized line"),
        }
        match read_capped_line(&mut cursor, 16).expect("read") {
            LineRead::Line(bytes) => assert_eq!(bytes, b"next"),
            _ => panic!("expected the next line"),
        }
    }

    #[test]
    fn capped_line_accepts_a_line_exactly_at_the_cap() {
        // 'a' * 15 + '\n' = 16 bytes, exactly `max` including the newline.
        let mut data = vec![b'a'; 15];
        data.push(b'\n');
        match read_line_from(&data, 16).expect("read") {
            LineRead::Line(bytes) => assert_eq!(bytes, vec![b'a'; 15]),
            _ => panic!("expected a line"),
        }
    }
}
