//! Bounded subprocess execution (QA-021: single shared copy).
//!
//! The implementation lives in `par-term-scripting/src/process_timeout.rs`:
//! the root crate depends on that crate, so the helper cannot live here and
//! be imported from there. Every root caller keeps its old path via the
//! re-exports below.

pub(crate) use par_term_scripting::process_timeout::{
    BoundedOutput, output_with_timeout, stdout_with_timeout,
};
