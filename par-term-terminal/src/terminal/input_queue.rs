//! The local keyboard and gateway share one FIFO writer per terminal.

use super::TerminalManager;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::time::Duration;

const CAPACITY: usize = 64;
const MAX_FRAME_BYTES: usize = 1024 * 1024;

enum Input {
    Bytes(Vec<u8>),
    Paste(String, u64),
    TransferAbort(std::sync::Weak<()>),
}

impl Input {
    fn len(&self) -> usize {
        match self {
            Self::Bytes(bytes) => bytes.len(),
            Self::Paste(text, _) => text.len(),
            Self::TransferAbort(_) => b"abort\n".len(),
        }
    }
}

#[derive(Default)]
pub(super) struct InputQueue {
    sender: parking_lot::Mutex<Option<SyncSender<(u64, Input)>>>,
    generation: Arc<AtomicU64>,
}

impl InputQueue {
    pub(super) fn invalidate(&self) {
        self.generation.fetch_add(1, Ordering::Release);
    }
}

fn try_enqueue<T>(sender: &SyncSender<T>, input: T) -> io::Result<()> {
    sender.try_send(input).map_err(|err| match err {
        TrySendError::Full(_) => {
            io::Error::new(io::ErrorKind::WouldBlock, "PTY input queue is full")
        }
        TrySendError::Disconnected(_) => {
            io::Error::new(io::ErrorKind::BrokenPipe, "PTY input worker disconnected")
        }
    })
}

impl TerminalManager {
    /// Enqueue a complete input frame without waiting on a PTY write.
    ///
    /// # Errors
    /// Returns an error when the queue is full, the frame is too large, or the worker cannot start.
    /// Write failures after acceptance are reported to the application log.
    pub fn enqueue_input(&self, bytes: Vec<u8>) -> io::Result<()> {
        self.enqueue(Input::Bytes(bytes))
    }

    /// Enqueue a paste in the same FIFO as keyboard input.
    ///
    /// # Errors
    /// Returns the same enqueue errors as [`Self::enqueue_input`].
    pub fn enqueue_paste(&self, text: String, delay_ms: u64) -> io::Result<()> {
        self.enqueue(Input::Paste(text, delay_ms))
    }

    /// Identity of the PTY incarnation, independent of screen updates.
    pub fn pty_incarnation(&self) -> u64 {
        self.input_queue.generation.load(Ordering::Acquire)
    }

    /// Queue an abort bound to a PTY incarnation and logical tab lifetime.
    ///
    /// # Errors
    /// Returns an error when the origin changed or the input queue refuses the frame.
    pub fn enqueue_transfer_abort(
        &self,
        incarnation: u64,
        lifetime: std::sync::Weak<()>,
    ) -> io::Result<()> {
        self.enqueue_for_incarnation(Input::TransferAbort(lifetime), incarnation)
    }

    fn enqueue(&self, input: Input) -> io::Result<()> {
        self.enqueue_for_incarnation(input, self.pty_incarnation())
    }

    fn enqueue_for_incarnation(&self, input: Input, incarnation: u64) -> io::Result<()> {
        if input.len() > MAX_FRAME_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "PTY input exceeds 1 MiB",
            ));
        }
        if input.len() == 0 {
            return Ok(());
        }
        let mut slot = self.input_queue.sender.lock();
        if let Input::TransferAbort(lifetime) = &input
            && (lifetime.strong_count() == 0 || self.pty_incarnation() != incarnation)
        {
            return Err(io::Error::other("Requesting terminal changed"));
        }
        let generation = &self.input_queue.generation;
        if slot.is_none() {
            let pty = Arc::downgrade(&self.pty_session);
            let epoch = Arc::clone(generation);
            let (tx, rx) = sync_channel(CAPACITY);
            std::thread::Builder::new()
                .name("pty-input".into())
                .spawn(move || drain(rx, &pty, &epoch))?;
            *slot = Some(tx);
        }
        try_enqueue(
            slot.as_ref().expect("input sender initialized"),
            (incarnation, input),
        )?;
        self.pty_write_calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }
}

fn drain(
    rx: std::sync::mpsc::Receiver<(u64, Input)>,
    pty: &std::sync::Weak<parking_lot::Mutex<par_term_emu_core_rust::pty_session::PtySession>>,
    epoch: &AtomicU64,
) {
    use par_term_emu_core_rust::pty_error::PtyError;
    for (frame_epoch, input) in rx {
        let Some(pty) = pty.upgrade() else {
            break;
        };
        let mut session = pty.lock();
        if epoch.load(Ordering::Acquire) != frame_epoch {
            log::warn!("PTY input not sent: terminal changed before delivery");
            continue;
        }
        if let Input::TransferAbort(lifetime) = input {
            if lifetime.strong_count() != 0
                && let Err(e) = session.write(b"abort\n")
            {
                log::warn!("PTY transfer abort failed: {e}");
            }
            continue;
        }
        let term = session.terminal();
        #[cfg(feature = "mux")]
        let writer = session.input_handle();
        #[cfg(not(feature = "mux"))]
        let pty_for_write = std::sync::Arc::clone(&pty);
        drop(session);
        drop(pty);
        let live = || {
            if epoch.load(Ordering::Acquire) == frame_epoch {
                Ok(())
            } else {
                Err(PtyError::NotStartedError)
            }
        };
        let write = |bytes: &[u8]| {
            live()?;
            #[cfg(feature = "mux")]
            {
                writer
                    .as_ref()
                    .ok_or(PtyError::NotStartedError)?
                    .write(bytes)
            }
            #[cfg(not(feature = "mux"))]
            {
                // Route through PtySession::write so a paste serializes FIFO with
                // queued keyboard bytes (0.91.0's InputWriterQueue); recording
                // runs in the core's enqueue path.
                par_term_emu_core_rust::debug::log_pty_write(bytes);
                let mut session = pty_for_write.lock();
                live()?;
                session.write(bytes)
            }
        };
        let result = match input {
            Input::Bytes(bytes) => write(&bytes),
            Input::TransferAbort(_) => unreachable!("handled under the session lock"),
            Input::Paste(text, delay_ms) => {
                let (start, end) = {
                    let term = term.read();
                    (
                        term.bracketed_paste_start().to_vec(),
                        term.bracketed_paste_end().to_vec(),
                    )
                };
                write_paste(&text, delay_ms, &start, &end, write, live)
            }
        };
        if let Err(e) = result {
            log::warn!("PTY input write failed: {e}");
        }
    }
}

fn write_paste<E>(
    text: &str,
    delay_ms: u64,
    start: &[u8],
    end: &[u8],
    mut write: impl FnMut(&[u8]) -> Result<(), E>,
    live: impl Fn() -> Result<(), E>,
) -> Result<(), E> {
    if !start.is_empty() {
        write(start)?;
    }
    if delay_ms == 0 || !text.contains('\n') {
        write(text.replace('\n', "\r").as_bytes())?;
    } else {
        let mut lines = text.split('\n').peekable();
        while let Some(line) = lines.next() {
            if lines.peek().is_some() {
                let mut bytes = line.as_bytes().to_vec();
                bytes.push(b'\r');
                write(&bytes)?;
                let started = std::time::Instant::now();
                let delay = Duration::from_millis(delay_ms);
                while let Some(left) = delay
                    .checked_sub(started.elapsed())
                    .filter(|left| !left.is_zero())
                {
                    live()?;
                    std::thread::sleep(left.min(Duration::from_millis(50)));
                }
            } else {
                write(line.as_bytes())?;
            }
        }
    }
    if !end.is_empty() {
        write(end)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_queue_reports_backpressure_and_preserves_accepted_fifo() {
        let (tx, rx) = sync_channel(2);
        try_enqueue(&tx, Input::Bytes(b"a".to_vec())).unwrap();
        try_enqueue(&tx, Input::Paste("b".to_owned(), 0)).unwrap();
        assert_eq!(
            try_enqueue(&tx, Input::Bytes(b"c".to_vec()))
                .unwrap_err()
                .kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(matches!(rx.recv().unwrap(), Input::Bytes(bytes) if bytes == b"a"));
        assert!(matches!(rx.recv().unwrap(), Input::Paste(text, 0) if text == "b"));
        drop(rx);
        assert_eq!(
            try_enqueue(&tx, Input::Bytes(b"d".to_vec()))
                .unwrap_err()
                .kind(),
            io::ErrorKind::BrokenPipe
        );
    }

    #[test]
    fn paste_preserves_wrapping_and_newline_translation() {
        let mut bytes = Vec::new();
        write_paste(
            "one\ntwo",
            0,
            b"[",
            b"]",
            |part| {
                bytes.extend_from_slice(part);
                Ok::<(), io::Error>(())
            },
            || Ok(()),
        )
        .unwrap();
        assert_eq!(bytes, b"[one\rtwo]");
    }
}
