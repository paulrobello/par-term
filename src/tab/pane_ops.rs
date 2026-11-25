//! Tab split pane operations.
//!
//! Provides methods for creating, closing, navigating, and resizing split panes
//! within a tab. Pane operations use `PaneManager` to manage the binary tree
//! layout of panes.

use crate::config::Config;
use crate::pane::{NavigationDirection, PaneManager, SplitDirection};
use crate::tab::Tab;
use std::sync::{Arc, atomic::Ordering};
use tokio::runtime::Runtime;

/// How a split is made: focus, DPI scale for config pixels, the new
/// pane's command, and the percent the focused pane keeps.
pub(crate) struct SplitRequest {
    pub(crate) focus_new: bool,
    pub(crate) dpi_scale: f32,
    pub(crate) initial_command: Option<(String, Vec<String>)>,
    pub(crate) split_percent: u8,
    /// A profile split's resolved program (UX.md PR1 "Split with Profile"),
    /// env included — a shell profile's `SHELL` survives, which
    /// `initial_command` would drop. Wins over the inherited tab profile.
    pub(crate) launch: Option<crate::pane::LaunchCommand>,
    /// A profile split's working directory; `None` follows the focused
    /// pane's directory as every split does.
    pub(crate) cwd: Option<String>,
}

impl Tab {
    /// Check if this tab has multiple panes (split)
    pub fn has_multiple_panes(&self) -> bool {
        self.pane_manager
            .as_ref()
            .is_some_and(|pm| pm.has_multiple_panes())
    }

    /// Get the number of panes in this tab
    pub fn pane_count(&self) -> usize {
        self.pane_manager
            .as_ref()
            .map(|pm| pm.pane_count())
            .unwrap_or(1)
    }

    /// Split the current pane horizontally (panes stacked vertically)
    ///
    /// Returns the new pane ID if successful.
    /// `dpi_scale` converts logical pixel config values to physical pixels.
    /// `focus_new` controls whether the new pane receives focus after splitting.
    /// `initial_command` — when `Some((cmd, args))` the new pane runs that process directly.
    pub fn split_horizontal(
        &mut self,
        focus_new: bool,
        config: &Config,
        runtime: Arc<Runtime>,
        dpi_scale: f32,
        initial_command: Option<(String, Vec<String>)>,
        split_percent: u8,
    ) -> anyhow::Result<Option<crate::pane::PaneId>> {
        self.split(
            SplitDirection::Horizontal,
            config,
            runtime,
            SplitRequest {
                focus_new,
                dpi_scale,
                initial_command,
                split_percent,
                launch: None,
                cwd: None,
            },
        )
    }

    /// Split the current pane vertically (panes side by side)
    ///
    /// Returns the new pane ID if successful.
    /// `dpi_scale` converts logical pixel config values to physical pixels.
    /// `focus_new` controls whether the new pane receives focus after splitting.
    /// `initial_command` — when `Some((cmd, args))` the new pane runs that process directly.
    pub fn split_vertical(
        &mut self,
        focus_new: bool,
        config: &Config,
        runtime: Arc<Runtime>,
        dpi_scale: f32,
        initial_command: Option<(String, Vec<String>)>,
        split_percent: u8,
    ) -> anyhow::Result<Option<crate::pane::PaneId>> {
        self.split(
            SplitDirection::Vertical,
            config,
            runtime,
            SplitRequest {
                focus_new,
                dpi_scale,
                initial_command,
                split_percent,
                launch: None,
                cwd: None,
            },
        )
    }

    /// Split the focused pane in the given direction.
    /// `dpi_scale` is used to convert logical pixel config values to physical pixels.
    /// `focus_new` controls whether the new pane receives focus after splitting.
    /// `initial_command` — when `Some((cmd, args))` the new pane runs that process directly.
    fn split(
        &mut self,
        direction: SplitDirection,
        config: &Config,
        runtime: Arc<Runtime>,
        request: SplitRequest,
    ) -> anyhow::Result<Option<crate::pane::PaneId>> {
        self.split_placed(direction, false, config, runtime, request)
    }

    /// Split the focused pane, placing the new pane before (left of /
    /// above) it when `before` is set (UX.md A5).
    pub(crate) fn split_placed(
        &mut self,
        direction: SplitDirection,
        before: bool,
        config: &Config,
        runtime: Arc<Runtime>,
        request: SplitRequest,
    ) -> anyhow::Result<Option<crate::pane::PaneId>> {
        // Check max panes limit
        if config.panes.max_panes > 0 && self.pane_count() >= config.panes.max_panes {
            log::warn!(
                "Cannot split: max panes limit ({}) reached",
                config.panes.max_panes
            );
            return Ok(None);
        }

        // Initialize pane manager and create initial pane if needed
        let needs_initial_pane = self
            .pane_manager
            .as_ref()
            .map(|pm| pm.pane_count() == 0)
            .unwrap_or(true);

        if needs_initial_pane {
            // Create pane manager if it doesn't exist
            if self.pane_manager.is_none() {
                let mut pm = PaneManager::new();
                // Scale from logical pixels (config) to physical pixels for layout
                pm.set_divider_width(
                    config.panes.pane_divider_width.unwrap_or(2.0) * request.dpi_scale,
                );
                pm.set_divider_hit_width(config.panes.pane_divider_hit_width * request.dpi_scale);
                self.pane_manager = Some(pm);
            }

            // Create initial pane with size calculated for AFTER the split
            // (since we know a split is about to happen)
            if let Some(ref mut pm) = self.pane_manager {
                pm.create_initial_pane_for_split(
                    direction,
                    config,
                    Arc::clone(&runtime),
                    self.working_directory.clone(),
                )?;
                log::info!(
                    "Created PaneManager for tab {} with initial pane on first split",
                    self.id
                );
            }
        }

        // A split's explicit command or chosen profile wins; otherwise the
        // tab's profile program when splits inherit it (D5).
        let launch = request
            .launch
            .or_else(|| {
                request
                    .initial_command
                    .map(|(cmd, args)| crate::pane::LaunchCommand::new(cmd, args))
            })
            .or_else(|| {
                config
                    .panes
                    .split_inherits_profile
                    .then(|| self.profile_launch.clone())
                    .flatten()
            });

        // Perform the split
        if let Some(ref mut pm) = self.pane_manager {
            let ratio = (request.split_percent.clamp(10, 90) as f32) / 100.0;
            let new_pane_id = pm.split_placed_in(
                direction,
                before,
                request.focus_new,
                config,
                Arc::clone(&runtime),
                launch,
                ratio,
                request.cwd,
            )?;
            if let Some(id) = new_pane_id {
                log::info!("Split tab {} {:?}, new pane {}", self.id, direction, id);
            }
            Ok(new_pane_id)
        } else {
            Ok(None)
        }
    }

    /// Close the focused pane
    ///
    /// Returns true if this was the last pane (tab should close)
    pub fn close_focused_pane(&mut self) -> bool {
        if let Some(ref mut pm) = self.pane_manager
            && let Some(focused_id) = pm.focused_pane_id()
        {
            let is_last = pm.close_pane(focused_id);
            if is_last {
                // Last pane closed, clear the pane manager
                self.pane_manager = None;
            }
            return is_last;
        }
        // No pane manager or no focused pane means single pane tab
        true
    }

    /// Check for exited panes and close them
    ///
    /// Returns (closed_pane_ids, tab_should_close) where:
    /// - `closed_pane_ids`: Vec of pane IDs that were closed
    /// - `tab_should_close`: true if all panes have exited (tab should close)
    pub fn close_exited_panes(&mut self) -> (Vec<crate::pane::PaneId>, bool) {
        let mut closed_panes = Vec::new();

        // Get IDs of panes whose shells have exited
        let exited_pane_ids: Vec<crate::pane::PaneId> = if let Some(ref pm) = self.pane_manager {
            let focused_id = pm.focused_pane_id();
            pm.all_panes()
                .iter()
                .filter_map(|pane| {
                    let is_running = pane.is_running();
                    crate::debug_info!(
                        "PANE_CHECK",
                        "Pane {} running={} focused={} bounds=({:.0},{:.0} {:.0}x{:.0})",
                        pane.id,
                        is_running,
                        focused_id == Some(pane.id),
                        pane.bounds.x,
                        pane.bounds.y,
                        pane.bounds.width,
                        pane.bounds.height
                    );
                    if !is_running { Some(pane.id) } else { None }
                })
                .collect()
        } else {
            Vec::new()
        };

        // Close each exited pane
        if let Some(ref mut pm) = self.pane_manager {
            for pane_id in exited_pane_ids {
                crate::debug_info!("PANE_CLOSE", "Closing pane {} - shell exited", pane_id);
                let is_last = pm.close_pane(pane_id);
                closed_panes.push(pane_id);

                if is_last {
                    // Last pane closed, clear the pane manager
                    self.pane_manager = None;
                    return (closed_panes, true);
                }
            }
        }

        (closed_panes, false)
    }

    /// Get the pane manager if split panes are enabled
    pub fn pane_manager(&self) -> Option<&PaneManager> {
        self.pane_manager.as_ref()
    }

    /// Get mutable access to the pane manager
    pub fn pane_manager_mut(&mut self) -> Option<&mut PaneManager> {
        self.pane_manager.as_mut()
    }

    /// Initialize the pane manager if not already present
    ///
    /// This is used for tmux integration where we need to create the pane manager
    /// before applying a layout.
    pub fn init_pane_manager(&mut self) {
        if self.pane_manager.is_none() {
            self.pane_manager = Some(PaneManager::new());
        }
    }

    /// Set the pane bounds and resize terminals
    ///
    /// This should be called before creating splits to ensure panes are sized correctly.
    /// If the pane manager doesn't exist yet, this creates it with the bounds set.
    pub fn set_pane_bounds(
        &mut self,
        bounds: crate::pane::PaneBounds,
        cell_width: f32,
        cell_height: f32,
    ) {
        self.set_pane_bounds_with_padding(bounds, cell_width, cell_height, 0.0);
    }

    /// Set the pane bounds and resize terminals with padding
    ///
    /// This should be called before creating splits to ensure panes are sized correctly.
    /// The padding parameter accounts for content inset from pane edges.
    pub fn set_pane_bounds_with_padding(
        &mut self,
        bounds: crate::pane::PaneBounds,
        cell_width: f32,
        cell_height: f32,
        padding: f32,
    ) {
        if self.pane_manager.is_none() {
            let mut pm = PaneManager::new();
            pm.set_bounds(bounds);
            self.pane_manager = Some(pm);
        } else if let Some(ref mut pm) = self.pane_manager {
            pm.set_bounds(bounds);
            let dims_before = self.terminal.try_read().ok().map(|t| t.dimensions());
            pm.resize_all_terminals_with_padding(cell_width, cell_height, padding, 0.0);
            // The tab logger records tab.terminal's stream (the primary pane
            // shares that Arc), so a real transition of that terminal's
            // geometry belongs in the recording as an `r` event. A mux tab's
            // tab.terminal is the hidden shell, whose resizes are not part of
            // the recorded mirror stream — skip.
            if self.tmux.tmux_pane_id.is_none()
                && let Ok(term) = self.terminal.try_read()
                && dims_before.is_none_or(|d| d != term.dimensions())
            {
                let (cols, rows) = term.dimensions();
                crate::session_logger::record_slot_resize(&self.session_logger, cols, rows);
            }
        }
    }

    /// Focus the pane at the given pixel coordinates
    ///
    /// Returns the ID of the newly focused pane, or None if no pane at that position
    pub fn focus_pane_at(&mut self, x: f32, y: f32) -> Option<crate::pane::PaneId> {
        if let Some(ref mut pm) = self.pane_manager {
            pm.focus_pane_at(x, y)
        } else {
            None
        }
    }

    /// Get the ID of the currently focused pane
    pub fn focused_pane_id(&self) -> Option<crate::pane::PaneId> {
        self.pane_manager
            .as_ref()
            .and_then(|pm| pm.focused_pane_id())
    }

    /// Check if a specific pane is focused
    pub fn is_pane_focused(&self, pane_id: crate::pane::PaneId) -> bool {
        self.focused_pane_id() == Some(pane_id)
    }

    /// Navigate to an adjacent pane
    pub fn navigate_pane(&mut self, direction: NavigationDirection) {
        if let Some(ref mut pm) = self.pane_manager {
            pm.navigate(direction);
        }
    }

    /// Swap the focused pane with its neighbor in the given direction.
    /// Returns the swapped `(focused, neighbor)` pair, or None when there
    /// is no pane manager, no focused pane, or nothing lies that way.
    pub fn swap_pane(
        &mut self,
        direction: NavigationDirection,
    ) -> Option<(crate::pane::PaneId, crate::pane::PaneId)> {
        let pm = self.pane_manager.as_mut()?;
        let focused = pm.focused_pane_id()?;
        let neighbor = pm.neighbor_in_direction(focused, direction)?;
        pm.swap_panes(focused, neighbor)
            .then_some((focused, neighbor))
    }

    /// Check if a position is on a divider
    pub fn is_on_divider(&self, x: f32, y: f32) -> bool {
        self.pane_manager
            .as_ref()
            .is_some_and(|pm| pm.is_on_divider(x, y))
    }

    /// Find divider at position
    ///
    /// Returns the divider index if found
    pub fn find_divider_at(&self, x: f32, y: f32) -> Option<usize> {
        self.pane_manager
            .as_ref()
            .and_then(|pm| pm.find_divider_at(x, y, pm.divider_hit_padding()))
    }

    /// Get divider info by index
    pub fn get_divider(&self, index: usize) -> Option<crate::pane::DividerRect> {
        self.pane_manager
            .as_ref()
            .and_then(|pm| pm.get_divider(index))
    }

    /// Drag a divider to a new position
    pub fn drag_divider(&mut self, divider_index: usize, x: f32, y: f32) {
        if let Some(ref mut pm) = self.pane_manager {
            pm.drag_divider(divider_index, x, y);
        }
    }

    /// Restore a pane layout from a saved session
    ///
    /// Replaces the current single-pane layout with a saved pane tree.
    /// Each leaf in the tree gets a new terminal session with the saved CWD.
    /// If the build fails, the tab keeps its existing single pane.
    pub fn restore_pane_layout(
        &mut self,
        layout: &crate::session::SessionPaneNode,
        config: &Config,
        runtime: Arc<Runtime>,
    ) {
        let mut pm = PaneManager::new();
        pm.set_divider_width(config.panes.pane_divider_width.unwrap_or(1.0));
        pm.set_divider_hit_width(config.panes.pane_divider_hit_width);

        match pm.build_from_layout(layout, config, runtime) {
            Ok(()) => {
                log::info!(
                    "Restored pane layout for tab {} ({} panes)",
                    self.id,
                    pm.pane_count()
                );
                self.pane_manager = Some(pm);
            }
            Err(e) => {
                log::warn!(
                    "Failed to restore pane layout for tab {}: {}, keeping single pane",
                    self.id,
                    e
                );
            }
        }
    }

    /// Start refresh tasks for panes not already polled by the tab or a pane task.
    ///
    /// Must be called after pane creation (split, restore) to ensure each pane's
    /// terminal output triggers redraws. Without this, only `tab.terminal` is polled
    /// by the tab refresh task, so secondary panes never trigger redraws.
    pub fn start_pane_refresh_tasks(
        &mut self,
        runtime: Arc<Runtime>,
        window: Arc<winit::window::Window>,
        active_fps: u32,
        inactive_fps: u32,
    ) {
        if let Some(ref mut pm) = self.pane_manager {
            let is_tab_active = self.is_active.load(Ordering::Relaxed);
            for pane in pm.all_panes_mut() {
                pane.is_active.store(is_tab_active, Ordering::Relaxed);
                if self
                    .refresh_task
                    .as_ref()
                    .is_some_and(|task| !task.is_finished())
                    && Arc::ptr_eq(&pane.terminal, &self.terminal)
                {
                    pane.stop_refresh_task();
                } else if pane
                    .refresh_task
                    .as_ref()
                    .is_none_or(|task| task.is_finished())
                {
                    pane.start_refresh_task(
                        Arc::clone(&runtime),
                        Arc::clone(&window),
                        active_fps,
                        inactive_fps,
                    );
                }
            }
        }
    }
}
