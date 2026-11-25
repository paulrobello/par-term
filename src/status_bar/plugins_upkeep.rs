//! Per-frame plugin upkeep for the status bar.
//!
//! [`StatusBarUI::update_plugins`] lives here rather than in `mod.rs` to keep
//! that file near the 500-line warn line: discovery refresh, the enabled-set
//! reconcile, and process polling form one self-contained unit.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use par_term_scripting::manifest::{SettingSchemaEntry, validate_settings};
use par_term_scripting::observer::ScriptEventForwarder;
use par_term_scripting::plugin_manager::{EnabledPlugin, PluginHost};

use crate::config::Config;
use crate::pane::PaneId;
use crate::tab::{TabId, TabManager};

use super::StatusBarUI;

/// How often the plugins root is re-scanned for new or changed manifests.
const PLUGIN_DISCOVERY_INTERVAL: Duration = Duration::from_secs(300);

impl StatusBarUI {
    /// Plugin upkeep: periodic discovery refresh, enabled-set reconcile,
    /// and process polling.
    ///
    /// Runs from the event loop's poll-task table (ARC-010), NOT from the
    /// render pipeline: an idle window draws no frames, so frame-path upkeep
    /// never ran there and a plugin's `SetWidget` output waited for an
    /// unrelated frame. Returns whether the host's visible output (widget
    /// texts, panels, overlays) changed since the call, which the poll task
    /// turns into a redraw request.
    pub(crate) fn update_plugins(&mut self, config: &Config) -> bool {
        let version_before = self.plugins.output_version();
        // Scan on the first call and every interval thereafter; a re-scan
        // never stops or spawns anything by itself.
        if self
            .plugins_last_discovery
            .is_none_or(|at| at.elapsed() >= PLUGIN_DISCOVERY_INTERVAL)
        {
            self.plugins
                .refresh_discovery(&Config::config_dir().join("plugins"));
            self.plugins_last_discovery = Some(Instant::now());
            // A re-scan may have brought manifests with changed schemas, so
            // the next enabled-set rebuild is forced even when the config is
            // unchanged (QA-009).
            self.plugins_dirty = true;
        }

        // The validated + serialized enabled-set is rebuilt only when the
        // enabled inputs (id + persisted settings) or a manifest re-scan
        // moved; identical inputs reconcile to the same host state, so the
        // skip is behavior-preserving (QA-009).
        let inputs: Vec<(String, HashMap<String, serde_json::Value>)> = config
            .automation
            .plugins
            .iter()
            .filter(|state| state.enabled)
            .map(|state| (state.id.clone(), state.settings.clone()))
            .collect();
        // Validation + serialization (the audited QA-009 cost) reruns only
        // when the enabled inputs or a manifest re-scan moved. apply_enabled
        // itself stays unconditional — its spawn loop is what retries a
        // plugin whose spawn armed a backoff, so caching it would stall
        // those retries until the next config or discovery change.
        let rebuild = self.plugins_dirty || self.plugin_inputs_cache.as_ref() != Some(&inputs);
        let settings_json: Vec<String> = if rebuild {
            let built: Vec<String> = inputs
                .iter()
                .map(|(id, settings)| self.validated_settings_json(id, settings))
                .collect();
            self.plugin_inputs_cache = Some(inputs);
            self.plugin_settings_json_cache = Some(built.clone());
            self.plugins_dirty = false;
            #[cfg(test)]
            {
                self.plugin_rebuild_count += 1;
            }
            built
        } else {
            self.plugin_settings_json_cache
                .as_ref()
                .expect("a cache hit implies a prior build")
                .clone()
        };
        let enabled: Vec<EnabledPlugin> = config
            .automation
            .plugins
            .iter()
            .filter(|state| state.enabled)
            .map(|state| state.id.clone())
            .zip(settings_json)
            .map(|(id, settings_json)| EnabledPlugin { id, settings_json })
            .collect();
        // A plugin leaving the enabled set ends its invalid-settings
        // episode, so re-enabling it warns again instead of staying silent
        // forever.
        let enabled_ids: HashSet<String> = enabled.iter().map(|e| e.id.clone()).collect();
        self.plugin_settings_warned.clear_except(&enabled_ids);
        self.plugins.apply_enabled(&enabled);
        self.plugins.poll();

        // The theme seam: sync_theme runs every poll — a same-name sync also
        // greets a (re)spawned theme-subscribed plugin — but the Theme is
        // constructed only when the configured name changes (QA-009).
        let theme_name = config.theme_colors.theme.clone();
        if self
            .theme_cache
            .as_ref()
            .is_none_or(|(cached, _)| *cached != theme_name)
        {
            let theme = config.load_theme();
            #[cfg(test)]
            {
                self.theme_load_count += 1;
            }
            self.theme_cache = Some((theme_name, theme));
        }
        if let Some((_, theme)) = self.theme_cache.as_ref() {
            self.plugins.sync_theme(theme);
        }
        self.plugins.output_version() != version_before
    }

    /// Reconcile plugin-event observer registrations against the window's
    /// tabs and pump drained events into the running plugins.
    ///
    /// Called once per event-loop wake beside the tab-script sweep — NOT
    /// from [`StatusBarUI::update_plugins`], which runs on the render path
    /// and never sees the tab list. Each subscribed plugin's forwarder is
    /// registered as an observer on every tab terminal of this window, and
    /// on every pane terminal of a mux tab (whose panes, not `terminal`,
    /// carry the daemon-fed output the user sees): delivery is
    /// window-wide (each event originates at exactly one terminal, so
    /// nothing is duplicated; events carry no tab attribution in v1). A
    /// registration that misses on a contended terminal lock retries on
    /// the next wake.
    pub(crate) fn pump_plugin_events(&mut self, tabs: &TabManager) {
        // The common case — no subscribed plugins, nothing registered —
        // exits before touching the tab list.
        if self.plugins.subscription_forwarders().is_empty() && self.plugin_observer_ids.is_empty()
        {
            return;
        }

        // Pass A — the desired registration set: every live forwarder on
        // every live tab's terminal and, for a mux tab, on every mirror
        // pane terminal. `None` names the tab terminal; `Some(id)` a pane.
        let mut desired: HashSet<(String, TabId, Option<PaneId>)> = HashSet::new();
        for plugin_id in self.plugins.subscription_forwarders().keys() {
            for tab in tabs.tabs() {
                desired.insert((plugin_id.clone(), tab.id, None));
                if tab.is_mux_tab()
                    && let Some(pm) = tab.pane_manager()
                {
                    for pane in pm.all_panes() {
                        desired.insert((plugin_id.clone(), tab.id, Some(pane.id)));
                    }
                }
            }
        }

        // Register anything desired but missing.
        for key in &desired {
            if self.plugin_observer_ids.contains_key(key) {
                continue;
            }
            let Some(tab) = tabs.tabs().iter().find(|tab| tab.id == key.1) else {
                continue;
            };
            let Some(forwarder) = self.plugins.subscription_forwarders().get(&key.0) else {
                continue;
            };
            let terminal = match key.2 {
                // A pane registration targets that pane's terminal — the
                // pane may be gone already (the reconcile is per-frame);
                // a missing pane simply retries or is dropped as stale.
                None => &tab.terminal,
                Some(pane_id) => match tab.pane_manager().and_then(|pm| pm.get_pane(pane_id)) {
                    Some(pane) => &pane.terminal,
                    None => continue,
                },
            };
            let Ok(terminal) = terminal.try_read() else {
                continue;
            };
            let observer_id = terminal.add_observer(forwarder.clone());
            self.plugin_observer_ids.insert(key.clone(), observer_id);
        }

        // Unregister anything registered but no longer desired.
        let stale: Vec<(String, TabId, Option<PaneId>)> = self
            .plugin_observer_ids
            .keys()
            .filter(|key| !desired.contains(*key))
            .cloned()
            .collect();
        for key in stale {
            if let Some(observer_id) = self.plugin_observer_ids.remove(&key) {
                // A closed tab's terminal (and the observer registry inside
                // it) is gone with the tab — dropping the map entry is the
                // whole cleanup there, and a closed pane is gone with its
                // terminal the same way. Only a live terminal needs an
                // explicit unregister.
                if let Some(tab) = tabs.tabs().iter().find(|tab| tab.id == key.1) {
                    let terminal = match key.2 {
                        None => Some(tab.terminal.clone()),
                        Some(pane_id) => tab
                            .pane_manager()
                            .and_then(|pm| pm.get_pane(pane_id))
                            .map(|pane| pane.terminal.clone()),
                    };
                    if let Some(terminal) = terminal
                        && let Ok(term) = terminal.try_read()
                    {
                        term.remove_observer(observer_id);
                    }
                }
            }
        }

        // Pass B — drain each forwarder and deliver to its plugin. The Arc
        // clones release the host borrow before delivery mutates it.
        let to_drain: Vec<(String, std::sync::Arc<ScriptEventForwarder>)> = self
            .plugins
            .subscription_forwarders()
            .iter()
            .map(|(id, forwarder)| (id.clone(), std::sync::Arc::clone(forwarder)))
            .collect();
        for (plugin_id, forwarder) in &to_drain {
            let events = forwarder.drain_events();
            if !events.is_empty() {
                self.plugins.deliver_events(plugin_id, &events);
            }
        }
    }

    /// Discovery-cache size for the `plugins_loaded` ui-test operand.
    pub(crate) fn plugins_discovered_count(&self) -> usize {
        self.plugins.discovered_count()
    }

    /// Whether any plugin has published a non-empty widget text, for the
    /// `plugin_widget_set` ui-test operand.
    pub(crate) fn any_plugin_widget_text(&self) -> bool {
        self.plugins.widget_texts().values().any(|t| !t.is_empty())
    }

    /// Whether any panel plugin has pushed a panel, for the
    /// `plugin_panel_set` ui-test operand.
    pub(crate) fn any_plugin_panel_pushed(&self) -> bool {
        !self.plugins.panel_contents().is_empty()
    }

    /// Whether any plugin action invocation was successfully delivered
    /// this session, for the `plugin_action_dispatched` ui-test operand.
    pub(crate) fn any_plugin_action_dispatched(&self) -> bool {
        self.plugins.actions_dispatched_count() >= 1
    }

    /// Mutable access to the plugin host, for keybinding dispatch of
    /// plugin-contributed palette actions
    /// (`plugin-action:<plugin_id>:<action_id>`).
    pub(crate) fn plugin_host_mut(&mut self) -> &mut PluginHost {
        &mut self.plugins
    }

    /// Read-only access to the plugin host, for enumerating plugin-contributed
    /// palette actions when the command palette opens.
    pub(crate) fn plugin_host(&self) -> &PluginHost {
        &self.plugins
    }

    /// Persisted settings serialized as the one argv JSON string, validated
    /// against the discovered manifest's schema. Invalid persisted values
    /// warn (once per episode — this runs per rebuild) and fall back to the
    /// schema defaults rather than blocking the plugin; an undiscovered
    /// plugin's settings pass through untouched (the host warns on apply).
    fn validated_settings_json(
        &mut self,
        id: &str,
        settings: &HashMap<String, serde_json::Value>,
    ) -> String {
        let schema: &[SettingSchemaEntry] = self
            .plugins
            .discovered(id)
            .and_then(|found| found.manifest.status_bar_widget.as_ref())
            .map(|widget| widget.schema.as_slice())
            .unwrap_or(&[]);
        let settings = match validate_settings(schema, settings) {
            Ok(valid) => {
                self.plugin_settings_warned.clear(id);
                valid
            }
            Err(reason) => {
                if self.plugin_settings_warned.should_warn(id) {
                    log::warn!(
                        "plugin '{}' has invalid persisted settings ({}); using schema defaults",
                        id,
                        reason
                    );
                }
                validate_settings(schema, &HashMap::new()).unwrap_or_default()
            }
        };
        serde_json::to_string(&settings).unwrap_or_else(|_| "{}".to_string())
    }
}

impl StatusBarUI {
    /// Drain plugin crash-cap events (a supervisor gave up on a crash
    /// looping entry) for the window layer to surface as crash-triage
    /// offers — same consent surface as a crashed pane.
    pub(crate) fn drain_plugin_crash_caps(
        &mut self,
    ) -> Vec<par_term_scripting::plugin_manager::PluginCrashCap> {
        self.plugins.drain_crash_caps()
    }
}

#[cfg(test)]
mod upkeep_cache_tests {
    use super::*;
    use crate::config::PluginStateConfig;

    /// QA-009: identical enabled inputs skip the validate/serialize rebuild,
    /// settings changes force it, and the theme is constructed only when the
    /// configured name changes while sync_theme still runs per poll.
    #[test]
    fn update_plugins_caches_inputs_and_theme() {
        let mut ui = StatusBarUI::new();
        let config_with = |value: &str| -> Config {
            let mut config = Config::default();
            config.automation.plugins = vec![PluginStateConfig {
                id: "demo".to_string(),
                enabled: true,
                settings: HashMap::from([(
                    "threshold".to_string(),
                    serde_json::Value::String(value.to_string()),
                )]),
                section: None,
            }];
            config
        };

        let config = config_with("1");
        let _ = ui.update_plugins(&config);
        assert_eq!(ui.plugin_rebuild_count, 1, "first poll rebuilds");
        assert_eq!(ui.theme_load_count, 1, "theme built on first poll");

        // Identical config: neither cache rebuilds.
        let _ = ui.update_plugins(&config);
        assert_eq!(ui.plugin_rebuild_count, 1);
        assert_eq!(ui.theme_load_count, 1, "same theme name is not rebuilt");

        // A settings change forces the plugin rebuild only.
        let changed = config_with("2");
        let _ = ui.update_plugins(&changed);
        assert_eq!(ui.plugin_rebuild_count, 2);
        assert_eq!(ui.theme_load_count, 1);

        // A theme change forces the theme rebuild only.
        let mut themed = changed.clone();
        themed.theme_colors.theme = "Dracula".to_string();
        let _ = ui.update_plugins(&themed);
        assert_eq!(ui.plugin_rebuild_count, 2);
        assert_eq!(ui.theme_load_count, 2);
    }
}
