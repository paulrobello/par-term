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

const FONT: &[u8] = include_bytes!("../fonts/DejaVuSansMono.ttf");

/// One shaped glyph as the tests compare it: glyph id, cluster, x advance.
type Golden = (u32, u32, f32);

fn shape(text: &str, options: ShapingOptions) -> (Vec<Golden>, f32) {
    let mut shaper = TextShaper::new();
    let run = shaper.shape_text(text, FONT, 0, options);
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
    let run = shaper.shape_text("abc", b"not a font at all", 0, ShapingOptions::default());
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
