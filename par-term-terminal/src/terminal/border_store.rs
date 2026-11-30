//! Cell-border store snapshot for the renderer (rendering card 01a22802).
//!
//! The core terminal keeps the interned border set table; the renderer needs
//! it to resolve `Cell::border_id`. The table is append-only for the
//! terminal's lifetime, so a snapshot taken at some update generation
//! resolves every id handed out up to that generation — the renderer never
//! needs a fresh copy per frame, only per generation.

use super::TerminalManager;

impl TerminalManager {
    /// Enable or disable cell-border storage and capability advertisement.
    ///
    /// When enabled the terminal parses `DCS 1 + b`, stores border ids in
    /// cells, and answers the capability query with the full feature list —
    /// the geometry engine the renderer drives draws everything the list
    /// names, except `outside = default-background`, which stays the viewport
    /// fill's job (the painted result is the default background either way).
    /// When disabled no capability reply is sent, and borders already stored
    /// in cells stop being drawn but stay in the grid.
    ///
    /// Driven by `panes.cell_borders` at terminal creation and on config
    /// change; a bare [`TerminalManager`](super::TerminalManager) starts with
    /// the core's default, which is off.
    pub fn set_cell_borders_enabled(&self, on: bool) {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let mut term = terminal.write();
        term.set_cell_borders(on);
        term.set_cell_border_features(
            on.then_some(par_term_emu_core_rust::cell_borders::CellBorderFeatures::ALL),
        );
    }

    /// Whether the terminal currently parses, stores and answers the
    /// cell-border capability query. The read side of
    /// [`Self::set_cell_borders_enabled`].
    pub fn cell_borders_enabled(&self) -> bool {
        let pty = self.pty_session.lock();
        let terminal = pty.terminal();
        let term = terminal.read();
        term.cell_border_features().is_some()
    }

    /// The cached snapshot of this terminal's border set table, or `None`
    /// before the first cell extraction refreshed it. Cheap: an `Arc` clone.
    pub fn border_store_snapshot(
        &self,
    ) -> Option<std::sync::Arc<par_term_emu_core_rust::cell_borders::BorderStore>> {
        self.border_store_cache
            .lock()
            .as_ref()
            .map(|(_, store)| std::sync::Arc::clone(store))
    }

    /// Refresh the border store snapshot if `generation` has moved past the
    /// cached one. Called with the terminal write guard held, so the store
    /// read and the generation stamp are consistent.
    pub(crate) fn refresh_border_store_snapshot(
        &self,
        term: &par_term_emu_core_rust::terminal::Terminal,
        generation: u64,
    ) {
        let mut cache = self.border_store_cache.lock();
        if cache.as_ref().is_none_or(|(g, _)| *g != generation) {
            *cache = Some((generation, std::sync::Arc::new(term.border_store().clone())));
        }
    }
}
