//! Overlay UI panel state for a window.
//!
//! Groups all transient overlay/modal/side-panel UI components together.
//! This reduces WindowState's field count and localises all panel visibility
//! logic to one struct.

use crate::agent_usage::panel::AgentUsagePanel;
use crate::ai_inspector::panel::AIInspectorPanel;
use crate::clipboard_history_ui::ClipboardHistoryUI;
use crate::close_confirmation_ui::CloseConfirmationUI;
use crate::command_history::CommandHistory;
use crate::command_history_ui::CommandHistoryUI;
use crate::command_palette::CommandPalette;
use crate::config::Config;
use crate::help_ui::HelpUI;
use crate::integrations_ui::IntegrationsUI;
use crate::pane_rename_ui::PaneRenameUI;
use crate::paste_special_ui::PasteSpecialUI;
use crate::profile::{ProfileManager, storage as profile_storage};
use crate::profile_drawer_ui::ProfileDrawerUI;
use crate::quit_confirmation_ui::QuitConfirmationUI;
use crate::remote_shell_install_ui::RemoteShellInstallUI;
use crate::search::SearchUI;
use crate::shader_install_ui::ShaderInstallUI;
use crate::ssh_connect_ui::SshConnectUI;
use crate::tmux_session_picker_ui::TmuxSessionPickerUI;
use crate::tmux_status_bar_ui::TmuxStatusBarUI;
use anyhow::Result;

pub(crate) struct CollectedMarks {
    pub(crate) terminal: std::sync::Weak<tokio::sync::RwLock<par_term_terminal::TerminalManager>>,
    pub(crate) version: u64,
    pub(crate) marks: std::sync::Arc<[crate::config::ScrollbackMark]>,
}

/// All transient overlay / modal / side-panel UI state for a window.
pub(crate) struct OverlayUiState {
    pub(crate) help_ui: HelpUI,
    pub(crate) clipboard_history_ui: ClipboardHistoryUI,
    pub(crate) command_history_ui: CommandHistoryUI,
    /// Persistent command history model (backing command_history_ui)
    pub(crate) command_history: CommandHistory,
    /// Commands already synced from marks (avoids repeated adds).
    /// `pub(crate)` rather than fully private because access goes through
    /// `self.overlay_ui.synced_commands` from `impl WindowState` methods.
    pub(crate) synced_commands: std::collections::HashSet<String>,
    /// Number of scrollback marks already synced (skip on next iteration).
    pub(crate) synced_mark_count: usize,
    /// Number of core command history entries already synced.
    pub(crate) synced_core_history_count: usize,
    pub(crate) collected_marks: Option<CollectedMarks>,
    pub(crate) paste_special_ui: PasteSpecialUI,
    /// Inline pane-title rename popup (right-click a pane title bar, or the
    /// `rename_pane` action on the focused pane).
    pub(crate) pane_rename_ui: PaneRenameUI,
    pub(crate) tmux_session_picker_ui: TmuxSessionPickerUI,
    pub(crate) tmux_status_bar_ui: TmuxStatusBarUI,
    pub(crate) search_ui: SearchUI,
    pub(crate) command_palette: CommandPalette,
    /// Agent-usage popup panel (opened from the status-bar widget or the
    /// `toggle_agent_usage_panel` action).
    pub(crate) agent_usage_panel: AgentUsagePanel,
    pub(crate) ai_inspector: AIInspectorPanel,
    /// Last known AI Inspector panel consumed width (logical pixels).
    pub(crate) last_inspector_width: f32,
    /// The assistant panel's own width last frame (the persisted width;
    /// `last_inspector_width` includes the Profiles drawer).
    pub(crate) last_inspector_only_width: f32,
    pub(crate) shader_install_ui: ShaderInstallUI,
    /// Receiver for shader installation results (from background thread)
    pub(crate) shader_install_receiver: Option<std::sync::mpsc::Receiver<Result<usize, String>>>,
    pub(crate) integrations_ui: IntegrationsUI,
    /// Receiver for integrations-dialog install results (from a background thread).
    /// `Some` exactly while an install is in flight.
    pub(crate) integrations_install_receiver: Option<
        std::sync::mpsc::Receiver<
            crate::app::window_state::action_handlers::integrations::IntegrationsInstallOutcome,
        >,
    >,
    pub(crate) close_confirmation_ui: CloseConfirmationUI,
    pub(crate) mux_last_tab_ui: crate::mux_last_tab_ui::MuxLastTabUI,
    pub(crate) quit_confirmation_ui: QuitConfirmationUI,
    pub(crate) remote_shell_install_ui: RemoteShellInstallUI,
    pub(crate) ssh_connect_ui: SshConnectUI,
    pub(crate) profile_drawer_ui: ProfileDrawerUI,
    /// Open Profiles… (UX.md PR1): the launcher popup; the drawer above is
    /// its pinned view (PR2).
    pub(crate) profile_launcher_ui: crate::profile_launcher_ui::ProfileLauncherUI,
    pub(crate) profile_manager: ProfileManager,
    /// Pending "Move Tab to New Window" / "Move Tab to Window" request,
    /// drained by `WindowManager::about_to_wait`.
    pub(crate) pending_move_tab_request: Option<crate::app::window_manager::MoveTabRequest>,
    /// `(WindowId, label)` pairs for every *other* par-term window, used to
    /// populate the "Move Tab to Window →" submenu in the tab right-click
    /// context menu. Rebuilt by the window manager only when a window's
    /// number or title changes, and shared from there by every frame that
    /// draws the menu.
    pub(crate) move_tab_candidates: std::sync::Arc<[(winit::window::WindowId, String)]>,
    /// The tree picker (UX.md A15); its rows are refreshed by the window
    /// manager while it is open.
    pub(crate) tree_picker_ui: crate::tree_picker_ui::TreePickerUI,
    /// A tree-picker jump chosen this frame, applied by the window manager
    /// (the target may be another window).
    pub(crate) pending_tree_jump: Option<crate::tree_picker_ui::TreeTarget>,
    /// Right-click menu in a pane body (UX.md V10).
    pub(crate) pane_context_menu: crate::pane_context_menu_ui::PaneContextMenuUI,
    /// Kind-picker popup for `adopt-pane` (the `adopt_pane_agent` action).
    pub(crate) pane_adopt_ui: crate::pane_adopt_ui::PaneAdoptUI,
}

impl OverlayUiState {
    /// Point every migrated picker's footer at the live chord for its
    /// toggle action (UX.md OV5). Called each frame, so every opening path
    /// (chord, menu, ui-test) shows the current binding.
    pub(crate) fn sync_picker_chords(
        &mut self,
        registry: &par_term_keybindings::KeybindingRegistry,
    ) {
        self.command_history_ui.sync_toggle_chord(registry);
        self.clipboard_history_ui.sync_toggle_chord(registry);
        self.tmux_session_picker_ui.sync_toggle_chord(registry);
    }

    pub(crate) fn new(config: &Config) -> Self {
        let command_history_max = config.command_history_max_entries;
        let profile_manager = match profile_storage::load_profiles() {
            Ok(manager) => manager,
            Err(e) => {
                log::warn!("Failed to load profiles: {}", e);
                ProfileManager::new()
            }
        };
        Self {
            help_ui: HelpUI::new(),
            clipboard_history_ui: ClipboardHistoryUI::new(),
            command_history_ui: CommandHistoryUI::new(),
            command_history: {
                let mut ch = CommandHistory::new(command_history_max);
                ch.load();
                ch
            },
            synced_commands: std::collections::HashSet::new(),
            synced_mark_count: 0,
            synced_core_history_count: 0,
            collected_marks: None,
            paste_special_ui: PasteSpecialUI::new(),
            pane_rename_ui: PaneRenameUI::default(),
            tmux_session_picker_ui: TmuxSessionPickerUI::new(),
            tmux_status_bar_ui: TmuxStatusBarUI::new(),
            search_ui: SearchUI::new(),
            command_palette: CommandPalette::new(),
            agent_usage_panel: AgentUsagePanel::new(),
            ai_inspector: AIInspectorPanel::new(config),
            last_inspector_width: 0.0,
            last_inspector_only_width: 0.0,
            shader_install_ui: ShaderInstallUI::new(),
            shader_install_receiver: None,
            integrations_ui: IntegrationsUI::new(),
            integrations_install_receiver: None,
            close_confirmation_ui: CloseConfirmationUI::new(),
            mux_last_tab_ui: crate::mux_last_tab_ui::MuxLastTabUI::new(),
            quit_confirmation_ui: QuitConfirmationUI::new(),
            remote_shell_install_ui: RemoteShellInstallUI::new(),
            ssh_connect_ui: SshConnectUI::new(),
            profile_drawer_ui: ProfileDrawerUI::new(),
            profile_launcher_ui: Default::default(),
            profile_manager,
            pending_move_tab_request: None,
            move_tab_candidates: Default::default(),
            tree_picker_ui: crate::tree_picker_ui::TreePickerUI::new(),
            pending_tree_jump: None,
            pane_context_menu: Default::default(),
            pane_adopt_ui: Default::default(),
        }
    }
}
