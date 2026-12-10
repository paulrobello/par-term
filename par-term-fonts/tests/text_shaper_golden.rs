//! Golden shaping tests for `TextShaper`.
//!
//! The expected values were captured from the rustybuzz shaper this crate
//! used before moving to harfrust, so they pin the output across that move:
//! glyph ids, clusters, advances and the total advance must not change.
//!
//! DejaVu Sans Mono puts its `fi` and `fl` ligatures in the discretionary
//! (`dlig`) table, so the ligature cases prove the feature list is reaching
//! the shaper, and the "no ligatures" cases prove the option turns it off.

use par_term_fonts::{ShapingOptions, TextShaper};
use std::sync::Arc;

const FONT: &[u8] = include_bytes!("../fonts/DejaVuSansMono.ttf");

/// `shape_text` takes shared font bytes since the harfrust 0.16 move; the
/// test constants are `'static` slices, so wrap per call.
fn shared(b: &'static [u8]) -> par_term_fonts::font_manager::SharedFontBytes {
    Arc::new(b)
}

/// One shaped glyph as the tests compare it: glyph id, cluster, x advance.
type Golden = (u32, u32, f32);

fn shape(text: &str, options: ShapingOptions) -> (Vec<Golden>, f32) {
    let mut shaper = TextShaper::new();
    let run = shaper.shape_text(text, shared(FONT), 0, 0, options);
    (
        run.glyphs
            .iter()
            .map(|g| (g.glyph_id, g.cluster, g.x_advance))
            .collect(),
        run.total_advance,
    )
}

fn assert_eq_run(text: &str, options: ShapingOptions, expected: &[Golden], expected_advance: f32) {
    let (glyphs, advance) = shape(text, options);
    assert_eq!(glyphs, expected, "glyphs differ for {text:?}");
    assert!(
        (advance - expected_advance).abs() < 0.001,
        "total advance {advance} != {expected_advance} for {text:?}"
    );
}

#[test]
fn ligatures_are_applied_when_enabled() {
    // "office flow fluffy": 18 characters become 15 glyphs. 3042 is the fi
    // ligature and 3043 is the fl ligature.
    assert_eq_run(
        "office flow fluffy",
        ShapingOptions::default(),
        &[
            (82, 0, 1233.0),
            (73, 1, 1233.0),
            (3042, 2, 1233.0),
            (70, 4, 1233.0),
            (72, 5, 1233.0),
            (3, 6, 1233.0),
            (3043, 7, 1233.0),
            (82, 9, 1233.0),
            (90, 10, 1233.0),
            (3, 11, 1233.0),
            (3043, 12, 1233.0),
            (88, 14, 1233.0),
            (73, 15, 1233.0),
            (73, 16, 1233.0),
            (92, 17, 1233.0),
        ],
        18495.0,
    );
}

#[test]
fn ligatures_are_not_applied_when_disabled() {
    // The same text with ligatures off is 18 glyphs, one per character.
    assert_eq_run(
        "office flow fluffy",
        ShapingOptions {
            enable_ligatures: false,
            ..ShapingOptions::default()
        },
        &[
            (82, 0, 1233.0),
            (73, 1, 1233.0),
            (73, 2, 1233.0),
            (76, 3, 1233.0),
            (70, 4, 1233.0),
            (72, 5, 1233.0),
            (3, 6, 1233.0),
            (73, 7, 1233.0),
            (79, 8, 1233.0),
            (82, 9, 1233.0),
            (90, 10, 1233.0),
            (3, 11, 1233.0),
            (73, 12, 1233.0),
            (79, 13, 1233.0),
            (88, 14, 1233.0),
            (73, 15, 1233.0),
            (73, 16, 1233.0),
            (92, 17, 1233.0),
        ],
        22194.0,
    );
}

#[test]
fn ligature_glyph_ids_are_pinned() {
    // A run of only ligature pairs: each pair collapses to one glyph whose
    // cluster is the pair's first character.
    assert_eq_run(
        "fi fl ffi ffl",
        ShapingOptions::default(),
        &[
            (3042, 0, 1233.0),
            (3, 2, 1233.0),
            (3043, 3, 1233.0),
            (3, 5, 1233.0),
            (73, 6, 1233.0),
            (3042, 7, 1233.0),
            (3, 9, 1233.0),
            (73, 10, 1233.0),
            (3043, 11, 1233.0),
        ],
        11097.0,
    );
}

#[test]
fn accented_latin_glyph_ids_are_pinned() {
    // Precomposed accents map to single glyphs (177 is ï, 171 is é).
    assert_eq_run(
        " naïve café",
        ShapingOptions::default(),
        &[
            (3, 0, 1233.0),
            (81, 1, 1233.0),
            (68, 2, 1233.0),
            (177, 3, 1233.0),
            (89, 5, 1233.0),
            (72, 6, 1233.0),
            (3, 7, 1233.0),
            (70, 8, 1233.0),
            (68, 9, 1233.0),
            (73, 10, 1233.0),
            (171, 11, 1233.0),
        ],
        13563.0,
    );
}

#[test]
fn punctuation_and_operators_are_one_glyph_each() {
    // A monospace font has no contextual forms for these, so the shape is
    // one glyph per byte.
    let text = "-> => != <= === |> >>";
    let (glyphs, advance) = shape(text, ShapingOptions::default());
    assert_eq!(glyphs.len(), text.len());
    for (i, (glyph_id, cluster, x_advance)) in glyphs.iter().enumerate() {
        assert_eq!(*cluster as usize, i, "cluster of glyph {i}");
        assert_eq!(*x_advance, 1233.0, "advance of glyph {i}");
        assert_ne!(*glyph_id, 0, "glyph {i} must not be .notdef");
    }
    assert_eq!(advance, text.len() as f32 * 1233.0);
}

#[test]
fn empty_text_shapes_to_no_glyphs() {
    let (glyphs, advance) = shape("", ShapingOptions::default());
    assert!(glyphs.is_empty());
    assert_eq!(advance, 0.0);
}

#[test]
fn unparsable_font_data_shapes_to_no_glyphs() {
    let mut shaper = TextShaper::new();
    let run = shaper.shape_text(
        "abc",
        shared(b"not a font at all"),
        0,
        0,
        ShapingOptions::default(),
    );
    assert!(run.glyphs.is_empty());
    assert_eq!(run.total_advance, 0.0);
}

#[test]
fn a_script_hint_is_honoured_over_the_inferred_one() {
    // The hint "latn" matches what the text's first letter infers, so the
    // result equals the hint-less run.
    let hinted = ShapingOptions {
        script: Some("latn".to_string()),
        ..ShapingOptions::default()
    };
    let (with_hint, _) = shape("office", hinted);
    let (without_hint, _) = shape("office", ShapingOptions::default());
    assert_eq!(with_hint, without_hint);
}

#[test]
fn an_unknown_script_hint_falls_back_to_inference() {
    // "zzzz" is not an ISO 15924 script, so the letters' own script is used
    // and ligatures still form.
    let hinted = ShapingOptions {
        script: Some("zzzz".to_string()),
        ..ShapingOptions::default()
    };
    let (glyphs, _) = shape("fi fl", hinted);
    assert_eq!(
        glyphs.iter().map(|g| g.0).collect::<Vec<_>>(),
        vec![3042, 3, 3043]
    );
}

/// The repo font has one face, so face 0 is the only valid index for it.
/// The fourth argument of `shape_text` is the face index inside the font
/// data, and any other value names a face that does not exist.
#[test]
fn a_face_that_does_not_exist_shapes_nothing() {
    for face in [1usize, 5, usize::MAX] {
        let mut shaper = TextShaper::new();
        let run = shaper.shape_text("fi", shared(FONT), 0, face, ShapingOptions::default());
        assert!(
            run.glyphs.is_empty(),
            "face {face} does not exist in a single-face font, yet shaped {:?}",
            run.glyphs
        );
        assert_eq!(run.total_advance, 0.0, "advance for face {face}");
    }
}

#[test]
fn face_zero_still_shapes_the_single_face_font() {
    // The existing golden cases all pass 0; this states the pairing with
    // the test above explicitly.
    let (glyphs, _) = shape("fi", ShapingOptions::default());
    assert_eq!(glyphs.iter().map(|g| g.0).collect::<Vec<_>>(), vec![3042]);
}

/// The shape cache is keyed on the face as well as the text, so a run shaped
/// against one face is never returned for a request against another.
#[test]
fn the_cache_does_not_return_one_faces_run_for_another_face() {
    let mut shaper = TextShaper::new();
    let valid = shaper.shape_text("fi", shared(FONT), 0, 0, ShapingOptions::default());

    // Same text, same options, different face: must not be the cached run.
    let missing = shaper.shape_text("fi", shared(FONT), 0, 1, ShapingOptions::default());
    assert!(
        missing.glyphs.is_empty(),
        "the cached face 0 run was returned for face 1"
    );

    // And the cached face 0 run is still served correctly afterwards.
    let again = shaper.shape_text("fi", shared(FONT), 0, 0, ShapingOptions::default());
    assert!(Arc::ptr_eq(&valid, &again), "face 0 should stay cached");
}

/// Every single-face font is face 0, so the cache cannot be keyed on the
/// face alone: two different fonts would share one entry and the second
/// would be drawn with the first's glyphs. `font_index` is what tells
/// fonts apart, and this pins that it still does.
#[test]
fn two_fonts_with_the_same_face_number_do_not_share_a_cache_entry() {
    const OTHER: &[u8] = b"not a font, but a different font_index";
    let mut shaper = TextShaper::new();
    let options = ShapingOptions::default();

    let real = shaper.shape_text("fi", shared(FONT), 0, 0, options.clone());
    assert_eq!(real.glyphs.len(), 1);

    // A different font_index with the same face number: the second font
    // is not a font at all, so it must shape nothing rather than return
    // the first font's cached run.
    let other = shaper.shape_text("fi", shared(OTHER), 1, 0, options.clone());
    assert!(
        other.glyphs.is_empty(),
        "font 1 returned font 0's cached run"
    );

    // And the same face of the same font is still served from the cache.
    let again = shaper.shape_text("fi", shared(FONT), 0, 0, options);
    assert!(
        Arc::ptr_eq(&real, &again),
        "font 0 face 0 should stay cached"
    );
}

/// A real two-face collection, built by `scripts/build_two_face_ttc.py` from
/// the repo font and Hack Regular (both freely licensed; see the LICENSE
/// files beside the fonts). Its faces have different metrics, so shaping
/// the same text against each must give different results.
const COLLECTION: &[u8] = include_bytes!("../fonts/TwoFace.ttc");

#[test]
fn two_faces_of_one_collection_shape_differently() {
    let text = "WWWWW office fi";
    let options = ShapingOptions::default();
    let mut shaper = TextShaper::new();
    let face_zero = shaper.shape_text(text, shared(COLLECTION), 0, 0, options.clone());
    let face_one = shaper.shape_text(text, shared(COLLECTION), 0, 1, options.clone());

    assert!(
        !face_zero.glyphs.is_empty() && !face_one.glyphs.is_empty(),
        "both faces exist and shape the text: face 0 {} glyphs, face 1 {}",
        face_zero.glyphs.len(),
        face_one.glyphs.len()
    );
    assert_ne!(
        face_zero.total_advance, face_one.total_advance,
        "the two faces have different metrics, so the advances differ"
    );
    assert!(
        !Arc::ptr_eq(&face_zero, &face_one),
        "two faces must not share one cached run"
    );

    // Face 0 of the collection is the repo font, byte for byte, so it
    // shapes exactly as the standalone file does.
    let standalone = shaper.shape_text(text, shared(FONT), 1, 0, options);
    let ids = |run: &par_term_fonts::ShapedRun| {
        run.glyphs
            .iter()
            .map(|g| (g.glyph_id, g.cluster, g.x_advance))
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&face_zero), ids(&standalone));

    // A collection with two faces has no face 2.
    let missing = shaper.shape_text(text, shared(COLLECTION), 0, 2, ShapingOptions::default());
    assert!(missing.glyphs.is_empty(), "face 2 does not exist");
}
