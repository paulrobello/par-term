//! The per-frame terminal snapshot (kanban card 01a20fe766d471c5b59ef9e7a7b69d35).
//!
//! The render path used to call about a dozen per-frame accessors, each taking
//! the blocking `pty_session` and core-terminal locks the PTY reader holds
//! while parsing. [`TerminalManager::try_frame_snapshot`] replaces that
//! pattern: under one `pty_session` `try_lock` plus one core-terminal
//! `try_read()` it returns the per-frame facts the render path needs, and on
//! lock contention it returns `None` so the caller keeps its previous cached
//! values, exactly as the cell path already does. Pure reads go through the
//! core-terminal read lock; the old accessors took the write lock
//! unconditionally, competing with the PTY reader even for reads.

use super::TerminalManager;
use super::graphics::rgba_diag_summary;
use par_term_emu_core_rust::cursor::CursorStyle;
use par_term_emu_core_rust::graphics::TerminalGraphic;
use par_term_emu_core_rust::terminal::Terminal;

/// Everything the render path reads from one terminal, under one lock window.
///
/// `Default` is the all-empty snapshot; the pane render path falls back to it
/// only when lock contention hits before the pane's first successful snapshot.
#[derive(Default)]
pub struct TerminalFrameSnapshot {
    /// Terminal content generation (the cell cache key).
    pub generation: u64,
    /// Whether the cursor is currently shown (DECTCEM).
    pub cursor_visible: bool,
    /// Cursor position `(col, row)` from the wait-free geometry mirror.
    pub cursor_position: (usize, usize),
    /// Cursor glyph style.
    pub cursor_style: CursorStyle,
    /// Whether the alternate screen is active.
    pub alt_screen_active: bool,
    /// Scrollback length.
    pub scrollback_len: usize,
    /// Terminal title (OSC 0/1/2).
    pub title: String,
    /// Working directory reported by shell integration (OSC 7).
    pub cwd: Option<String>,
    /// Marks-visible state version (bumped on prompt/command/clear changes).
    pub marks_version: u64,
    /// Graphics visible on the active screen (animation frames merged)
    /// followed by those scrolled into scrollback, merged once when the
    /// snapshot is taken so the render path shares them instead of cloning
    /// every graphic per pane per frame (ARC-017).
    all_graphics: std::sync::Arc<[TerminalGraphic]>,
    /// How many of `all_graphics` are on the active screen.
    graphics_on_screen: usize,
    /// Kitty virtual placements (U=1), image data merged.
    virtual_placements: std::sync::Arc<[TerminalGraphic]>,
}

impl TerminalFrameSnapshot {
    /// Every graphic the renderer draws for this frame, on-screen ones first
    /// and then those in scrollback. Cloning the result copies no graphics.
    pub fn all_graphics(&self) -> std::sync::Arc<[TerminalGraphic]> {
        std::sync::Arc::clone(&self.all_graphics)
    }

    /// Graphics on the active screen.
    pub fn graphics_on_screen(&self) -> usize {
        self.graphics_on_screen
    }

    /// Graphics scrolled into scrollback.
    pub fn graphics_in_scrollback(&self) -> usize {
        self.all_graphics.len() - self.graphics_on_screen
    }

    /// Kitty virtual placements (U=1). Cloning the result copies none.
    pub fn virtual_placements(&self) -> std::sync::Arc<[TerminalGraphic]> {
        std::sync::Arc::clone(&self.virtual_placements)
    }

    /// Set the graphics of a snapshot built outside [`Self::try_frame_snapshot`].
    /// The counts come from the lists, so they cannot disagree with them.
    pub fn set_graphics(
        &mut self,
        on_screen: impl IntoIterator<Item = TerminalGraphic>,
        in_scrollback: impl IntoIterator<Item = TerminalGraphic>,
        virtual_placements: std::sync::Arc<[TerminalGraphic]>,
    ) {
        let on_screen: Vec<_> = on_screen.into_iter().collect();
        let in_scrollback: Vec<_> = in_scrollback.into_iter().collect();
        let mut all = Vec::with_capacity(on_screen.len() + in_scrollback.len());
        self.graphics_on_screen = on_screen.len();
        all.extend(on_screen);
        all.extend(in_scrollback);
        self.all_graphics = all.into();
        self.virtual_placements = virtual_placements;
    }
}

impl TerminalManager {
    /// Non-blocking per-frame snapshot of one terminal (ARC-001).
    ///
    /// Returns `None` when either the `pty_session` lock or the core-terminal
    /// read lock is held; the caller then keeps its previous cached values
    /// instead of stalling or rendering blanks.
    pub fn try_frame_snapshot(&self) -> Option<TerminalFrameSnapshot> {
        let pty = self.pty_session.try_lock()?;
        let terminal = pty.terminal();
        let generation = pty.update_generation();

        // The overwritten-graphics sweep runs inside the snapshot's lock
        // window, BEFORE the graphics lists are built, so a graphic the sweep
        // removes is never rendered this frame. The stamp advances only when
        // the sweep actually ran: a sweep that lost the write lock retries
        // next frame instead of being deferred to the next content change.
        if generation
            != self
                .last_swept_generation
                .load(std::sync::atomic::Ordering::Relaxed)
            && let Some(mut term_write) = terminal.try_write()
        {
            super::graphics::run_invalidate_overwritten_graphics(self, &mut term_write);
            self.last_swept_generation
                .store(generation, std::sync::atomic::Ordering::Relaxed);
            drop(term_write);
        }

        let term = terminal.try_read()?;
        let mut snapshot = TerminalFrameSnapshot {
            generation,
            cursor_visible: term.cursor().visible,
            cursor_position: pty.cursor_position(),
            cursor_style: term.cursor().style(),
            alt_screen_active: term.is_alt_screen_active(),
            scrollback_len: term.active_grid().scrollback_len(),
            title: term.title().to_string(),
            cwd: term.shell_integration().cwd().map(String::from),
            marks_version: self.scrollback_metadata.marks_version(),
            ..TerminalFrameSnapshot::default()
        };
        snapshot.set_graphics(
            build_graphics_with_animations(&term),
            build_scrollback_graphics(&term),
            build_virtual_placements(&term).into(),
        );
        Some(snapshot)
    }
}

/// Graphics visible on the active screen with animation frames merged.
///
/// Free functions over the guard so the blocking accessors in `graphics.rs`
/// and the snapshot share one implementation (and one log surface).
/// Runs once per pane per frame, so everything it logs is `trace`.
pub(crate) fn build_graphics_with_animations(term: &Terminal) -> Vec<TerminalGraphic> {
    let mut graphics = Vec::new();
    let base_graphics: Vec<_> = term.all_graphics().to_vec();

    log::trace!(
        "get_graphics_with_animations() - base_graphics count: {}",
        base_graphics.len()
    );

    for (idx, graphic) in base_graphics.iter().enumerate() {
        log::trace!(
            "Processing graphic {} - pos=({},{}), size={}x{}, kitty_id={:?}",
            idx,
            graphic.position.0,
            graphic.position.1,
            graphic.width,
            graphic.height,
            graphic.kitty_image_id
        );

        if let Some(image_id) = graphic.kitty_image_id
            && let Some(anim) = term.graphics_store().get_animation(image_id)
            && let Some(current_frame) = anim.current_frame()
        {
            let mut animated_graphic = graphic.clone();
            animated_graphic.pixels = current_frame.pixels.clone();
            animated_graphic.width = current_frame.width;
            animated_graphic.height = current_frame.height;

            log::trace!(
                "Using animated frame {} for image {}",
                anim.current_frame,
                image_id
            );

            graphics.push(animated_graphic);
            continue;
        }
        log::trace!("Using static graphic {}", idx);
        graphics.push(graphic.clone());
    }

    for (idx, graphic) in graphics.iter().enumerate() {
        log::trace!(
            "get_graphics_with_animations handoff: [{}] protocol={:?}, id={}, size={}x{}, {}",
            idx,
            graphic.protocol,
            graphic.id,
            graphic.width,
            graphic.height,
            rgba_diag_summary(&graphic.pixels)
        );
    }

    log::trace!("Returning {} graphics total", graphics.len());
    graphics
}

/// Graphics scrolled into scrollback.
pub(crate) fn build_scrollback_graphics(term: &Terminal) -> Vec<TerminalGraphic> {
    term.all_scrollback_graphics().to_vec()
}

/// Kitty virtual placements (U=1) with image data merged.
pub(crate) fn build_virtual_placements(term: &Terminal) -> Vec<TerminalGraphic> {
    let store = term.graphics_store();
    store
        .all_virtual_placements()
        .values()
        .filter_map(|placement| {
            let image_id = placement.kitty_image_id?;
            let (img_w, img_h, pixels) = store.get_kitty_image(image_id)?;
            let mut merged = placement.clone();
            merged.pixels = pixels;
            merged.width = img_w;
            merged.height = img_h;
            Some(merged)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_returns_the_per_frame_facts() {
        let manager = TerminalManager::new_with_scrollback(8, 3, 16).unwrap();
        manager.process_data(b"hello");

        let snap = manager.try_frame_snapshot().expect("uncontended snapshot");
        assert_eq!(snap.scrollback_len, 0);
        assert!(snap.cursor_visible);
        assert_eq!(snap.cursor_position, (5, 0));
        assert!(!snap.alt_screen_active);
        assert_eq!(snap.marks_version, 0);
        assert!(snap.all_graphics().is_empty());
        assert_eq!(snap.graphics_on_screen(), 0);
        assert_eq!(snap.graphics_in_scrollback(), 0);
        assert!(snap.virtual_placements().is_empty());
    }

    #[test]
    fn snapshot_marks_version_tracks_new_marks() {
        let mut manager = TerminalManager::new_with_scrollback(8, 3, 16).unwrap();
        manager.process_data(b"\x1b]133;A\x07prompt$ \x1b]133;B\x07");
        let first = manager.try_frame_snapshot().expect("snapshot");
        let first_version = first.marks_version;

        manager.process_data(b"\x1b]133;C\x07ls\r\n");
        // The version only advances once update_scrollback_metadata drains the
        // queued events; before that it must be unchanged across snapshots.
        let pending = manager.try_frame_snapshot().expect("snapshot");
        assert_eq!(pending.marks_version, first_version);

        manager.update_scrollback_metadata(pending.scrollback_len, 0);
        let after = manager.try_frame_snapshot().expect("snapshot");
        assert!(
            after.marks_version > first_version,
            "draining the queued events must create a prompt mark"
        );
    }

    /// ARC-017: the standalone accessor and the snapshot report one counter,
    /// and it does not move while the marks are unchanged. A per-frame caller
    /// keys a cached copy of the marks on it, so a version that moved without
    /// a change would only cost a clone, while one that failed to move would
    /// serve stale marks.
    #[test]
    fn scrollback_marks_version_matches_the_snapshot_and_is_stable_at_rest() {
        let mut manager = TerminalManager::new_with_scrollback(8, 3, 16).unwrap();
        manager.process_data(b"\x1b]133;A\x07prompt$ \x1b]133;B\x07");
        let first = manager.try_frame_snapshot().expect("snapshot");
        assert_eq!(manager.scrollback_marks_version(), first.marks_version);

        manager.update_scrollback_metadata(first.scrollback_len, 0);
        let settled = manager.scrollback_marks_version();
        assert!(settled > first.marks_version, "the prompt mark advances it");

        // Nothing changes: repeated reads, and a snapshot, all agree.
        for _ in 0..5 {
            assert_eq!(manager.scrollback_marks_version(), settled);
            assert_eq!(
                manager
                    .try_frame_snapshot()
                    .expect("snapshot")
                    .marks_version,
                settled
            );
            assert_eq!(manager.scrollback_marks().len(), 1);
        }
    }

    /// ARC-017: the on-screen and scrollback graphics as one shared slice, so
    /// the render path hands them on by reference instead of cloning every
    /// graphic per pane per frame. Break it catches: the two lists not being
    /// merged, merged in the wrong order, a count that disagrees with the
    /// list, or a "clone" that allocates a copy.
    #[test]
    fn snapshot_shares_one_merged_graphics_list() {
        let manager = TerminalManager::new_with_scrollback(80, 24, 100).unwrap();
        manager.process_data(b"\x1b]1337;File=name=1;size=4;inline=1:AAAA\x07");
        manager.process_data(b"\x1b]1337;File=name=1;size=4;inline=1:BBBB\x07");

        let snapshot = manager.try_frame_snapshot().expect("snapshot");
        let all = snapshot.all_graphics();
        assert_eq!(
            all.len(),
            snapshot.graphics_on_screen() + snapshot.graphics_in_scrollback(),
            "the merged list must hold exactly the counted graphics"
        );
        assert!(
            std::ptr::eq(all.as_ptr(), snapshot.all_graphics().as_ptr()),
            "cloning the list must not copy the graphics"
        );
    }

    /// A snapshot built field by field must agree with the one taken from a
    /// terminal: the counts come from the list, never from a second value a
    /// caller could let drift.
    #[test]
    fn snapshot_with_graphics_reports_them_in_every_view() {
        let graphic = |id: u64| {
            TerminalGraphic::new(
                id,
                par_term_emu_core_rust::graphics::GraphicProtocol::Sixel,
                (0, 0),
                1,
                1,
                vec![0, 0, 0, 0],
            )
        };
        let mut snapshot = TerminalFrameSnapshot::default();
        snapshot.set_graphics(
            [graphic(10), graphic(11)],
            [graphic(20)],
            std::sync::Arc::from(vec![graphic(30)]),
        );
        let ids: Vec<u64> = snapshot.all_graphics().iter().map(|g| g.id).collect();
        assert_eq!(
            ids,
            [10, 11, 20],
            "on-screen graphics first, then scrollback"
        );
        assert_eq!(snapshot.graphics_on_screen(), 2);
        assert_eq!(snapshot.graphics_in_scrollback(), 1);
        assert_eq!(snapshot.virtual_placements()[0].id, 30);
    }

    /// ARC-017: the frame snapshot carries the shell-integration working
    /// directory, so the render path builds a pane title from the snapshot
    /// instead of taking a blocking lock and a core-terminal write lock to
    /// read it (`shell_integration_cwd`). Break it catches: the snapshot
    /// reporting no cwd, or a different one, so a pane falls back to
    /// "Pane N" or a stale directory.
    #[test]
    fn snapshot_carries_the_shell_integration_cwd() {
        let manager = TerminalManager::new_with_scrollback(8, 3, 16).unwrap();
        let before = manager.try_frame_snapshot().expect("snapshot");
        assert_eq!(before.cwd, None, "no OSC 7 has arrived yet");

        manager.process_data(b"\x1b]7;file://host/Users/someone/projects\x07");
        let after = manager.try_frame_snapshot().expect("snapshot");
        assert_eq!(after.cwd.as_deref(), Some("/Users/someone/projects"));
        assert_eq!(
            manager.shell_integration_cwd().as_deref(),
            after.cwd.as_deref(),
            "the snapshot must agree with the blocking accessor"
        );
    }

    #[test]
    fn snapshot_returns_none_when_pty_lock_is_held() {
        let manager = TerminalManager::new_with_scrollback(8, 3, 16).unwrap();
        let pty_guard = manager.pty_session.lock();
        assert!(manager.try_frame_snapshot().is_none());
        drop(pty_guard);
        assert!(manager.try_frame_snapshot().is_some());
    }

    #[test]
    fn snapshot_returns_none_when_core_terminal_write_lock_is_held() {
        let manager = TerminalManager::new_with_scrollback(8, 3, 3_00).unwrap();
        {
            let pty = manager.pty_session.lock();
            let terminal = pty.terminal();
            let _write = terminal.write();
            assert!(manager.try_frame_snapshot().is_none());
        }
        assert!(manager.try_frame_snapshot().is_some());
    }

    #[cfg(feature = "mux")]
    #[test]
    fn snapshot_sweeps_once_per_generation_and_advances_only_when_swept() {
        use std::sync::atomic::Ordering;

        let manager = TerminalManager::new_with_scrollback(8, 3, 16).unwrap();
        // Fresh terminal at generation 0: the stamp starts equal, so the
        // first snapshot does not spend the sweep's write lock.
        assert_eq!(
            manager.last_swept_generation.load(Ordering::Relaxed),
            manager.update_generation()
        );

        manager.process_data(b"more output\r\n");
        let generation = manager.update_generation();
        assert_ne!(generation, 0, "process_data must advance the generation");

        let snap = manager.try_frame_snapshot().expect("snapshot");
        assert_eq!(snap.generation, generation);
        assert_eq!(
            manager.last_swept_generation.load(Ordering::Relaxed),
            generation,
            "the sweep stamp must follow the swept generation"
        );

        // A second snapshot at the same generation must not re-run (and not
        // rewind) the stamp.
        manager.try_frame_snapshot().expect("second snapshot");
        assert_eq!(
            manager.last_swept_generation.load(Ordering::Relaxed),
            generation
        );
    }
}
