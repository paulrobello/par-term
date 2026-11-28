//! Font data types and structures for font management.

use std::sync::Arc;
use swash::FontRef;

/// Shared font byte storage.
///
/// Font files loaded from the system database are backed by a read-only memory
/// map of the file (fontdb's `Source::SharedFile` payload); the embedded
/// fallback font is a plain heap buffer. Because the `Arc` is per *file*, every
/// face of a font collection (`.ttc`) and every repeated load of the same
/// family shares a single mapping instead of each holding a full copy of the
/// bytes.
pub type SharedFontBytes = Arc<dyn AsRef<[u8]> + Send + Sync>;

/// Stores font data with lifetime management.
///
/// This struct shares the font bytes behind an `Arc` (a file-backed memory map
/// for system fonts) and provides a `FontRef` that can be used for glyph
/// lookups and rasterization. The `FontRef` is guaranteed to be valid for the
/// lifetime of this struct.
#[derive(Clone)]
pub struct FontData {
    /// Raw font data bytes (TTF/OTF), shared per source file
    pub data: SharedFontBytes,
    /// Which face of `data` this font is: 0 for a single-face file, the
    /// position in the file for a face of a font collection (`.ttc`). The
    /// bytes alone do not say, since every face of a collection shares them.
    face_index: usize,
    /// Swash font reference for glyph operations.
    ///
    /// Deliberately private. The `'static` lifetime is fabricated by the transmute
    /// in [`FontData::new_with_index`] and `FontRef` is `Copy`, so a public field
    /// would let any caller copy the reference out and keep dereferencing it after
    /// this `FontData` — and with it the `Arc` keeping the bytes alive — is dropped.
    /// [`FontData::font_ref`] hands it out re-bound to the borrow of `self`.
    font_ref: FontRef<'static>,
}

impl std::fmt::Debug for FontData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontData")
            .field("data_len", &self.bytes().len())
            .finish()
    }
}

impl FontData {
    /// Create a new FontData from bytes using face index 0.
    ///
    /// # Arguments
    /// * `data` - Raw font data bytes (TTF/OTF format)
    ///
    /// # Returns
    /// `Some(FontData)` if the font data is valid, `None` otherwise.
    pub fn new(data: Vec<u8>) -> Option<Self> {
        Self::new_with_index(data, 0)
    }

    /// Create a new FontData from bytes with a specific face index.
    ///
    /// This is needed for TrueType Collection (.ttc) files where multiple
    /// font faces share the same data but have different face indices.
    ///
    /// # Arguments
    /// * `data` - Raw font data bytes (TTF/OTF/TTC format)
    /// * `face_index` - Face index within the font data (0 for single-face fonts)
    ///
    /// # Returns
    /// `Some(FontData)` if the font data is valid, `None` otherwise.
    pub fn new_with_index(data: Vec<u8>, face_index: usize) -> Option<Self> {
        Self::from_shared(Arc::new(data), face_index)
    }

    /// Wrap already-shared font bytes.
    ///
    /// `shared` is typically fontdb's `Source::SharedFile` payload: an `Arc`
    /// around a read-only memory map of the font file that fontdb shares across
    /// every face of the same file. Wrapping it keeps the mapping alive for as
    /// long as this `FontData` (or any clone of it) lives, without copying the
    /// bytes.
    pub(crate) fn from_shared(shared: SharedFontBytes, face_index: usize) -> Option<Self> {
        // SAFETY: the bytes live in a buffer owned by `shared` — a heap buffer or
        // a memory-mapped file region — so the slice address stays valid however
        // this `FontData` is moved or cloned, and the buffer is only freed (or
        // unmapped) when the last `FontData` sharing the `Arc` drops. The
        // fabricated `'static` is never observable outside this module: `font_ref`
        // is private and `FontData::font_ref` re-binds it to a borrow of `self`,
        // so no caller can hold the reference past the owner's drop.
        let font_ref = unsafe {
            let bytes: &'static [u8] = std::mem::transmute(shared.as_ref().as_ref());
            FontRef::from_index(bytes, face_index)?
        };

        Some(FontData {
            data: shared,
            face_index,
            font_ref,
        })
    }

    /// Which face of [`FontData::bytes`] this font is: 0 for a single-face
    /// file, the position in the file for a face of a font collection.
    pub fn face_index(&self) -> usize {
        self.face_index
    }

    /// Borrow the raw font bytes.
    ///
    /// The slice aliases the buffer owned by `self.data` and stays valid for the
    /// lifetime of `self` (and of any clone sharing the same `Arc`).
    pub fn bytes(&self) -> &[u8] {
        self.data.as_ref().as_ref()
    }

    /// Borrow the swash font reference for glyph lookups and rasterization.
    ///
    /// The reference borrows `self`, so neither it nor a `FontRef` copied out of it
    /// can outlive the `FontData` that owns the underlying bytes.
    pub fn font_ref(&self) -> &FontRef<'_> {
        &self.font_ref
    }
}

/// Font mapping for a specific Unicode range.
///
/// This allows configuring specific fonts for certain character ranges,
/// such as CJK characters, emoji, or special symbols.
#[derive(Debug, Clone)]
pub struct UnicodeRangeFont {
    /// Start of Unicode range (inclusive)
    pub start: u32,
    /// End of Unicode range (inclusive)
    pub end: u32,
    /// Font data for this range
    pub font: FontData,
    /// Font index in the overall font list (used for caching)
    pub font_index: usize,
}

#[cfg(test)]
mod tests {
    /// SEC-017: `font_ref` is reachable only through the accessor, and the slice it
    /// exposes must point into the `Arc`-owned buffer rather than the caller's
    /// original `Vec` — otherwise the fabricated `'static` would be dangling the
    /// moment the argument to `new_with_index` is dropped.
    #[test]
    fn font_ref_borrows_the_arc_owned_bytes() {
        let font = super::super::loader::load_embedded_font().expect("embedded font parses");

        assert_eq!(
            font.bytes().as_ptr(),
            font.font_ref().data.as_ptr(),
            "font_ref must alias the Arc-owned buffer, not a temporary"
        );
    }

    /// Cloning shares the `Arc`, so a clone's `font_ref` stays valid after the
    /// original is dropped. This is the property the `'static` transmute relies on.
    #[test]
    fn clone_outlives_the_original() {
        let font = super::super::loader::load_embedded_font().expect("embedded font parses");
        let clone = font.clone();
        drop(font);

        assert_ne!(clone.font_ref().charmap().map('m'), 0);
    }
}
