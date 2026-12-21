//! Reusable helpers for the `par-term-acp-harness` binary.
//!
//! # Modules
//!
//! - [`transcript`] — transcript file writing (tee stdout + file)
//! - [`recovery`] — harness event flags and permission-option selection
//! - [`logging`] — minimal stderr logger so `log::warn!` surfaces (PT-014)
//! - [`validate`] — `--par-term-bin` startup validation (PT-012)

pub mod logging;
pub mod recovery;
pub mod transcript;
pub mod validate;

// Convenience re-exports so callers can write `par_term_acp::harness::*`.
pub use logging::init_stderr_logger;
pub use recovery::{HarnessEventFlags, choose_permission_option};
pub use transcript::{init_transcript, println_tee, transcript_slot};
pub use validate::validate_par_term_bin;
