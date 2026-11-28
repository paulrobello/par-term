//! Single entry point for the workspace's YAML API surface.
//!
//! Every parse and serialize in the workspace goes through this module rather
//! than `serde_yaml_ng` directly, so a backend change touches one file. The
//! backend is `serde_yaml_ng` unchanged: names, signatures, error text, and
//! output formatting are identical to the direct calls this replaced.

pub use serde_yaml_ng::{
    Error, Mapping, Value, from_slice, from_str, from_value, to_string, to_value,
};
