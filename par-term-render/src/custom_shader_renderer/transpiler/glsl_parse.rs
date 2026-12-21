//! GLSL source preprocessing and custom control uniform handling.
//!
//! This module handles:
//! - Shadertoy `fragCoord` Y-flip preprocessing
//! - Custom shader control (`// control ...`) uniform extraction and replacement
//! - Safe fallback generation for malformed or over-limit controls

/// Maximum bracket-nesting depth accepted in user GLSL.
///
/// naga's recursive-descent GLSL parser and WGSL writer recurse per nesting level and
/// overflow the thread stack past depth ~2200 in release builds (an uncatchable
/// SIGABRT); debug builds cost roughly an order of magnitude more stack per level.
/// 128 keeps every build profile far inside the stack budget while staying several
/// times deeper than any real shader.
pub(crate) const MAX_NESTING_DEPTH: usize = 128;

/// Reject GLSL whose `(`/`[`/`{` nesting exceeds [`MAX_NESTING_DEPTH`] before it
/// reaches naga's recursive parser (PT-005: depth ~2300 aborted the process).
///
/// Comments and string literals are skipped so their bracket characters do not count.
pub(crate) fn check_nesting_depth(source: &str) -> Result<(), String> {
    let bytes = source.as_bytes();
    let mut depth: usize = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(bytes.len());
            }
            b'(' | b'[' | b'{' => {
                depth += 1;
                if depth > MAX_NESTING_DEPTH {
                    return Err(format!(
                        "nesting too deep: shader exceeds the maximum of {MAX_NESTING_DEPTH} \
                         levels of (), [], {{}}"
                    ));
                }
            }
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }
    Ok(())
}

/// Strip a leading UTF-8 BOM, which every other GLSL toolchain treats as zero-width
/// (PT-045: naga reported it as `PreprocessorError(UnexpectedCharacter)`).
pub(crate) fn strip_utf8_bom(source: &str) -> &str {
    source.strip_prefix('\u{FEFF}').unwrap_or(source)
}

/// Remove `#version` directives from user source (PT-044: the wrapper already supplies
/// one, and a second directive anywhere but line 1 is a naga semantic error).
pub(crate) fn strip_version_directives(source: &str) -> String {
    if !source.contains("#version") {
        return source.to_string();
    }
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        if line.trim_start().starts_with("#version") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Replace every whole-word occurrence of `from` with `to`.
///
/// Whole-word only: renaming `fragCoord` must not touch `gl_FragCoord_st` or `st_fragCoord`.
fn replace_whole_word(source: &str, from: &str, to: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        let is_ident_start = (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_')
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'));
        if !is_ident_start {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        if &source[start..i] == from {
            out.push_str(&source[copied..start]);
            out.push_str(to);
            copied = i;
        }
    }
    out.push_str(&source[copied..]);
    out
}

/// Classify the two `mainImage` parameters: the `vec2` input carrying the coordinate
/// and the `out vec4` carrying the color. Names and order are free (Shadertoy allows
/// any spelling of the coordinate parameter), only the types and qualifiers matter.
///
/// Returns `(coordinate name, color name)`.
fn parse_main_image_params(params: &str) -> Result<(String, String), String> {
    let expected =
        "mainImage must take (out vec4 <color name>, in vec2 <coordinate name>)".to_string();
    let parts: Vec<&str> = params.split(',').map(str::trim).collect();
    if parts.len() != 2 {
        return Err(format!(
            "{expected}; found {} parameter(s) in '({params})'",
            parts.len()
        ));
    }

    let is_ident = |name: &str| {
        !name.is_empty()
            && name
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };

    let mut coord: Option<&str> = None;
    let mut color: Option<&str> = None;
    for part in &parts {
        let tokens: Vec<&str> = part.split_whitespace().collect();
        let has_out = tokens.contains(&"out");
        let has_inout = tokens.contains(&"inout");
        let Some(name) = tokens.last() else { continue };
        if tokens.contains(&"vec2") && !has_out && !has_inout {
            coord = Some(name);
        } else if tokens.contains(&"vec4") && has_out {
            color = Some(name);
        }
    }

    let (Some(coord), Some(color)) = (coord, color) else {
        return Err(format!(
            "{expected}; found '({params})' — the coordinate parameter must be a plain 'in \
             vec2' (no out/inout), the color parameter an 'out vec4'"
        ));
    };
    if !is_ident(coord) || !is_ident(color) || coord == color {
        return Err(format!("{expected}; found '({params})'"));
    }
    Ok((coord.to_string(), color.to_string()))
}

/// Pre-process GLSL for Shadertoy conventions **inside** `mainImage`, avoiding
/// cross-function `var<private>` writes that Metal is dropping.
///
/// Steps:
/// 1) Normalize the `mainImage` signature to `out vec4 _pt_color, in vec2 _fc_raw`:
///    both parameters are alpha-renamed wherever they appear, so any valid GLSL names
///    (not just `fragColor`/`fragCoord`) and either parameter order work (PT-017).
/// 2) Rename the GLSL builtin `gl_FragCoord` to a local `vec4` seeded from the same
///    coordinate, so naga does not emit its own `@builtin(position)` parameter and
///    break the WGSL post-processing patterns (PT-018). `.z`/`.w` are approximated
///    as 0.0/1.0; uses outside `mainImage` are not seeded.
/// 3) Inject at the start of `mainImage` a local `vec2 fragCoord` and set
///    `gl_FragCoord_st` to it so shaders that read the global also see it.
/// 4) Route `texture`/`textureLod` calls on `iChannel0`-`iChannel4` through wrapper helpers
///    that flip v, so y-up uvs sample images and terminal content upright (Shadertoy VFlip).
pub(crate) fn preprocess_glsl_for_shadertoy(glsl_source: &str) -> Result<String, String> {
    let mut source = rewrite_channel_sampling(glsl_source);

    if let Some(first_main_pos) = source.find("void mainImage") {
        // Locate parameter list boundaries.
        let (Some(rel_open), Some(rel_close)) = (
            source[first_main_pos..].find('('),
            source[first_main_pos..].find(')'),
        ) else {
            return Ok(source);
        };
        let paren_start = first_main_pos + rel_open + 1;
        let paren_end = first_main_pos + rel_close;
        let params = &source[paren_start..paren_end];
        let (coord_name, color_name) = parse_main_image_params(params)?;

        // Alpha-rename both parameters to the wrapper's convention before injecting
        // anything, so the injected text never collides with the user's names. Color
        // first: a pathological `_fc_raw` color name cannot clobber the coordinate
        // rename that follows.
        source = replace_whole_word(&source, &color_name, "_pt_color");
        if coord_name == "_pt_color" {
            return Err(format!(
                "mainImage parameter name '{coord_name}' collides with the transpiler's \
                 internal names; rename the parameter"
            ));
        }
        source = replace_whole_word(&source, &coord_name, "_fc_raw");

        let gl_frag_coord_renamed =
            replace_whole_word(&source, "gl_FragCoord", "_pt_gl_frag_coord");
        let uses_gl_frag_coord = gl_frag_coord_renamed != source;
        source = gl_frag_coord_renamed;

        // The renames above can shift byte offsets, so re-locate mainImage and rewrite
        // the parameter list to the order `main()` calls it with.
        let Some(main_pos) = source.find("void mainImage") else {
            return Ok(source);
        };
        let (Some(rel_open), Some(rel_close)) =
            (source[main_pos..].find('('), source[main_pos..].find(')'))
        else {
            return Ok(source);
        };
        source.replace_range(
            main_pos + rel_open + 1..main_pos + rel_close,
            "out vec4 _pt_color, in vec2 _fc_raw",
        );

        // Find the first '{' after the mainImage declaration to inject our prologue.
        if let Some(rel_brace) = source[main_pos..].find('{') {
            let inject_pos = main_pos + rel_brace + 1; // after '{'
            // `main()` already flipped the raw position, so `fragCoord` is y-up (Shadertoy).
            let mut inject =
                String::from("\n    vec2 fragCoord = _fc_raw;\n    gl_FragCoord_st = fragCoord;\n");
            if uses_gl_frag_coord {
                inject.push_str("    vec4 _pt_gl_frag_coord = vec4(fragCoord, 0.0, 1.0);\n");
            }
            source.insert_str(inject_pos, &inject);
        }
    }

    Ok(source)
}

/// Rewrite `texture(iChannelN, ...)` / `textureLod(iChannelN, ...)` (N = 0..=4) to the
/// v-flipping `_pt_texture_chN` / `_pt_textureLod_chN` helpers defined by the wrapper.
/// Any other use of a channel sampler is left as is and logged, because it would sample
/// upside down.
pub(crate) fn rewrite_channel_sampling(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    let mut copied = 0;
    while i < bytes.len() {
        let is_ident_start = (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_')
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'));
        if !is_ident_start {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        let func = &source[start..i];
        if func != "texture" && func != "textureLod" {
            continue;
        }
        let skip_ws = |mut k: usize| {
            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            k
        };
        let mut j = skip_ws(i);
        if j >= bytes.len() || bytes[j] != b'(' {
            continue;
        }
        j = skip_ws(j + 1);
        let Some(rest) = source.get(j..) else {
            continue;
        };
        if !rest.starts_with("iChannel") {
            continue;
        }
        let digit_pos = j + "iChannel".len();
        let Some(&digit) = bytes.get(digit_pos) else {
            continue;
        };
        if !(b'0'..=b'4').contains(&digit)
            || bytes
                .get(digit_pos + 1)
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            continue;
        }
        let k = skip_ws(digit_pos + 1);
        if bytes.get(k) != Some(&b',') {
            continue;
        }
        out.push_str(&source[copied..start]);
        out.push_str(&format!("_pt_{func}_ch{}(", digit as char));
        copied = k + 1;
        i = k + 1;
    }
    out.push_str(&source[copied..]);
    warn_unrewritten_channel_uses(&out);
    out
}

fn warn_unrewritten_channel_uses(source: &str) {
    for n in 0..=4 {
        let name = format!("iChannel{n}");
        let mut from = 0;
        while let Some(pos) = source[from..].find(&name) {
            let at = from + pos;
            from = at + name.len();
            let before_ok = at == 0
                || !source.as_bytes()[at - 1].is_ascii_alphanumeric()
                    && source.as_bytes()[at - 1] != b'_';
            let after_ok = source
                .as_bytes()
                .get(from)
                .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_');
            if before_ok && after_ok {
                log::warn!(
                    "custom shader uses {name} outside texture()/textureLod(); it is not v-flipped \
                     and will sample upside down relative to y-up fragCoord"
                );
                break;
            }
        }
    }
}

// ---- Custom control uniform types and helpers ----

#[derive(Debug, Clone, Copy)]
pub(crate) enum ActiveCustomControl {
    Float { index: usize },
    Bool { index: usize },
    Color { index: usize },
    Int { index: usize },
    Vec2 { index: usize },
}

pub(crate) fn active_custom_controls(
    controls: &[par_term_config::ShaderControl],
) -> std::collections::HashMap<String, ActiveCustomControl> {
    let mut float_index = 0usize;
    let mut bool_index = 0usize;
    let mut color_index = 0usize;
    let mut int_index = 0usize;
    let mut vec2_index = 0usize;
    let mut active_controls = std::collections::HashMap::new();

    for control in controls {
        match &control.kind {
            par_term_config::ShaderControlKind::Slider { .. }
            | par_term_config::ShaderControlKind::Angle { .. } => {
                active_controls.insert(
                    control.name.clone(),
                    ActiveCustomControl::Float { index: float_index },
                );
                float_index += 1;
            }
            par_term_config::ShaderControlKind::Checkbox { .. } => {
                active_controls.insert(
                    control.name.clone(),
                    ActiveCustomControl::Bool { index: bool_index },
                );
                bool_index += 1;
            }
            par_term_config::ShaderControlKind::Color { .. } => {
                active_controls.insert(
                    control.name.clone(),
                    ActiveCustomControl::Color { index: color_index },
                );
                color_index += 1;
            }
            par_term_config::ShaderControlKind::Int { .. }
            | par_term_config::ShaderControlKind::Select { .. }
            | par_term_config::ShaderControlKind::Channel { .. } => {
                active_controls.insert(
                    control.name.clone(),
                    ActiveCustomControl::Int { index: int_index },
                );
                int_index += 1;
            }
            par_term_config::ShaderControlKind::Vec2 { .. }
            | par_term_config::ShaderControlKind::Point { .. }
            | par_term_config::ShaderControlKind::Range { .. } => {
                active_controls.insert(
                    control.name.clone(),
                    ActiveCustomControl::Vec2 { index: vec2_index },
                );
                vec2_index += 1;
            }
        }
    }

    active_controls
}

pub(crate) fn active_custom_control_define(
    name: &str,
    ty: &str,
    control: ActiveCustomControl,
) -> Option<String> {
    match (control, ty) {
        (ActiveCustomControl::Float { index }, "float") => Some(format!(
            "#define {} iCustomFloatUniforms[{}].{}\n",
            name,
            index / 4,
            ["x", "y", "z", "w"][index % 4]
        )),
        (ActiveCustomControl::Bool { index }, "bool") => Some(format!(
            "#define {} (iCustomBoolUniforms[{}].{} != 0)\n",
            name,
            index / 4,
            ["x", "y", "z", "w"][index % 4]
        )),
        (ActiveCustomControl::Color { index }, "vec3") => Some(format!(
            "#define {name} iCustomColorUniforms[{index}].rgb\n"
        )),
        (ActiveCustomControl::Color { index }, "vec4") => {
            Some(format!("#define {name} iCustomColorUniforms[{index}]\n"))
        }
        (ActiveCustomControl::Int { index }, "int") => Some(format!(
            "#define {} iCustomIntUniforms[{}].{}\n",
            name,
            index / 4,
            ["x", "y", "z", "w"][index % 4]
        )),
        (ActiveCustomControl::Vec2 { index }, "vec2") => {
            Some(format!("#define {name} iCustomVec2Uniforms[{index}].xy\n"))
        }
        _ => None,
    }
}

pub(crate) fn parse_control_uniform_declaration(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim();
    if !trimmed.starts_with("uniform ") || !trimmed.ends_with(';') {
        return None;
    }

    let without_semicolon = trimmed.trim_end_matches(';').trim();
    let mut parts = without_semicolon.split_whitespace();
    let uniform = parts.next()?;
    let ty = parts.next()?;
    let name = parts.next()?;

    if uniform != "uniform" || parts.next().is_some() {
        return None;
    }

    Some((ty, name))
}

pub(crate) fn safe_fallback_define(comment_line: &str, ty: &str, name: &str) -> String {
    for token in malformed_control_tokens(comment_line) {
        log::warn!(
            "custom shader control directive has an unterminated quote in token `{token}`; \
             treating the directive as malformed"
        );
    }

    let fallback = par_term_config::attached_control_fallback_literal(comment_line, ty)
        .unwrap_or_else(|| fallback_default_for_type(ty).to_string());

    format!("#define {name} {fallback}\n")
}

/// Per-GLSL-type default used when the directive is too malformed to yield a
/// trusted fallback literal.
fn fallback_default_for_type(ty: &str) -> &'static str {
    match ty {
        "float" => "0.0",
        "bool" => "false",
        "int" => "0",
        "vec2" => "vec2(0.0)",
        "vec3" => "vec3(1.0)",
        "vec4" => "vec4(1.0)",
        _ => unreachable!("fallback requested only for supported custom control uniforms"),
    }
}

/// Tokens of a `// control` directive whose closing quote is missing, via the
/// shared tokenizer in `par-term-config`.
fn malformed_control_tokens(comment_line: &str) -> Vec<String> {
    let Some(rest) = comment_line.trim().strip_prefix("// control ") else {
        return Vec::new();
    };
    let (_tokens, malformed_tokens) = par_term_config::tokenize_control_directive(rest);
    malformed_tokens
}

pub(crate) fn attached_control_type(comment_line: &str) -> Option<&str> {
    comment_line
        .trim()
        .strip_prefix("// control ")?
        .split_whitespace()
        .next()
}

pub(crate) fn preprocess_custom_control_uniforms(source: &str) -> String {
    let parse_result = par_term_config::parse_shader_controls(source);
    let mut active_controls = active_custom_controls(&parse_result.controls);
    let lines: Vec<&str> = source.lines().collect();
    let mut strip_line_indices = std::collections::HashSet::new();
    let mut control_defines = String::new();
    let mut defined_names = std::collections::HashSet::new();

    for (index, line) in lines.iter().enumerate() {
        if !line.trim().starts_with("// control ") {
            continue;
        }

        let Some(next_line) = lines.get(index + 1) else {
            continue;
        };
        let Some((ty, name)) = parse_control_uniform_declaration(next_line) else {
            continue;
        };
        let control_type = attached_control_type(line);
        let should_strip = ty == "float"
            || ty == "bool"
            || ty == "int"
            || ty == "vec2"
            || (control_type == Some("color") && (ty == "vec3" || ty == "vec4"));
        if !should_strip {
            continue;
        }

        strip_line_indices.insert(index + 1);
        if !defined_names.insert(name.to_string()) {
            continue;
        }

        if let Some(define) = active_controls
            .remove(name)
            .and_then(|control| active_custom_control_define(name, ty, control))
        {
            control_defines.push_str(&define);
        } else {
            control_defines.push_str(&safe_fallback_define(line, ty, name));
        }
    }

    let mut output = String::new();
    output.push_str(&control_defines);

    for (index, line) in lines.iter().enumerate() {
        if !strip_line_indices.contains(&index) {
            output.push_str(line);
            output.push('\n');
        }
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pt005_nesting_depth_scanner_counts_brackets_and_skips_comments() {
        assert!(check_nesting_depth("void f() { if (a[0]) { b(); } }").is_ok());
        // Brackets inside comments and strings must not count.
        assert!(check_nesting_depth("// {{{{\nvoid f() {}\n/* ((( */").is_ok());
        assert!(check_nesting_depth("x = \"(((\";").is_ok());
        assert!(check_nesting_depth(&"(".repeat(MAX_NESTING_DEPTH)).is_ok());
        assert!(check_nesting_depth(&"(".repeat(MAX_NESTING_DEPTH + 1)).is_err());
    }

    #[test]
    fn pt017_preprocess_renames_params_whole_word_only() {
        let out = preprocess_glsl_for_shadertoy(
            "void mainImage(out vec4 fragColor, in vec2 fragCoord) { fragColor = vec4(fragCoord, 1.0); }",
        )
        .expect("canonical signature must preprocess");
        assert!(out.contains("in vec2 _fc_raw"), "{out}");
        assert!(out.contains("out vec4 _pt_color"), "{out}");
        assert!(out.contains("vec2 fragCoord = _fc_raw;"), "{out}");
        assert!(!out.contains("fragColor"), "{out}");
    }

    #[test]
    fn controlled_uniform_declarations_are_replaced_with_custom_block_macros() {
        let source = r#"
// control slider min=0 max=1 step=0.01
uniform float iGlow;
// control checkbox
uniform bool iEnabled;
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    fragColor = vec4(vec3(iGlow), iEnabled ? 1.0 : 0.0);
}
"#;

        let preprocessed = preprocess_custom_control_uniforms(source);

        assert!(!preprocessed.contains("uniform float iGlow;"));
        assert!(!preprocessed.contains("uniform bool iEnabled;"));
        assert!(preprocessed.contains("#define iGlow iCustomFloatUniforms[0].x"));
        assert!(preprocessed.contains("#define iEnabled (iCustomBoolUniforms[0].x != 0)"));
    }

    #[test]
    fn controlled_uniform_new_declarations_are_replaced_with_custom_macros() {
        let source = r#"
// control angle unit=radians
uniform float iAngle;
// control int min=1 max=9 step=2
uniform int iCount;
// control select options="Low,Medium,High"
uniform int iChoice;
// control channel options="1,3"
uniform int iChannel;
// control vec2 min=-1 max=1 step=0.1
uniform vec2 iOffset;
// control point
uniform vec2 iPoint;
// control range min=0 max=10 step=0.5
uniform vec2 iRange;
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    fragColor = vec4(iOffset + iPoint + iRange, float(iCount + iChoice + iChannel) + iAngle, 1.0);
}
"#;

        let preprocessed = preprocess_custom_control_uniforms(source);

        assert!(!preprocessed.contains("uniform float iAngle;"));
        assert!(!preprocessed.contains("uniform int iCount;"));
        assert!(!preprocessed.contains("uniform int iChoice;"));
        assert!(!preprocessed.contains("uniform int iChannel;"));
        assert!(!preprocessed.contains("uniform vec2 iOffset;"));
        assert!(!preprocessed.contains("uniform vec2 iPoint;"));
        assert!(!preprocessed.contains("uniform vec2 iRange;"));
        assert!(preprocessed.contains("#define iAngle iCustomFloatUniforms[0].x"));
        assert!(preprocessed.contains("#define iCount iCustomIntUniforms[0].x"));
        assert!(preprocessed.contains("#define iChoice iCustomIntUniforms[0].y"));
        assert!(preprocessed.contains("#define iChannel iCustomIntUniforms[0].z"));
        assert!(preprocessed.contains("#define iOffset iCustomVec2Uniforms[0].xy"));
        assert!(preprocessed.contains("#define iPoint iCustomVec2Uniforms[1].xy"));
        assert!(preprocessed.contains("#define iRange iCustomVec2Uniforms[2].xy"));
    }

    #[test]
    fn controlled_uniform_declarations_with_whitespace_are_stripped() {
        let source = r#"
// control slider min=0 max=1 step=0.01
uniform float iGlow ;
// control checkbox
uniform   bool   iEnabled   ;
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    fragColor = vec4(vec3(iGlow), iEnabled ? 1.0 : 0.0);
}
"#;

        let preprocessed = preprocess_custom_control_uniforms(source);

        assert!(!preprocessed.contains("uniform float iGlow ;"));
        assert!(!preprocessed.contains("uniform   bool   iEnabled   ;"));
        assert!(preprocessed.contains("#define iGlow iCustomFloatUniforms[0].x"));
        assert!(preprocessed.contains("#define iEnabled (iCustomBoolUniforms[0].x != 0)"));
    }

    #[test]
    fn controlled_uniform_color_declarations_are_replaced_with_color_macros() {
        let source = r#"
// control color label="Tint"
uniform vec3 iTint;
// control color alpha=true label="Overlay"
uniform vec4 iOverlay;
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    fragColor = vec4(iTint, 1.0) * iOverlay;
}
"#;

        let preprocessed = preprocess_custom_control_uniforms(source);

        assert!(!preprocessed.contains("uniform vec3 iTint;"));
        assert!(!preprocessed.contains("uniform vec4 iOverlay;"));
        assert!(preprocessed.contains("#define iTint iCustomColorUniforms[0].rgb"));
        assert!(preprocessed.contains("#define iOverlay iCustomColorUniforms[1]"));
    }

    #[test]
    fn controlled_uniforms_over_float_limit_are_replaced_with_safe_fallback() {
        let mut source = String::new();
        for index in 0..17 {
            source.push_str("// control slider min=0.25 max=1 step=0.01\n");
            source.push_str(&format!("uniform float iFloat{index};\n"));
        }
        source.push_str(
            "void mainImage(out vec4 fragColor, in vec2 fragCoord) { fragColor = vec4(iFloat16); }\n",
        );

        let preprocessed = preprocess_custom_control_uniforms(&source);

        assert!(preprocessed.contains("#define iFloat15 iCustomFloatUniforms[3].w"));
        assert!(preprocessed.contains("#define iFloat16 0.25"));
        assert!(!preprocessed.contains("uniform float iFloat16;"));
    }

    #[test]
    fn malformed_attached_controlled_uniform_is_replaced_with_safe_fallback() {
        let source = r#"
// control slider min=0 max=1
uniform float iGlow;
// control radio
uniform bool iEnabled;
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    fragColor = vec4(vec3(iGlow), iEnabled ? 1.0 : 0.0);
}
"#;

        let preprocessed = preprocess_custom_control_uniforms(source);

        assert!(preprocessed.contains("#define iGlow 0.0"));
        assert!(preprocessed.contains("#define iEnabled false"));
        assert!(!preprocessed.contains("uniform float iGlow;"));
        assert!(!preprocessed.contains("uniform bool iEnabled;"));
    }

    #[test]
    fn attached_control_fallbacks_parse_quoted_options_with_spaces() {
        assert_eq!(
            par_term_config::attached_control_fallback_literal(
                "// control select options=\"Low, Medium\"",
                "int"
            ),
            Some("0".to_string())
        );
        assert_eq!(
            par_term_config::attached_control_fallback_literal(
                "// control channel options=\"1, 3\"",
                "int"
            ),
            Some("1".to_string())
        );
    }

    #[test]
    fn malformed_and_over_limit_new_controls_use_safe_fallbacks() {
        let source = r#"
// control int min=5
uniform int iMalformedInt;
// control radio
uniform vec2 iUnsupportedVec2;
"#;
        let preprocessed = preprocess_custom_control_uniforms(source);

        assert!(preprocessed.contains("#define iMalformedInt 0"));
        assert!(preprocessed.contains("#define iUnsupportedVec2 vec2(0.0)"));
        assert!(!preprocessed.contains("uniform int iMalformedInt;"));
        assert!(!preprocessed.contains("uniform vec2 iUnsupportedVec2;"));

        let mut over_limit = String::new();
        for index in 0..16 {
            over_limit.push_str("// control vec2 min=-1 max=1 step=0.1\n");
            over_limit.push_str(&format!("uniform vec2 iVec{index};\n"));
        }
        over_limit.push_str("// control range min=2 max=8 step=1\n");
        over_limit.push_str("uniform vec2 iRange16;\n");
        over_limit.push_str("// control point\n");
        over_limit.push_str("uniform vec2 iPoint17;\n");
        let preprocessed = preprocess_custom_control_uniforms(&over_limit);
        assert!(preprocessed.contains("#define iVec15 iCustomVec2Uniforms[15].xy"));
        assert!(preprocessed.contains("#define iRange16 vec2(2.0, 8.0)"));
        assert!(preprocessed.contains("#define iPoint17 vec2(0.5)"));
        assert!(!preprocessed.contains("uniform vec2 iRange16;"));
        assert!(!preprocessed.contains("uniform vec2 iPoint17;"));
    }

    #[test]
    fn controlled_uniform_parser_warns_and_ignores_over_limit_controls() {
        let mut source = String::new();
        for index in 0..17 {
            source.push_str("// control checkbox\n");
            source.push_str(&format!("uniform bool iBool{index};\n"));
        }

        let result = par_term_config::parse_shader_controls(&source);

        assert_eq!(result.controls.len(), 16);
        assert!(
            result
                .controls
                .iter()
                .all(|control| control.name != "iBool16")
        );
        assert!(result.warnings.iter().any(|warning| {
            warning
                .message
                .contains("Only the first 16 checkbox controls")
        }));
    }

    #[test]
    fn transpiled_over_limit_controlled_uniform_color_controls_use_safe_fallback() {
        let mut source = String::new();
        for index in 0..16 {
            source.push_str("// control color\n");
            source.push_str(&format!("uniform vec3 iColor{index};\n"));
        }
        source.push_str("// control color\n");
        source.push_str("uniform vec4 iColor16;\n");
        source.push_str(
            "void mainImage(out vec4 fragColor, in vec2 fragCoord) { fragColor = iColor16; }\n",
        );

        let preprocessed = preprocess_custom_control_uniforms(&source);
        assert!(preprocessed.contains("#define iColor16 vec4(1.0)"));
        assert!(!preprocessed.contains("uniform vec4 iColor16;"));
    }

    #[test]
    fn transpiled_malformed_controlled_uniform_color_controls_use_safe_fallbacks() {
        let source = r#"
// control color alpha=true
uniform vec3 iBadRgb;
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    fragColor = vec4(iBadRgb, 1.0);
}
"#;

        let preprocessed = preprocess_custom_control_uniforms(source);
        assert!(preprocessed.contains("#define iBadRgb vec3(1.0)"));
        assert!(!preprocessed.contains("uniform vec3 iBadRgb;"));
    }
}
