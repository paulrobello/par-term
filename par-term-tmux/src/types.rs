//! Core types for tmux integration
//!
//! These types map to tmux's internal structures and are used to
//! synchronize state between tmux and par-term.

/// tmux window ID (e.g., @0, @1)
pub type TmuxWindowId = u64;

/// tmux pane ID (e.g., %0, %1)
pub type TmuxPaneId = u64;

/// par-mux workspace ID (e.g., +0, +1) — par-mux's own level above
/// sessions; tmux has no concept of it
pub type TmuxWorkspaceId = u64;

/// Information about a tmux session
#[derive(Debug, Clone)]
pub struct TmuxSessionInfo {
    /// Session name
    pub name: String,
    /// Session ID (e.g., $0)
    pub id: u64,
    /// Whether this session is attached
    pub attached: bool,
    /// Number of windows in the session
    pub window_count: usize,
    /// Creation timestamp
    pub created: std::time::SystemTime,
    /// Last activity timestamp
    pub activity: std::time::SystemTime,
}

/// A tmux window (corresponds to a par-term tab)
#[derive(Debug, Clone)]
pub struct TmuxWindow {
    /// Window ID (e.g., @0)
    pub id: TmuxWindowId,
    /// Window name/title
    pub name: String,
    /// Window index (1-based in tmux)
    pub index: usize,
    /// Whether this is the active window
    pub active: bool,
    /// Layout string (e.g., "89x24,0,0{44x24,0,0,1,44x24,45,0,2}")
    pub layout: String,
    /// Panes in this window
    pub panes: Vec<TmuxPane>,
}

impl TmuxWindow {
    /// Create a new window
    pub fn new(id: TmuxWindowId, name: String, index: usize) -> Self {
        Self {
            id,
            name,
            index,
            active: false,
            layout: String::new(),
            panes: Vec::new(),
        }
    }
}

/// A tmux pane (corresponds to a split pane in par-term)
#[derive(Debug, Clone)]
pub struct TmuxPane {
    /// Pane ID (e.g., %0)
    pub id: TmuxPaneId,
    /// Whether this pane is active in its window
    pub active: bool,
    /// Pane width in characters
    pub width: usize,
    /// Pane height in characters
    pub height: usize,
    /// Pane X position in characters
    pub x: usize,
    /// Pane Y position in characters
    pub y: usize,
    /// Current command running in the pane
    pub current_command: String,
    /// Pane title (from OSC sequences)
    pub title: String,
}

impl TmuxPane {
    /// Create a new pane
    pub fn new(id: TmuxPaneId) -> Self {
        Self {
            id,
            active: false,
            width: 80,
            height: 24,
            x: 0,
            y: 0,
            current_command: String::new(),
            title: String::new(),
        }
    }

    /// Set pane geometry
    pub fn set_geometry(&mut self, x: usize, y: usize, width: usize, height: usize) {
        self.x = x;
        self.y = y;
        self.width = width;
        self.height = height;
    }
}

/// Deepest container nesting `TmuxLayout::parse` accepts. tmux itself cannot
/// nest more than a few dozen levels, so this is generous — but unbounded
/// recursion here stack-overflows (SIGABRT, uncatchable) on hostile input.
pub const MAX_LAYOUT_DEPTH: usize = 256;

/// Parsed tmux layout information
#[derive(Debug, Clone)]
pub struct TmuxLayout {
    /// Root layout node
    pub root: LayoutNode,
}

/// A node in the tmux layout tree
#[derive(Clone)]
pub enum LayoutNode {
    /// A leaf pane
    Pane {
        /// Pane ID
        id: TmuxPaneId,
        /// Width in characters
        width: usize,
        /// Height in characters
        height: usize,
        /// X position
        x: usize,
        /// Y position
        y: usize,
    },
    /// Horizontal split (panes stacked vertically)
    HorizontalSplit {
        /// Total width
        width: usize,
        /// Total height
        height: usize,
        /// X position
        x: usize,
        /// Y position
        y: usize,
        /// Child nodes
        children: Vec<LayoutNode>,
    },
    /// Vertical split (panes side by side)
    VerticalSplit {
        /// Total width
        width: usize,
        /// Total height
        height: usize,
        /// X position
        x: usize,
        /// Y position
        y: usize,
        /// Child nodes
        children: Vec<LayoutNode>,
    },
}

impl TmuxLayout {
    /// Parse a tmux layout string
    ///
    /// Format example: "89x24,0,0{44x24,0,0,1,44x24,45,0,2}"
    /// - `89x24,0,0` = dimensions and position
    /// - `{...}` = vertical split (panes side by side)
    /// - `[...]` = horizontal split (panes stacked)
    /// - Number at end = pane ID
    ///
    /// The layout string may carry a tmux checksum prefix ("xxxx,", 4 hex
    /// digits). It is verified against tmux's own `layout_checksum` and a
    /// mismatch is logged; the layout still parses because the par-mux daemon
    /// emits `0000` placeholder checksums by design. Unlike tmux, trailing
    /// content after the last cell rejects the parse, and nesting past
    /// `MAX_LAYOUT_DEPTH` fails instead of recursing unboundedly.
    pub fn parse(layout_str: &str) -> Option<Self> {
        let layout_str = layout_str.trim();

        // Split off the checksum prefix if present (format: "xxxx,..." where xxxx is hex)
        let (stated_checksum, layout_str) = if let Some(comma_idx) = layout_str.find(',') {
            // Check if prefix looks like a checksum (4 hex chars before first comma)
            if comma_idx == 4 && layout_str[..4].chars().all(|c| c.is_ascii_hexdigit()) {
                (Some(&layout_str[..4]), &layout_str[5..]) // Skip "xxxx,"
            } else {
                (None, layout_str)
            }
        } else {
            (None, layout_str)
        };

        if layout_str.is_empty() {
            return None;
        }

        if let Some(stated) = stated_checksum {
            let computed = layout_checksum(layout_str);
            if computed != stated {
                log::warn!(
                    "[TMUX] layout checksum mismatch: stated {stated}, computed {computed} — parsing anyway"
                );
            }
        }

        let (node, rest) = Self::parse_node(layout_str, 0)?;
        if !rest.is_empty() {
            log::warn!(
                "[TMUX] layout has unparsed trailing content: {rest:?} — rejecting like tmux"
            );
            return None;
        }
        Some(Self { root: node })
    }

    /// Parse a single node from the layout string
    /// Returns the parsed node and the remaining unparsed string
    fn parse_node(s: &str, depth: usize) -> Option<(LayoutNode, &str)> {
        if depth > MAX_LAYOUT_DEPTH {
            return None;
        }
        // Parse dimensions: WIDTHxHEIGHT,X,Y
        let (width, s) = Self::parse_number(s)?;
        let s = s.strip_prefix('x')?;
        let (height, s) = Self::parse_number(s)?;
        let s = s.strip_prefix(',')?;
        let (x, s) = Self::parse_number(s)?;
        let s = s.strip_prefix(',')?;
        let (y, s) = Self::parse_number(s)?;

        // Check what follows: either a split or a pane ID
        if let Some(rest) = s.strip_prefix('{') {
            // Vertical split (panes side by side)
            let (children, rest) = Self::parse_children(rest, '}', depth + 1)?;
            Some((
                LayoutNode::VerticalSplit {
                    width,
                    height,
                    x,
                    y,
                    children,
                },
                rest,
            ))
        } else if let Some(rest) = s.strip_prefix('[') {
            // Horizontal split (panes stacked)
            let (children, rest) = Self::parse_children(rest, ']', depth + 1)?;
            Some((
                LayoutNode::HorizontalSplit {
                    width,
                    height,
                    x,
                    y,
                    children,
                },
                rest,
            ))
        } else if let Some(rest) = s.strip_prefix(',') {
            // Pane ID follows
            let (id, rest) = Self::parse_number(rest)?;
            Some((
                LayoutNode::Pane {
                    id: id as TmuxPaneId,
                    width,
                    height,
                    x,
                    y,
                },
                rest,
            ))
        } else if s.is_empty() || s.starts_with(',') || s.starts_with('}') || s.starts_with(']') {
            // End of string or parent container - this shouldn't happen for a valid pane
            // but handle gracefully
            None
        } else {
            None
        }
    }

    /// Parse children of a split container
    fn parse_children(s: &str, end_char: char, depth: usize) -> Option<(Vec<LayoutNode>, &str)> {
        let mut children = Vec::new();
        let mut remaining = s;

        loop {
            // Parse a child node
            let (child, rest) = Self::parse_node(remaining, depth)?;
            children.push(child);
            remaining = rest;

            // Check what follows
            if remaining.starts_with(end_char) {
                // End of this container
                return Some((children, &remaining[1..]));
            } else if remaining.starts_with(',') {
                // More children follow
                remaining = &remaining[1..];
            } else {
                // Unexpected character
                return None;
            }
        }
    }

    /// Parse a number from the start of the string
    fn parse_number(s: &str) -> Option<(usize, &str)> {
        let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        if end == 0 {
            return None;
        }
        let num = s[..end].parse().ok()?;
        Some((num, &s[end..]))
    }

    /// Get all pane IDs in the layout
    pub fn pane_ids(&self) -> Vec<TmuxPaneId> {
        let mut ids = Vec::new();
        Self::collect_pane_ids(&self.root, &mut ids);
        ids
    }

    fn collect_pane_ids(node: &LayoutNode, ids: &mut Vec<TmuxPaneId>) {
        match node {
            LayoutNode::Pane { id, .. } => {
                ids.push(*id);
            }
            LayoutNode::HorizontalSplit { children, .. }
            | LayoutNode::VerticalSplit { children, .. } => {
                for child in children {
                    Self::collect_pane_ids(child, ids);
                }
            }
        }
    }
}

/// tmux's `layout_checksum` (layout.c): rotate the 16-bit sum right by one,
/// then add each byte of the cell string; rendered as 4 lowercase hex digits.
fn layout_checksum(cells: &str) -> String {
    let mut csum: u16 = 0;
    for byte in cells.bytes() {
        csum = csum.rotate_right(1).wrapping_add(u16::from(byte));
    }
    format!("{csum:04x}")
}

impl Drop for LayoutNode {
    fn drop(&mut self) {
        // Flatten children before they drop so the generated drop glue stays
        // flat: a deep tree unwinds through this loop instead of one drop
        // recursion frame per nesting level (uncatchable stack overflow).
        let mut stack: Vec<LayoutNode> = Vec::new();
        match self {
            LayoutNode::Pane { .. } => {}
            LayoutNode::HorizontalSplit { children, .. }
            | LayoutNode::VerticalSplit { children, .. } => {
                stack.append(children);
            }
        }
        while let Some(mut node) = stack.pop() {
            match &mut node {
                LayoutNode::Pane { .. } => {}
                LayoutNode::HorizontalSplit { children, .. }
                | LayoutNode::VerticalSplit { children, .. } => {
                    stack.append(children);
                }
            }
        }
    }
}

/// Debug output stops descending past this depth so a deep (hand-built) tree
/// cannot overflow the stack through `{:?}` either.
const DEBUG_MAX_DEPTH: usize = 64;

/// Depth-carrying Debug wrapper so nested children keep counting levels.
struct DebugCapped<'a>(&'a LayoutNode, usize);

impl std::fmt::Debug for DebugCapped<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        LayoutNode::fmt_capped(self.0, f, self.1)
    }
}

impl std::fmt::Debug for LayoutNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        Self::fmt_capped(self, f, 0)
    }
}

impl LayoutNode {
    fn fmt_capped(
        node: &LayoutNode,
        f: &mut std::fmt::Formatter<'_>,
        depth: usize,
    ) -> std::fmt::Result {
        if depth > DEBUG_MAX_DEPTH {
            return f.write_str("...");
        }
        match node {
            LayoutNode::Pane {
                id,
                width,
                height,
                x,
                y,
            } => f
                .debug_struct("Pane")
                .field("id", id)
                .field("width", width)
                .field("height", height)
                .field("x", x)
                .field("y", y)
                .finish(),
            LayoutNode::HorizontalSplit {
                width,
                height,
                x,
                y,
                children,
            }
            | LayoutNode::VerticalSplit {
                width,
                height,
                x,
                y,
                children,
            } => {
                let name = if matches!(node, LayoutNode::HorizontalSplit { .. }) {
                    "HorizontalSplit"
                } else {
                    "VerticalSplit"
                };
                let children: Vec<DebugCapped<'_>> =
                    children.iter().map(|c| DebugCapped(c, depth + 1)).collect();
                f.debug_struct(name)
                    .field("width", width)
                    .field("height", height)
                    .field("x", x)
                    .field("y", y)
                    .field("children", &children)
                    .finish()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_single_pane() {
        let layout = TmuxLayout::parse("89x24,0,0,1").unwrap();
        match layout.root {
            LayoutNode::Pane {
                id,
                width,
                height,
                x,
                y,
            } => {
                assert_eq!(id, 1);
                assert_eq!(width, 89);
                assert_eq!(height, 24);
                assert_eq!(x, 0);
                assert_eq!(y, 0);
            }
            _ => panic!("Expected single pane"),
        }
    }

    #[test]
    fn test_parse_vertical_split() {
        // Two panes side by side
        let layout = TmuxLayout::parse("89x24,0,0{44x24,0,0,1,44x24,45,0,2}").unwrap();
        match &layout.root {
            LayoutNode::VerticalSplit {
                width,
                height,
                children,
                ..
            } => {
                assert_eq!(*width, 89);
                assert_eq!(*height, 24);
                assert_eq!(children.len(), 2);

                // Check first child
                match &children[0] {
                    LayoutNode::Pane { id, width, .. } => {
                        assert_eq!(*id, 1);
                        assert_eq!(*width, 44);
                    }
                    _ => panic!("Expected pane"),
                }

                // Check second child
                match &children[1] {
                    LayoutNode::Pane { id, x, .. } => {
                        assert_eq!(*id, 2);
                        assert_eq!(*x, 45);
                    }
                    _ => panic!("Expected pane"),
                }
            }
            _ => panic!("Expected vertical split"),
        }
    }

    #[test]
    fn test_parse_horizontal_split() {
        // Two panes stacked
        let layout = TmuxLayout::parse("89x24,0,0[89x12,0,0,1,89x11,0,13,2]").unwrap();
        match &layout.root {
            LayoutNode::HorizontalSplit {
                width,
                height,
                children,
                ..
            } => {
                assert_eq!(*width, 89);
                assert_eq!(*height, 24);
                assert_eq!(children.len(), 2);
            }
            _ => panic!("Expected horizontal split"),
        }
    }

    #[test]
    fn test_parse_with_checksum() {
        // tmux often sends a checksum prefix like "f865,"
        let layout = TmuxLayout::parse("f865,89x24,0,0,1").unwrap();
        match layout.root {
            LayoutNode::Pane { id, .. } => {
                assert_eq!(id, 1);
            }
            _ => panic!("Expected pane"),
        }
    }

    #[test]
    fn test_pane_ids() {
        let layout = TmuxLayout::parse("89x24,0,0{44x24,0,0,1,44x24,45,0,2}").unwrap();
        let ids = layout.pane_ids();
        assert_eq!(ids, vec![1, 2]);
    }

    #[test]
    fn test_nested_splits() {
        // Vertical split with horizontal split inside
        let layout =
            TmuxLayout::parse("89x24,0,0{44x24,0,0[44x12,0,0,1,44x11,0,13,2],44x24,45,0,3}")
                .unwrap();
        match &layout.root {
            LayoutNode::VerticalSplit { children, .. } => {
                assert_eq!(children.len(), 2);

                // First child should be horizontal split
                match &children[0] {
                    LayoutNode::HorizontalSplit { children, .. } => {
                        assert_eq!(children.len(), 2);
                    }
                    _ => panic!("Expected horizontal split"),
                }

                // Second child should be a pane
                match &children[1] {
                    LayoutNode::Pane { id, .. } => {
                        assert_eq!(*id, 3);
                    }
                    _ => panic!("Expected pane"),
                }
            }
            _ => panic!("Expected vertical split"),
        }

        let ids = layout.pane_ids();
        assert_eq!(ids, vec![1, 2, 3]);
    }

    /// PT-001: unbounded recursion in TmuxLayout::parse stack-overflowed with
    /// SIGABRT (uncatchable) on deeply nested layout strings.
    #[test]
    fn pt001_deep_layout_returns_none_instead_of_abort() {
        let n = 200_000;
        let deep = format!("{}1x1,0,0,1{}", "1x1,0,0[".repeat(n), "]".repeat(n));
        let started = std::time::Instant::now();
        assert!(TmuxLayout::parse(&deep).is_none());
        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(1000),
            "must refuse over-deep layout quickly, took {elapsed:?}"
        );
    }

    /// PT-001: a tree at a sane depth still parses, and the capped Debug and
    /// the iterative Drop handle it without deep recursion.
    #[test]
    fn pt001_sane_depth_still_parses_and_debug_drop_are_safe() {
        let n = MAX_LAYOUT_DEPTH - 1;
        let deep = format!("{}1x1,0,0,1{}", "1x1,0,0[".repeat(n), "]".repeat(n));
        let layout = TmuxLayout::parse(&deep).unwrap();
        assert_eq!(layout.pane_ids(), vec![1]);
        let rendered = format!("{layout:?}");
        assert!(rendered.contains("HorizontalSplit"));
        assert!(
            rendered.contains("..."),
            "Debug elides past DEBUG_MAX_DEPTH instead of recursing unboundedly: {rendered}"
        );
        drop(layout); // exercises the iterative Drop
    }

    /// PT-032: tmux rejects content after the last cell; so do we now.
    #[test]
    fn pt032_trailing_garbage_rejected() {
        assert!(TmuxLayout::parse("80x24,0,0,0,extra").is_none());
    }

    /// PT-032: a checksum-carrying dump from real tmux 3.5a (round-1
    /// evidence) parses, and our port reproduces tmux's checksum algorithm.
    #[test]
    fn pt032_real_tmux_checksum_parses() {
        let layout = TmuxLayout::parse("8205,80x24,0,0{40x24,0,0,0,39x24,41,0,1}").unwrap();
        assert_eq!(layout.pane_ids(), vec![0, 1]);
        assert_eq!(
            layout_checksum("80x24,0,0{40x24,0,0,0,39x24,41,0,1}"),
            "8205"
        );
    }

    /// PT-032: wrong checksums must not crash or misparse. The parser warns
    /// and accepts (rather than rejecting like tmux) because the par-mux
    /// daemon emits `0000` placeholder checksums by design.
    #[test]
    fn pt032_wrong_checksum_accepted_and_logged() {
        assert!(TmuxLayout::parse("0000,80x24,0,0{40x24,0,0,1,39x24,41,0,2}").is_some());
        assert!(TmuxLayout::parse("ffff,80x24,0,0,0").is_some());
        assert!(TmuxLayout::parse("f865,89x24,0,0,1").is_some());
    }
}
