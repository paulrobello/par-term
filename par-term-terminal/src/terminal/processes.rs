//! Process-table inspection for job detection and close confirmation.
//!
//! Split from `terminal/mod.rs` for the repo's 800-line production ceiling.

use std::collections::HashMap;

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};

use super::TerminalManager;

/// A reusable OS process snapshot: executable names grouped by parent PID
/// (ARC-013). One holder refreshes the whole table per cycle instead of
/// building a fresh `System` per pane, and consumers look their shell's
/// children up without touching the table again.
#[derive(Default)]
pub struct ChildProcessSnapshot {
    system: Option<System>,
    children: HashMap<u32, Vec<String>>,
}

impl ChildProcessSnapshot {
    /// Refresh the OS process table and rebuild the parent-to-children map.
    ///
    /// Keeps only what [`TerminalManager::get_running_child_processes`]
    /// needed: process names and parent links, nothing else refreshed.
    /// Returns `false` when the table could not be opened; the previous map
    /// is then left as it was, and no caller may read it as current.
    pub fn refresh(&mut self) -> bool {
        if self.system.is_none() {
            let Ok(system) = System::new_with_specifics(
                RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()),
            ) else {
                return false;
            };
            self.system = Some(system);
        }
        let Some(system) = self.system.as_mut() else {
            return false;
        };
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        self.children.clear();
        for process in system.processes().values() {
            if let (Some(parent), Some(name)) = (process.parent(), process.name().to_str()) {
                self.children
                    .entry(parent.as_u32())
                    .or_default()
                    .push(name.to_owned());
            }
        }
        true
    }

    /// The live child names of `parent` from the last refresh, or an empty
    /// slice when the parent is gone from the table.
    pub fn children(&self, parent: u32) -> &[String] {
        self.children.get(&parent).map_or(&[], Vec::as_slice)
    }
}

impl TerminalManager {
    /// Return names of child processes running under the shell, using the OS
    /// process table.  Skips processes whose name (case-insensitive) is in
    /// `jobs_to_ignore`.
    ///
    /// Returns an empty Vec when the shell PID is unknown, the process has no
    /// children, or `sysinfo` cannot inspect the process table.
    pub fn get_running_child_processes(&self, jobs_to_ignore: &[String]) -> Vec<String> {
        let shell_pid = match self.get_shell_pid() {
            Some(pid) => pid,
            None => return Vec::new(),
        };

        use sysinfo::Pid;

        let Ok(mut sys) = System::new_with_specifics(
            RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing()),
        ) else {
            return Vec::new();
        };
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );

        let parent = Pid::from_u32(shell_pid);
        let ignore_lower: Vec<String> = jobs_to_ignore.iter().map(|s| s.to_lowercase()).collect();

        sys.processes()
            .values()
            .filter(|p| p.parent() == Some(parent))
            .filter_map(|p| p.name().to_str().map(|s| s.to_string()))
            .filter(|name| !ignore_lower.contains(&name.to_lowercase()))
            .collect()
    }

    /// Check if tab close should show a confirmation dialog.
    ///
    /// Uses OS process tree inspection as the primary method (works without
    /// shell integration), falling back to shell integration markers.
    /// Returns the name of the first concerning job, or `None` if clean.
    pub fn should_confirm_close(&self, jobs_to_ignore: &[String]) -> Option<String> {
        // Primary: OS process tree — reliable regardless of shell integration
        let children = self.get_running_child_processes(jobs_to_ignore);
        if let Some(first) = children.into_iter().next() {
            return Some(first);
        }

        // Fallback: shell integration markers (OSC 133) when no PID or no
        // children were found via sysinfo (e.g. shells that don't fork).
        let command_name = self.get_running_command_name()?;
        let command_lower = command_name.to_lowercase();
        if jobs_to_ignore
            .iter()
            .any(|i| i.to_lowercase() == command_lower)
        {
            return None;
        }
        Some(command_name)
    }
}
