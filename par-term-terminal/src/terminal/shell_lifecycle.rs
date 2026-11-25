//! The shell-integration command lifecycle events (OSC 133).

/// Events produced by shell-integration markers for command lifecycle consumers.
#[derive(Debug, Clone)]
pub enum ShellLifecycleEvent {
    /// A command has started executing (OSC 133 C marker).
    CommandStarted {
        command: String,
        absolute_line: usize,
    },
    /// A command has finished executing (OSC 133 D marker).
    CommandFinished { absolute_line: usize },
}
