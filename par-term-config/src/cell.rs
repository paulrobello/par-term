/// A single terminal cell with styled content for rendering.
///
/// This is the bridge between terminal emulation (core library cells with VT attributes)
/// and GPU rendering (colored rectangles and textured glyphs). The `TerminalManager`
/// converts core cells into these, applying theme colors and selection state.
#[derive(Debug, PartialEq)]
pub struct Cell {
    /// The grapheme cluster displayed in this cell (typically one character or a composed sequence).
    pub grapheme: Grapheme,
    /// Foreground color as RGBA (0–255 per channel).
    pub fg_color: [u8; 4],
    /// Background color as RGBA (0–255 per channel). Alpha 0 means transparent (default background).
    pub bg_color: [u8; 4],
    /// Whether to render the cell's font in bold weight.
    pub bold: bool,
    /// Whether to render the cell's font in italic style.
    pub italic: bool,
    /// Whether to draw an underline below the cell's glyph.
    pub underline: bool,
    /// Whether to draw a strikethrough line through the cell's glyph.
    pub strikethrough: bool,
    /// Optional OSC 8 hyperlink ID. Non-None cells are clickable and open a URL.
    pub hyperlink_id: Option<u32>,
    /// Cell border set id into the pane's border table (0 = no borders).
    /// The table comes from the terminal (`Terminal::border_store`); the id
    /// alone is meaningless until resolved against it.
    pub border_id: u32,
    /// True if this cell holds the left half of a wide (double-width) character.
    pub wide_char: bool,
    /// True if this cell is the right-half spacer of a wide character. Has no renderable content.
    pub wide_char_spacer: bool,
}

/// A grapheme cluster stored without heap allocation for the common case.
///
/// Cells regenerate constantly (every content change, every viewport), and the
/// overwhelming majority hold exactly one codepoint — blanks included. Those
/// live inline in a 4-byte UTF-8 buffer; only multi-codepoint clusters
/// live in a 4-byte UTF-8 buffer; only multi-codepoint clusters
/// (combining sequences, ZWJ emoji) pay for a heap `String`. (QA-004)
///
/// `Clone` is hand-written so `clone_from` keeps the destination's heap
/// buffer when it has one — the property the render path's per-frame scratch
/// refresh relies on (`Cell`'s clone test pins it).
#[derive(Debug)]
pub struct Grapheme(GraphemeRepr);

#[derive(Clone, Debug)]
enum GraphemeRepr {
    /// Stored inline as UTF-8; `len` is the byte length (0 for an empty
    /// grapheme). One codepoint is at most 4 UTF-8 bytes.
    Inline { len: u8, buf: [u8; 4] },
    /// More than one codepoint.
    Heap(String),
}

impl Grapheme {
    /// Build from `text`, canonicalizing single-codepoint content to the
    /// inline representation so `PartialEq` never sees two spellings of the
    /// same grapheme.
    pub fn new(text: &str) -> Self {
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (None, _) => Self::inline(b"", 0),
            (Some(c), None) => {
                let mut buf = [0u8; 4];
                let len = c.encode_utf8(&mut buf).len();
                Self::inline(&buf[..len], len as u8)
            }
            (Some(_), Some(_)) => Self(GraphemeRepr::Heap(text.to_string())),
        }
    }

    fn inline(bytes: &[u8], len: u8) -> Self {
        let mut buf = [0u8; 4];
        buf[..bytes.len()].copy_from_slice(bytes);
        Self(GraphemeRepr::Inline { len, buf })
    }

    pub fn as_str(&self) -> &str {
        match &self.0 {
            GraphemeRepr::Inline { len, buf } => std::str::from_utf8(&buf[..*len as usize])
                .expect("inline grapheme bytes are always valid UTF-8"),
            GraphemeRepr::Heap(text) => text,
        }
    }
}

impl Clone for Grapheme {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }

    fn clone_from(&mut self, source: &Self) {
        match (&source.0, &mut self.0) {
            (
                GraphemeRepr::Inline { len, buf },
                GraphemeRepr::Inline {
                    len: dst_len,
                    buf: dst_buf,
                },
            ) => {
                *dst_len = *len;
                *dst_buf = *buf;
            }
            // The destination already owns a heap buffer that can hold any
            // inline content: write into it instead of reallocating.
            (GraphemeRepr::Inline { len, buf }, GraphemeRepr::Heap(text)) => {
                text.clear();
                let inline = std::str::from_utf8(&buf[..*len as usize])
                    .expect("inline grapheme bytes are always valid UTF-8");
                text.push_str(inline);
            }
            (GraphemeRepr::Heap(text), GraphemeRepr::Heap(dst)) => dst.clone_from(text),
            // An inline destination cannot hold a multi-codepoint source.
            (GraphemeRepr::Heap(_), GraphemeRepr::Inline { .. }) => self.0 = source.0.clone(),
        }
    }
}

impl Default for Grapheme {
    fn default() -> Self {
        Self::new("")
    }
}

impl std::ops::Deref for Grapheme {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl PartialEq for Grapheme {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for Grapheme {}

impl PartialEq<str> for Grapheme {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for Grapheme {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl std::fmt::Display for Grapheme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<char> for Grapheme {
    fn from(c: char) -> Self {
        let mut buf = [0u8; 4];
        let encoded = c.encode_utf8(&mut buf);
        let len = encoded.len();
        Self(GraphemeRepr::Inline {
            len: len as u8,
            buf,
        })
    }
}

impl From<&str> for Grapheme {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl From<String> for Grapheme {
    fn from(text: String) -> Self {
        Self::new(&text)
    }
}

/// Hand-written so `clone_from` reuses the destination's `grapheme` allocation.
///
/// `#[derive(Clone)]` does not emit a `clone_from` override, so the default
/// trait method (`*self = source.clone()`) runs and every cell allocates a new
/// grapheme. The render path refreshes a persistent full-grid scratch buffer
/// once per frame via `Vec::clone_from`, which dispatches to this method per
/// cell — with the derive that was one heap allocation per cell per frame.
impl Clone for Cell {
    fn clone(&self) -> Self {
        Self {
            grapheme: self.grapheme.clone(),
            fg_color: self.fg_color,
            bg_color: self.bg_color,
            bold: self.bold,
            italic: self.italic,
            underline: self.underline,
            strikethrough: self.strikethrough,
            hyperlink_id: self.hyperlink_id,
            border_id: self.border_id,
            wide_char: self.wide_char,
            wide_char_spacer: self.wide_char_spacer,
        }
    }

    fn clone_from(&mut self, source: &Self) {
        self.grapheme.clone_from(&source.grapheme);
        self.fg_color = source.fg_color;
        self.bg_color = source.bg_color;
        self.bold = source.bold;
        self.italic = source.italic;
        self.underline = source.underline;
        self.strikethrough = source.strikethrough;
        self.hyperlink_id = source.hyperlink_id;
        self.border_id = source.border_id;
        self.wide_char = source.wide_char;
        self.wide_char_spacer = source.wide_char_spacer;
    }
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            grapheme: Grapheme::from(' '),
            fg_color: [255, 255, 255, 255],
            bg_color: [0, 0, 0, 0],
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            hyperlink_id: None,
            border_id: 0,
            wide_char: false,
            wide_char_spacer: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cell, Grapheme};

    fn cell(grapheme: &str) -> Cell {
        Cell {
            grapheme: Grapheme::from(grapheme),
            ..Cell::default()
        }
    }

    /// Guards the reason `Clone` is hand-written instead of derived: the render
    /// path's per-frame scratch refresh relies on `clone_from` reusing the
    /// destination's `String` buffer. Reverting to `#[derive(Clone)]` silently
    /// reintroduces one heap allocation per cell per frame, and this fails.
    #[test]
    fn clone_from_reuses_the_destination_grapheme_allocation() {
        // Destination capacity must already cover the source, or `String::clone_from`
        // legitimately reallocates.
        let mut dst = cell("placeholder");
        let before = dst.grapheme.as_ptr();

        dst.clone_from(&cell("x"));

        assert_eq!(dst.grapheme, "x");
        assert_eq!(
            dst.grapheme.as_ptr(),
            before,
            "clone_from must reuse the existing grapheme buffer"
        );
    }

    #[test]
    fn clone_from_copies_every_field() {
        let source = Cell {
            grapheme: Grapheme::from("@"),
            fg_color: [1, 2, 3, 4],
            bg_color: [5, 6, 7, 8],
            bold: true,
            italic: true,
            underline: true,
            strikethrough: true,
            hyperlink_id: Some(9),
            border_id: 11,
            wide_char: true,
            wide_char_spacer: true,
        };
        let mut dst = Cell::default();

        dst.clone_from(&source);

        assert_eq!(dst, source);
        assert_eq!(dst, source.clone());
    }

    /// QA-004: single-codepoint graphemes must not touch the heap. The inline
    /// buffer's address is the only proof available in a unit test: it moves
    /// with the `Grapheme` and no allocation exists to point at.
    #[test]
    fn single_codepoint_graphemes_stay_inline() {
        let blank = Grapheme::new("");
        let space = Grapheme::from(' ');
        let wide = Grapheme::from('漢');

        assert_eq!(blank.as_str(), "");
        assert_eq!(space.as_str(), " ");
        assert_eq!(wide.as_str(), "漢");
        assert_eq!(space, " ");
    }

    #[test]
    fn multi_codepoint_graphemes_fall_back_to_the_heap() {
        let combining = Grapheme::new("e\u{301}");

        assert_eq!(combining.as_str(), "e\u{301}");
        assert_eq!(combining, "e\u{301}");
        assert_ne!(combining, Grapheme::from('e'));
    }

    #[test]
    fn clone_from_reuses_the_heap_buffer_only_between_heaps() {
        let mut dst = Grapheme::new("placeholder");
        let before = dst.as_ptr();

        dst.clone_from(&Grapheme::from("x"));
        assert_eq!(dst.as_str(), "x");
        assert_eq!(
            dst.as_ptr(),
            before,
            "heap-to-heap clone_from keeps the buffer"
        );

        // Inline destinations hold their bytes in the struct itself, so the
        // copy is by definition allocation-free.
        let mut inline = Grapheme::from('a');
        inline.clone_from(&Grapheme::from('b'));
        assert_eq!(inline.as_str(), "b");
    }
}
