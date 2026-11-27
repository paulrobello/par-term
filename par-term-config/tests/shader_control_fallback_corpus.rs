//! Corpus test for QA-101: the hoisted GLSL fallback table
//! (`attached_control_fallback_literal`) must agree with the typed fallback
//! the settings side derives from a fully parsed control
//! (`fallback_value_for_control(parse_shader_controls(..))`) for every
//! control kind, including the malformed-quote case where the render side
//! previously silently accepted what the settings side warned about.

use par_term_config::{
    ShaderUniformValue, attached_control_fallback_literal, fallback_value_for_control,
    parse_shader_controls,
};

/// Format an `f32` with the GLSL float-literal rules (`0` becomes `0.0`).
fn glsl_float(value: f32) -> String {
    if value == 0.0 {
        return "0.0".to_string();
    }
    let mut literal = value.to_string();
    if !literal.contains('.') && !literal.contains('e') && !literal.contains('E') {
        literal.push_str(".0");
    }
    literal
}

/// Expand a one-component GLSL `vec2(a)` to its two-component broadcast form
/// so it can be compared with the typed `Vec2([a, a])` fallback.
fn expand_vec2_broadcast(literal: String) -> String {
    if let Some(inner) = literal
        .strip_prefix("vec2(")
        .and_then(|v| v.strip_suffix(')'))
    {
        if !inner.contains(',') {
            return format!("vec2({}, {})", inner, inner);
        }
    }
    literal
}

/// Render a typed fallback value the way the transpiler would spell it for a
/// uniform of type `uniform_type`.
fn typed_fallback_as_glsl(value: &ShaderUniformValue, uniform_type: &str) -> String {
    match value {
        ShaderUniformValue::Float(v) => glsl_float(*v),
        ShaderUniformValue::Int(v) => v.to_string(),
        ShaderUniformValue::Bool(v) => {
            if *v {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        ShaderUniformValue::Color(_) => {
            if uniform_type == "vec4" {
                "vec4(1.0)".to_string()
            } else {
                "vec3(1.0)".to_string()
            }
        }
        ShaderUniformValue::Vec2([x, y]) => format!("vec2({}, {})", glsl_float(*x), glsl_float(*y)),
    }
}

/// Every control kind, as the `(directive, uniform declaration, GLSL uniform
/// type)` triple the transpiler sees for an attached uniform.
const CORPUS: &[(&str, &str, &str)] = &[
    (
        "// control slider min=0.25 max=1 step=0.01",
        "uniform float uV;",
        "float",
    ),
    (
        "// control angle unit=radians",
        "uniform float uV;",
        "float",
    ),
    ("// control checkbox", "uniform bool uV;", "bool"),
    ("// control color", "uniform vec3 uV;", "vec3"),
    ("// control color alpha=true", "uniform vec4 uV;", "vec4"),
    (
        "// control int min=2 max=9 step=2",
        "uniform int uV;",
        "int",
    ),
    (
        "// control select options=\"Low,High\"",
        "uniform int uV;",
        "int",
    ),
    (
        "// control channel options=\"1,3\"",
        "uniform int uV;",
        "int",
    ),
    ("// control channel", "uniform int uV;", "int"),
    (
        "// control vec2 min=0.25 max=1 step=0.01",
        "uniform vec2 uV;",
        "vec2",
    ),
    ("// control point", "uniform vec2 uV;", "vec2"),
    (
        "// control range min=0.25 max=8 step=0.5",
        "uniform vec2 uV;",
        "vec2",
    ),
];

#[test]
fn hoisted_fallback_matches_typed_fallback_for_every_control_kind() {
    for (directive, declaration, uniform_type) in CORPUS {
        let source = format!("{directive}\n{declaration}\n");

        // The settings side: parse the control, take its typed fallback.
        let parsed = parse_shader_controls(&source);
        assert_eq!(
            parsed.controls.len(),
            1,
            "directive should parse: {directive}"
        );
        let typed = typed_fallback_as_glsl(
            &fallback_value_for_control(&parsed.controls[0]),
            uniform_type,
        );

        // The transpiler side: the hoisted GLSL literal for the same line,
        // with one-component vec2 broadcasts expanded to match the typed form.
        let literal = expand_vec2_broadcast(
            attached_control_fallback_literal(directive, uniform_type)
                .unwrap_or_else(|| panic!("directive should yield a literal: {directive}")),
        );

        assert_eq!(
            literal, typed,
            "fallback disagreement for {directive} (uniform {uniform_type})"
        );
    }
}

#[test]
fn hoisted_fallback_exposes_the_old_per_kind_literals() {
    // The exact literals the deleted render-side table produced.
    let cases = [
        (
            "// control slider min=0.25 max=1 step=0.01",
            "float",
            "0.25",
        ),
        ("// control angle", "float", "0.0"),
        ("// control checkbox", "bool", "false"),
        ("// control color", "vec3", "vec3(1.0)"),
        ("// control color", "vec4", "vec4(1.0)"),
        ("// control int min=2 max=9 step=2", "int", "2"),
        ("// control int min=5 max=9", "int", "5"),
        ("// control select options=\"Low,High\"", "int", "0"),
        ("// control channel options=\"1,3\"", "int", "1"),
        ("// control channel", "int", "0"),
        (
            "// control vec2 min=0.25 max=1 step=0.01",
            "vec2",
            "vec2(0.25)",
        ),
        ("// control point", "vec2", "vec2(0.5)"),
        (
            "// control range min=0.25 max=8 step=0.5",
            "vec2",
            "vec2(0.25, 8.0)",
        ),
    ];
    for (directive, uniform_type, expected) in cases {
        assert_eq!(
            attached_control_fallback_literal(directive, uniform_type),
            Some(expected.to_string()),
            "literal drift for {directive} ({uniform_type})"
        );
    }
}

#[test]
fn malformed_unterminated_quote_is_reported_and_fallback_still_computes() {
    // Case A: the malformed token is the field the literal depends on, so no
    // literal is trusted and the caller applies its per-type default — the
    // same GLSL output the old render-side table produced for this line.
    let directive = "// control select options=\"Low,High";
    let source = format!("{directive}\nuniform int uV;\n");

    // Shared tokenizer: the malformed token is reported, not swallowed.
    let rest = directive
        .trim()
        .strip_prefix("// control ")
        .expect("prefix");
    let (tokens, malformed) = par_term_config::tokenize_control_directive(rest);
    assert_eq!(malformed.len(), 1, "unterminated quote must be reported");
    assert!(tokens.contains(&"options=\"Low,High".to_string()));

    // The settings side warns; the transpiler side falls back to the default.
    let parsed = parse_shader_controls(&source);
    assert!(
        parsed
            .warnings
            .iter()
            .any(|warning| warning.message.contains("Malformed control token"))
    );
    assert_eq!(attached_control_fallback_literal(directive, "int"), None);

    // Case B: the malformed token is unrelated to the literal (a label), so
    // the literal still computes while the malformed token stays reported.
    let labelled = "// control slider min=0.25 max=1 step=0.01 label=\"Speed";
    let (_, label_malformed) = par_term_config::tokenize_control_directive(
        labelled.trim().strip_prefix("// control ").expect("prefix"),
    );
    assert_eq!(label_malformed.len(), 1);
    assert_eq!(
        attached_control_fallback_literal(labelled, "float"),
        Some("0.25".to_string())
    );
}
