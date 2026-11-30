//! Cell-border store snapshot for the renderer (rendering card 01a22802).
//!
//! The core terminal keeps the interned border set table; the renderer needs
//! it to resolve `Cell::border_id`. The table is append-only for the
//! terminal's lifetime, so a snapshot taken at some update generation
//! resolves every id handed out up to that generation — the renderer never
//! needs a fresh copy per frame, only per generation.

use super::TerminalManager;

impl TerminalManager {
    /// Enable cell-border storage and advertise the full feature list.
    ///
    /// Drawing support landed first (the terminal must never advertise what
    /// it cannot draw); the store, pen and feature list are enabled
    /// unconditionally here and the user-facing setting arrives with the
    /// settings card. The geometry engine draws everything the list names.
    pub(crate) fn enable_cell_borders(term: &mut par_term_emu_core_rust::terminal::Terminal) {
        term.set_cell_borders(true);
        term.set_cell_border_features(Some(
            par_term_emu_core_rust::cell_borders::CellBorderFeatures::ALL,
        ));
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
