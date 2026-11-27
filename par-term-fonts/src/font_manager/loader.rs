//! Font loading utilities for system and embedded fonts.

use anyhow::Result;
use fontdb::{Database, Family, Query};

use super::types::FontData;

/// Embedded DejaVu Sans Mono font (TTF format).
const EMBEDDED_FONT: &[u8] = include_bytes!("../../fonts/DejaVuSansMono.ttf");

/// Load the embedded DejaVu Sans Mono font.
///
/// This is used as the ultimate fallback when no system fonts are available.
///
/// # Errors
/// Returns an error if the embedded font data is invalid.
pub fn load_embedded_font() -> Result<FontData> {
    let data = EMBEDDED_FONT.to_vec();
    FontData::new(data).ok_or_else(|| anyhow::anyhow!("Failed to load embedded font"))
}

/// Load a font from the system font database.
///
/// # Arguments
/// * `db` - The font database to query
/// * `family_name` - Name of the font family to load
///
/// # Returns
/// `Some(FontData)` if the font was found and loaded successfully.
pub fn load_font_from_db(db: &mut Database, family_name: &str) -> Option<FontData> {
    load_font_from_db_with_style(db, family_name, None, None)
}

/// Load a font from the system font database with specific style.
///
/// # Arguments
/// * `db` - The font database to query
/// * `family_name` - Name of the font family to load
/// * `weight` - Optional font weight (default: NORMAL)
/// * `style` - Optional font style (default: Normal)
///
/// # Returns
/// `Some(FontData)` if the font was found and loaded successfully.
pub fn load_font_from_db_with_style(
    db: &mut Database,
    family_name: &str,
    weight: Option<fontdb::Weight>,
    style: Option<fontdb::Style>,
) -> Option<FontData> {
    // Query for the font family with optional weight and style
    let query = Query {
        families: &[Family::Name(family_name)],
        weight: weight.unwrap_or(fontdb::Weight::NORMAL),
        style: style.unwrap_or(fontdb::Style::Normal),
        ..Query::default()
    };

    let id = db.query(&query)?;

    // Load font data from the database
    // SAFETY: `make_shared_face_data` may hand back a memory map of the font file
    // rather than an owned buffer, so the returned bytes are only valid while that
    // file is not modified or truncated by another process. A valid `id` from
    // `query()` is necessary but is *not* the invariant that makes this call sound.
    // Unlike a copy, the mapping now stays alive through the returned `Arc` for as
    // long as the resulting `FontData` (or any clone of it) lives, so the exposure
    // window is the font's whole residency — the same hazard fontdb itself accepts
    // for `Source::SharedFile`, against root-owned system font files.
    let (data, face_index) = unsafe { db.make_shared_face_data(id)? };

    // Wrap the shared bytes without copying. fontdb shares one mapping per file
    // across all faces of a collection, so faces loaded from the same `.ttc`
    // (e.g. every CJK family in the fallback chain pointing at one Noto
    // collection) share a single mapping instead of each holding a full copy.
    // Copying into an owned `Vec` here used to make every loaded face keep the
    // entire file resident for the life of the process (~227 MB at startup).
    // Pass face_index for TTC (TrueType Collection) files where multiple fonts
    // share the same data but have different face indices.
    FontData::from_shared(data, face_index as usize)
}
