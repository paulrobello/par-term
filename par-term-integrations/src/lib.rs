//! Installers and migrations that set par-term up in the user's environment:
//! shell integration scripts, the agent skill, shell quoting for the
//! scripts, and the migration of the legacy config directory.
//!
//! Each module keeps the name it had in the root crate, which re-exports
//! them, so existing `par_term::<module>` paths are unchanged.
#![forbid(unsafe_code)]

pub mod config_migration;
pub mod shell_integration_installer;
pub mod shell_quote;
pub mod skill_installer;
