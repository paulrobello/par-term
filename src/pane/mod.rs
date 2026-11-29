//! Pane management for split terminal support
//!
//! This module provides the pane infrastructure for split terminals:
//! - `Pane`: Represents a single terminal pane with its own state
//! - `PaneNode`: Tree structure for nested pane splits
//! - `PaneManager`: Coordinates pane operations within a tab
//! - `PaneId`: Unique identifier for each pane

pub mod bell;
mod manager;
pub mod mouse;
pub mod render_cache;
mod tmux_helpers;
mod types;

pub use manager::ExtractResult;
pub use manager::PaneIdRemap;
pub use manager::PaneManager;
pub use manager::{LayoutPreset, ResizeStep};
pub use types::{
    DividerRect, LaunchCommand, NavigationDirection, Pane, PaneBackground, PaneBounds, PaneId,
    PaneNode, RestartState, SplitDirection,
};
pub(crate) use types::{PaneTitleCache, resolve_pane_title};
