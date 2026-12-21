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

        // PT-019: swash only checks the sfnt version tag, so any >=4-byte blob
        // starting with `true`/`OTTO`/0x00010000 used to load and then shape
        // to zero glyphs with no diagnostic. Require the mandatory tables and
        // a sane unitsPerEm before treating the bytes as a usable font.
        if !sfnt_face_has_required_tables(shared.as_ref().as_ref(), face_index) {
            log::warn!(
                "Rejecting font data ({} bytes, face {}): missing or unreadable \
                 required sfnt tables or invalid unitsPerEm",
                shared.as_ref().as_ref().len(),
                face_index
            );
            return None;
        }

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
/// Minimum structure an sfnt face needs to be treated as a usable font
/// (PT-019). Cheap structural checks only: the face's table directory must
/// fit in the buffer with a bounded table count, the mandatory tables (head,
/// maxp, hhea, hmtx, cmap, plus `glyf`+`loca` for TrueType or `CFF ` for
/// CFF-flavoured outlines) must be present with readable in-buffer extents,
/// and `head.unitsPerEm` must be in 16..=16384 (the OpenType legal range).
/// This is not a font validator — it only refuses blobs an sfnt magic makes
/// look like fonts.
fn sfnt_face_has_required_tables(data: &[u8], face_index: usize) -> bool {
    fn inner(data: &[u8], face_index: usize) -> Option<bool> {
        fn u16_at(d: &[u8], off: usize) -> Option<u16> {
            let b = d.get(off..off.checked_add(2)?)?;
            Some(u16::from_be_bytes([b[0], b[1]]))
        }
        fn u32_at(d: &[u8], off: usize) -> Option<u32> {
            let b = d.get(off..off.checked_add(4)?)?;
            Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        }
        fn table_extent(d: &[u8], rec: usize) -> Option<(usize, usize)> {
            let off = u32_at(d, rec + 8)? as usize;
            let len = u32_at(d, rec + 12)? as usize;
            let end = off.checked_add(len)?;
            if end > d.len() {
                return None;
            }
            Some((off, len))
        }

        // A TTC wraps several table directories; `face_index` selects one.
        let dir_offset: usize = if data.get(0..4) == Some(b"ttcf".as_slice()) {
            let num_fonts = u32_at(data, 8)? as usize;
            if face_index >= num_fonts {
                return Some(false);
            }
            let off = 12usize.checked_add(4usize.checked_mul(face_index)?)?;
            u32_at(data, off)? as usize
        } else {
            0
        };
        if dir_offset.checked_add(12)? > data.len() {
            return Some(false);
        }

        let num_tables = u16_at(data, dir_offset.checked_add(4)?)? as usize;
        if num_tables == 0 || num_tables > 512 {
            return Some(false);
        }
        if dir_offset.checked_add(12)? + 16usize.checked_mul(num_tables)? > data.len() {
            return Some(false);
        }

        let mut found = std::collections::HashSet::new();
        for i in 0..num_tables {
            let rec = dir_offset + 12 + 16 * i;
            let mut tag = [0u8; 4];
            tag.copy_from_slice(data.get(rec..rec + 4)?);
            let is_required = tag == *b"head"
                || tag == *b"maxp"
                || tag == *b"hhea"
                || tag == *b"hmtx"
                || tag == *b"cmap"
                || tag == *b"glyf"
                || tag == *b"loca"
                || tag == *b"CFF ";
            if is_required && table_extent(data, rec).is_none() {
                return Some(false);
            }
            found.insert(tag);
        }

        const HEAD: [u8; 4] = *b"head";
        const MAXP: [u8; 4] = *b"maxp";
        const HHEA: [u8; 4] = *b"hhea";
        const HMTX: [u8; 4] = *b"hmtx";
        const CMAP: [u8; 4] = *b"cmap";
        const GLYF: [u8; 4] = *b"glyf";
        const LOCA: [u8; 4] = *b"loca";
        const CFF: [u8; 4] = *b"CFF ";
        for required in [HEAD, MAXP, HHEA, HMTX, CMAP] {
            if !found.contains(&required) {
                return Some(false);
            }
        }
        // Outlines: TrueType quad or CFF.
        if !(found.contains(&GLYF) && found.contains(&LOCA)) && !found.contains(&CFF) {
            return Some(false);
        }

        // head.unitsPerEm (u16 BE at head+18); head is at least 54 bytes.
        for i in 0..num_tables {
            let rec = dir_offset + 12 + 16 * i;
            if data.get(rec..rec + 4) == Some(b"head".as_slice()) {
                let (off, len) = table_extent(data, rec)?;
                if len < 54 {
                    return Some(false);
                }
                let upem = u16_at(data, off + 18)?;
                return Some((16..=16384).contains(&upem));
            }
        }
        None
    }
    inner(data, face_index) == Some(true)
}

#[cfg(test)]
mod pt019_tests {
    use super::*;

    /// PT-019: a 4-byte blob whose bytes happen to spell an sfnt version tag
    /// is not a font — it has no table directory at all.
    #[test]
    fn pt019_four_byte_sfnt_magic_blob_is_rejected() {
        for magic in ["true", "OTTO", "\u{0}\u{1}\u{0}\u{0}"] {
            let data = magic.as_bytes().to_vec();
            let font = FontData::new(data);
            assert!(font.is_none(), "{magic:?} blob was accepted as a font");
        }
    }

    /// PT-019: an sfnt file whose declared table directory runs past the end
    /// of the buffer is rejected.
    #[test]
    fn pt019_table_directory_beyond_buffer_is_rejected() {
        // 0x00010000 magic, numTables = 255 -> the 12 + 16*255-byte directory
        // cannot fit in 64 bytes.
        let mut data = vec![0u8; 64];
        data[0..4].copy_from_slice(&[0x00, 0x01, 0x00, 0x00]);
        data[4..6].copy_from_slice(&255u16.to_be_bytes());
        assert!(FontData::new(data).is_none());
    }

    /// PT-019: a truncation that leaves the table entries pointing past the
    /// end of the buffer is rejected.
    #[test]
    fn pt019_truncated_font_is_rejected() {
        let full = super::super::loader::load_embedded_font()
            .expect("embedded font parses")
            .bytes()
            .to_vec();
        assert!(full.len() > 300);
        let truncated = full[..300].to_vec();
        assert!(
            FontData::new(truncated).is_none(),
            "300-byte truncation of the embedded font was accepted"
        );
    }

    /// PT-019: an absurd unitsPerEm in head is rejected.
    #[test]
    fn pt019_invalid_units_per_em_is_rejected() {
        let mut data = super::super::loader::load_embedded_font()
            .expect("embedded font parses")
            .bytes()
            .to_vec();

        // Walk the table directory to find head and corrupt unitsPerEm.
        let num_tables = u16::from_be_bytes([data[4], data[5]]) as usize;
        for i in 0..num_tables {
            let rec = 12 + 16 * i;
            if data[rec..rec + 4] == *b"head" {
                let off = u32::from_be_bytes([
                    data[rec + 8],
                    data[rec + 9],
                    data[rec + 10],
                    data[rec + 11],
                ]) as usize;
                data[off + 18..off + 20].copy_from_slice(&3u16.to_be_bytes());
                assert!(FontData::new(data).is_none(), "unitsPerEm=3 was accepted");
                return;
            }
        }
        panic!("embedded font has no head table");
    }

    /// PT-019: the real embedded font still passes the structural gate.
    #[test]
    fn pt019_embedded_font_still_loads() {
        let font = super::super::loader::load_embedded_font().expect("embedded font parses");
        assert!(font.font_ref().charmap().map('m') != 0);
    }
}
