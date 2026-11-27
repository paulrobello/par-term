//! GLSL fallback literals for attached `// control` uniforms.
//!
//! When a `// control` uniform cannot become an active control (over
//! capacity, malformed directive, or a kind/type mismatch), the transpiler
//! must still compile the shader, so the uniform becomes a `#define` to a
//! constant. This module is the single source of that constant: the same
//! fallback table serves the settings-side parser (the typed
//! `fallback_value_for_control`) and the render-side transpiler (a GLSL
//! literal string). Both consumers tokenize with the shared tokenizer, so
//! the settings UI and the compiled shader agree on what a directive means.

use super::parse_helpers::parse_key_values;

/// Format an `f32` as a GLSL float literal (`0.25` stays `0.25`, `0` becomes
/// `0.0`).
pub(crate) fn format_glsl_float_literal(value: f32) -> String {
    if value == 0.0 {
        return "0.0".to_string();
    }

    let mut literal = value.to_string();
    if !literal.contains('.') && !literal.contains('e') && !literal.contains('E') {
        literal.push_str(".0");
    }
    literal
}

/// GLSL literal standing in for an attached `// control` uniform that could
/// not become an active control, when the directive itself yields one.
///
/// This is the transpiler-side counterpart of the typed
/// `fallback_value_for_control`: it re-reads the raw directive line with the
/// shared tokenizer and applies the same per-kind rules (finite range checks
/// for slider-like kinds, quoted-CSV validation for select, in-range channel
/// numbers for channel). `None` means the directive is too malformed to
/// trust, and the caller should use its per-GLSL-type default instead.
pub fn attached_control_fallback_literal(
    comment_line: &str,
    uniform_type: &str,
) -> Option<String> {
    let rest = comment_line.trim().strip_prefix("// control ")?;
    let (tokens, _malformed_tokens) = super::tokenize_control_directive(rest);
    let control_type = tokens.first()?.as_str();
    let (key_values, _malformed_tokens) = parse_key_values(&tokens[1..]);

    match (control_type, uniform_type) {
        ("slider", "float") => {
            let min = key_values.get("min")?.parse::<f32>().ok()?;
            let max = key_values.get("max")?.parse::<f32>().ok()?;
            let step = key_values.get("step")?.parse::<f32>().ok()?;
            if min.is_finite() && max.is_finite() && step.is_finite() && max >= min && step > 0.0 {
                Some(format_glsl_float_literal(min))
            } else {
                None
            }
        }
        ("angle", "float") => Some("0.0".to_string()),
        ("checkbox", "bool") => Some("false".to_string()),
        ("color", "vec3") => Some("vec3(1.0)".to_string()),
        ("color", "vec4") => Some("vec4(1.0)".to_string()),
        ("int", "int") => {
            let min = key_values.get("min")?.parse::<i32>().ok()?;
            let max = key_values.get("max")?.parse::<i32>().ok()?;
            let step = key_values
                .get("step")
                .and_then(|value| value.parse::<i32>().ok())
                .unwrap_or(1);
            if max >= min && step > 0 {
                Some(min.to_string())
            } else {
                None
            }
        }
        ("select", "int") => valid_quoted_csv(key_values.get("options")?).then(|| "0".to_string()),
        ("channel", "int") => match key_values.get("options") {
            Some(options) => first_valid_channel_option(options).map(|channel| channel.to_string()),
            None => Some("0".to_string()),
        },
        ("vec2", "vec2") => vec2_fallback(&key_values, Vec2FallbackShape::Single),
        ("point", "vec2") => Some("vec2(0.5)".to_string()),
        ("range", "vec2") => vec2_fallback(&key_values, Vec2FallbackShape::MinMax),
        _ => None,
    }
}

/// Which components a vec2-kind fallback fills: vec2/point fill both
/// components the same way, range fills one component per range end.
#[derive(Copy, Clone)]
enum Vec2FallbackShape {
    Single,
    MinMax,
}

fn vec2_fallback(
    key_values: &std::collections::BTreeMap<String, String>,
    shape: Vec2FallbackShape,
) -> Option<String> {
    let min = key_values.get("min")?.parse::<f32>().ok()?;
    let max = key_values.get("max")?.parse::<f32>().ok()?;
    let step = key_values.get("step")?.parse::<f32>().ok()?;
    if !(min.is_finite() && max.is_finite() && step.is_finite() && max >= min && step > 0.0) {
        return None;
    }

    match shape {
        Vec2FallbackShape::Single => Some(format!("vec2({})", format_glsl_float_literal(min))),
        Vec2FallbackShape::MinMax => Some(format!(
            "vec2({}, {})",
            format_glsl_float_literal(min),
            format_glsl_float_literal(max)
        )),
    }
}

/// True when `value` is a quoted, comma-separated list with no empty labels.
fn valid_quoted_csv(value: &str) -> bool {
    let Some(quoted) = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
    else {
        return false;
    };

    let mut saw_option = false;
    for option in quoted.split(',').map(str::trim) {
        if option.is_empty() {
            return false;
        }
        saw_option = true;
    }
    saw_option
}

/// First channel number of a quoted CSV, when every entry is in `0..=4`.
fn first_valid_channel_option(value: &str) -> Option<i32> {
    let quoted = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))?;
    let mut first = None;
    for option in quoted.split(',').map(str::trim) {
        let channel = option.parse::<i32>().ok()?;
        if !(0..=4).contains(&channel) {
            return None;
        }
        first.get_or_insert(channel);
    }
    first
}
