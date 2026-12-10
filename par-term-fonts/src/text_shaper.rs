//! Text shaping module using harfrust
//!
//! This module provides text shaping capabilities for:
//! - Ligatures (fi, fl, ffi, ffl, etc.)
//! - Complex emoji sequences (flags, skin tones, ZWJ sequences)
//! - Complex scripts (Arabic, Devanagari, etc.)
//! - Bidirectional text (RTL languages)
//! - Kerning and contextual alternates
//!
//! # Architecture
//!
//! The text shaping pipeline:
//! 1. Grapheme cluster detection (unicode-segmentation)
//! 2. Script and direction detection (unicode-bidi)
//! 3. Font feature selection (based on script/language)
//! 4. Text shaping (harfrust)
//! 5. Glyph positioning and advances
//! 6. Result caching for performance
//!
//! # Usage
//!
//! ```ignore
//! let shaper = TextShaper::new();
//! let shaped = shaper.shape_text(
//!     "Hello 🇺🇸 world",
//!     &font,
//!     ShapingOptions::default()
//! );
//! ```

use crate::font_manager::SharedFontBytes;
use harfrust::{Buffer, Feature, Font, Language, Script, ShapeOptions, ShaperFont, shape};
use lru::LruCache;
use std::num::NonZeroUsize;
use std::str::FromStr;
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

/// A single shaped glyph with positioning information
#[derive(Debug, Clone, Copy)]
pub struct ShapedGlyph {
    /// Glyph ID from the font
    pub glyph_id: u32,

    /// Cluster index (which input character(s) this glyph represents)
    pub cluster: u32,

    /// Horizontal advance width in pixels
    pub x_advance: f32,

    /// Vertical advance (usually 0 for horizontal text)
    pub y_advance: f32,

    /// Horizontal offset from the current position
    pub x_offset: f32,

    /// Vertical offset from the baseline
    pub y_offset: f32,
}

/// Options for text shaping
#[derive(Debug, Clone)]
pub struct ShapingOptions {
    /// Enable standard ligatures (fi, fl, etc.)
    pub enable_ligatures: bool,

    /// Enable kerning adjustments
    pub enable_kerning: bool,

    /// Enable contextual alternates
    pub enable_contextual_alternates: bool,

    /// Script hint (e.g., "arab" for Arabic, "deva" for Devanagari)
    pub script: Option<String>,

    /// Language hint (e.g., "en" for English, "ar" for Arabic)
    pub language: Option<String>,

    /// Text direction (true = RTL, false = LTR)
    pub rtl: bool,
}

impl Default for ShapingOptions {
    fn default() -> Self {
        Self {
            enable_ligatures: true,
            enable_kerning: true,
            enable_contextual_alternates: true,
            script: None,
            language: None,
            rtl: false,
        }
    }
}

/// Result of shaping a text run
#[derive(Debug, Clone)]
pub struct ShapedRun {
    /// The input text that was shaped
    pub text: String,

    /// The shaped glyphs
    pub glyphs: Vec<ShapedGlyph>,

    /// Total advance width in pixels
    pub total_advance: f32,

    /// Grapheme cluster boundaries (indices into the text)
    pub cluster_boundaries: Vec<usize>,
}

/// Cache key for shaped text runs
#[derive(Debug, Clone, Hash, Eq, PartialEq)]
struct ShapeCacheKey {
    text: String,
    /// Which loaded font: differs for different fonts.
    font_index: usize,
    /// Which face of that font's data: differs for faces of one collection.
    face_index: usize,
    enable_ligatures: bool,
    enable_kerning: bool,
    script: Option<String>,
    language: Option<String>,
    rtl: bool,
}

/// The script to shape `text` with: the caller's four-letter hint when it is
/// a known ISO 15924 code, otherwise the script of the first character that
/// has one of its own. Digits, punctuation and spaces are `Common` or
/// `Inherited` and are skipped so that a run beginning with one still picks
/// up its letters' script.
///
/// A hint that is not a known code is ignored rather than passed through:
/// the shaper accepts any four letters as a script, and applies no OpenType
/// feature to one it does not recognise.
fn script_for(hint: Option<&str>, text: &str) -> Option<Script> {
    let hint_lower;
    let hint = match hint {
        Some(h) => {
            hint_lower = h.to_ascii_lowercase();
            unicode_script::Script::from_short_name(&hint_lower)
        }
        None => None,
    };
    let script = hint.or_else(|| {
        text.chars()
            .find_map(|ch| match unicode_script::Script::from(ch) {
                unicode_script::Script::Common | unicode_script::Script::Inherited => None,
                script => Some(script),
            })
    })?;
    Script::from_iso15924_tag(harfrust::Tag::new(&script.as_iso15924_tag().to_be_bytes()))
}

/// Text shaper using harfrust
pub struct TextShaper {
    /// LRU cache of shaped text runs
    shape_cache: LruCache<ShapeCacheKey, Arc<ShapedRun>>,
}

impl TextShaper {
    /// Create a new text shaper with default settings
    pub fn new() -> Self {
        Self::with_cache_size(1000)
    }

    /// Create a new text shaper with a specific cache size
    pub fn with_cache_size(max_cache_size: usize) -> Self {
        Self {
            shape_cache: LruCache::new(NonZeroUsize::new(max_cache_size).unwrap_or(
                NonZeroUsize::new(1000).expect("1000 is a valid NonZeroUsize fallback cache size"),
            )),
        }
    }

    /// Detect grapheme clusters in the input text
    ///
    /// This is crucial for:
    /// - Regional indicator pairs (flag emoji like 🇺🇸)
    /// - ZWJ sequences (emoji like 👨‍👩‍👧‍👦)
    /// - Combining characters (diacritics like é)
    /// - Emoji with skin tone modifiers (👋🏽)
    pub fn detect_grapheme_clusters<'a>(&self, text: &'a str) -> Vec<(usize, &'a str)> {
        text.grapheme_indices(true).collect()
    }

    /// Detect regional indicator pairs (flag emoji)
    ///
    /// Regional indicators are pairs of characters U+1F1E6-U+1F1FF
    /// that combine to form flag emoji (e.g., 🇺🇸 = U+1F1FA + U+1F1F8)
    pub fn is_regional_indicator_pair(&self, grapheme: &str) -> bool {
        let chars: Vec<char> = grapheme.chars().collect();
        if chars.len() == 2 {
            let is_ri = |c: char| {
                let code = c as u32;
                (0x1F1E6..=0x1F1FF).contains(&code)
            };
            is_ri(chars[0]) && is_ri(chars[1])
        } else {
            false
        }
    }

    /// Check if a grapheme contains a Zero Width Joiner (ZWJ)
    ///
    /// ZWJ sequences are used for complex emoji like family emoji (👨‍👩‍👧‍👦)
    pub fn contains_zwj(&self, grapheme: &str) -> bool {
        grapheme.contains('\u{200D}')
    }

    /// Shape a text run using harfrust
    ///
    /// This performs the actual text shaping, applying OpenType features
    /// like ligatures, kerning, and contextual alternates.
    ///
    /// # Arguments
    /// * `text` - The text to shape
    /// * `font_data` - The font data (TrueType/OpenType), shared bytes
    /// * `font_index` - Which loaded font `font_data` is. Identifies the
    ///   font in the shape cache, so it must differ for different fonts.
    /// * `face_index` - Which face of `font_data` to shape: 0 for a
    ///   single-face file, the face's position in the file for a font
    ///   collection (`.ttc`).
    /// * `options` - Shaping options
    ///
    /// # Returns
    /// A `ShapedRun` containing the shaped glyphs and metadata. When
    /// `face_index` names no face of `font_data`, the run has no glyphs.
    pub fn shape_text(
        &mut self,
        text: &str,
        font_data: SharedFontBytes,
        font_index: usize,
        face_index: usize,
        options: ShapingOptions,
    ) -> Arc<ShapedRun> {
        // Check cache first
        let cache_key = ShapeCacheKey {
            text: text.to_string(),
            font_index,
            face_index,
            enable_ligatures: options.enable_ligatures,
            enable_kerning: options.enable_kerning,
            script: options.script.clone(),
            language: options.language.clone(),
            rtl: options.rtl,
        };

        if let Some(cached) = self.shape_cache.get(&cache_key) {
            return Arc::clone(cached);
        }

        // Detect grapheme clusters
        let clusters = self.detect_grapheme_clusters(text);
        let cluster_boundaries: Vec<usize> = clusters.iter().map(|(idx, _)| *idx).collect();

        // The face named by `face_index`. A face that does not exist, or
        // bytes that are not a font, shape nothing. `Font` keeps the shared
        // bytes alive; the bytes are not copied.
        let font = u32::try_from(face_index)
            .ok()
            .and_then(|i| Font::new(Arc::clone(&font_data), i));
        let font = match font {
            Some(font) => font,
            None => {
                // No such face, or not a font: return an empty shaped run
                let run = Arc::new(ShapedRun {
                    text: text.to_string(),
                    glyphs: vec![],
                    total_advance: 0.0,
                    cluster_boundaries,
                });
                return run;
            }
        };

        // Create the shaping buffer and add text
        let mut buffer = Buffer::new();
        buffer.push_str(text);

        // Set direction
        buffer.set_direction(if options.rtl {
            harfrust::Direction::RightToLeft
        } else {
            harfrust::Direction::LeftToRight
        });

        // Set the script. harfrust applies no OpenType feature to a buffer
        // whose script is unset, so a missing hint is inferred from the
        // first character that carries one.
        buffer.set_script(script_for(options.script.as_deref(), text));

        // Set language hint if provided
        buffer.set_language(
            options
                .language
                .as_deref()
                .and_then(|lang_str| Language::from_str(lang_str).ok()),
        );

        // Build OpenType feature list based on options
        // Use Feature::from_str() which parses standard feature notation
        let mut features = Vec::new();

        // Standard ligatures (liga): fi, fl, ffi, ffl
        if options.enable_ligatures {
            if let Ok(feat) = Feature::from_str("liga") {
                features.push(feat);
            }
            // Contextual ligatures (clig) - often includes programming ligatures like ->, =>
            if let Ok(feat) = Feature::from_str("clig") {
                features.push(feat);
            }
            // Discretionary ligatures (dlig) - programming ligatures in many fonts
            if let Ok(feat) = Feature::from_str("dlig") {
                features.push(feat);
            }
        }

        // Kerning adjustments (kern)
        if options.enable_kerning
            && let Ok(feat) = Feature::from_str("kern")
        {
            features.push(feat);
        }

        // Contextual alternates (calt) - enables context-sensitive glyph substitution
        if options.enable_contextual_alternates
            && let Ok(feat) = Feature::from_str("calt")
        {
            features.push(feat);
        }

        // Glyph composition/decomposition (ccmp) - required for proper emoji and complex scripts
        if let Ok(feat) = Feature::from_str("ccmp") {
            features.push(feat);
        }

        // Localized forms (locl) - language-specific glyph variants
        if let Ok(feat) = Feature::from_str("locl") {
            features.push(feat);
        }

        // Shape the text with OpenType features. The scale is set to the
        // font's units per em so advances come out in font units.
        let shaper_font = ShaperFont::new(&font).with_scale(i32::from(font.units_per_em()));
        if shape(
            &shaper_font,
            &mut buffer,
            ShapeOptions::new().features(&features),
        )
        .is_err()
        {
            // Shaping failed: return an empty shaped run
            let run = Arc::new(ShapedRun {
                text: text.to_string(),
                glyphs: vec![],
                total_advance: 0.0,
                cluster_boundaries,
            });
            return run;
        }

        // Extract shaped glyphs
        let glyphs = self.extract_shaped_glyphs(&buffer);

        // Calculate total advance
        let total_advance = glyphs.iter().map(|g| g.x_advance).sum();

        // Create shaped run
        let shaped_run = Arc::new(ShapedRun {
            text: text.to_string(),
            glyphs,
            total_advance,
            cluster_boundaries,
        });

        // Cache the result (LRU eviction is automatic)
        self.shape_cache.put(cache_key, Arc::clone(&shaped_run));

        shaped_run
    }

    /// Extract shaped glyphs from the harfrust buffer
    fn extract_shaped_glyphs(&self, buffer: &Buffer) -> Vec<ShapedGlyph> {
        let glyph_infos = buffer.glyph_infos();
        let glyph_positions = buffer.glyph_positions();

        glyph_infos
            .iter()
            .zip(glyph_positions.iter())
            .map(|(info, pos)| ShapedGlyph {
                glyph_id: info.glyph_id,
                cluster: info.cluster,
                x_advance: pos.x_advance as f32,
                y_advance: pos.y_advance as f32,
                x_offset: pos.x_offset as f32,
                y_offset: pos.y_offset as f32,
            })
            .collect()
    }

    /// Clear the shape cache
    pub fn clear_cache(&mut self) {
        self.shape_cache.clear();
    }

    /// Get the current cache size
    pub fn cache_size(&self) -> usize {
        self.shape_cache.len()
    }
}

impl Default for TextShaper {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_grapheme_cluster_detection() {
        let shaper = TextShaper::new();

        // Test simple ASCII
        let clusters = shaper.detect_grapheme_clusters("hello");
        assert_eq!(clusters.len(), 5);

        // Test emoji with skin tone
        let clusters = shaper.detect_grapheme_clusters("👋🏽");
        assert_eq!(clusters.len(), 1); // Should be one grapheme

        // Test flag emoji
        let clusters = shaper.detect_grapheme_clusters("🇺🇸");
        assert_eq!(clusters.len(), 1); // Should be one grapheme
    }

    #[test]
    fn test_regional_indicator_detection() {
        let shaper = TextShaper::new();

        // US flag
        assert!(shaper.is_regional_indicator_pair("🇺🇸"));

        // Regular text
        assert!(!shaper.is_regional_indicator_pair("US"));

        // Single character
        assert!(!shaper.is_regional_indicator_pair("A"));
    }

    #[test]
    fn test_zwj_detection() {
        let shaper = TextShaper::new();

        // Family emoji (contains ZWJ)
        assert!(shaper.contains_zwj("👨‍👩‍👧‍👦"));

        // Regular emoji (no ZWJ)
        assert!(!shaper.contains_zwj("👋"));

        // Regular text (no ZWJ)
        assert!(!shaper.contains_zwj("hello"));
    }
}
