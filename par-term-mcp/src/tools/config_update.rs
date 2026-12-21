//! Handler for the `config_update` MCP tool.
//!
//! Writes a JSON object of config key-value pairs to the IPC config-update
//! file for the main par-term app to pick up.

use crate::ipc::{config_update_path, write_json_atomic};
use serde_json::Value;

/// Config keys an agent may set through any `config_update` route (SEC-005,
/// SEC-017).
///
/// This is an explicit allowlist. The original implementations wrote caller
/// keys verbatim, which let an MCP client or the ACP harness persist
/// security-sensitive settings such as `scripts`, `plugins`, `triggers`,
/// `bypassPermissions`, `permissions`, or `automation`. Only cosmetic /
/// rendering keys are exposed here. The list mirrors the `config_update`
/// tool descriptor in `tools/mod.rs` and the GUI's
/// `apply_single_config_update` arms in `agent_config.rs`; all three
/// implementation sites share this one list.
pub const ALLOWED_CONFIG_KEYS: &[&str] = &[
    // Background shader
    "custom_shader",
    "custom_shader_enabled",
    "custom_shader_animation",
    "custom_shader_animation_speed",
    "custom_shader_brightness",
    "custom_shader_text_opacity",
    "custom_shader_full_content",
    // Cursor shader
    "cursor_shader",
    "cursor_shader_enabled",
    "cursor_shader_animation",
    "cursor_shader_animation_speed",
    "cursor_shader_glow_radius",
    "cursor_shader_glow_intensity",
    "cursor_shader_trail_duration",
    "cursor_shader_hides_cursor",
    // Window / font
    "window_opacity",
    "font_size",
];

/// Allowlisted keys whose value is a shader file path (SEC-003).
const SHADER_PATH_KEYS: &[&str] = &["custom_shader", "cursor_shader"];

/// What JSON shape an allowlisted config key accepts (PT-013).
#[derive(Clone, Copy, PartialEq)]
enum ValueKind {
    /// `true` / `false` only.
    Bool,
    /// Any finite JSON number.
    Number,
    /// Shader file path: string or null (`null` clears the shader).
    ShaderPath,
}

/// Expected [`ValueKind`] per allowlisted key.
fn expected_value_kind(key: &str) -> Option<ValueKind> {
    match key {
        "custom_shader" | "cursor_shader" => Some(ValueKind::ShaderPath),
        "custom_shader_enabled"
        | "custom_shader_animation"
        | "custom_shader_full_content"
        | "cursor_shader_enabled"
        | "cursor_shader_animation"
        | "cursor_shader_hides_cursor" => Some(ValueKind::Bool),
        "custom_shader_animation_speed"
        | "custom_shader_brightness"
        | "custom_shader_text_opacity"
        | "cursor_shader_animation_speed"
        | "cursor_shader_glow_radius"
        | "cursor_shader_glow_intensity"
        | "cursor_shader_trail_duration"
        | "window_opacity"
        | "font_size" => Some(ValueKind::Number),
        _ => None,
    }
}

/// Validate one queued value against the key's expected type (PT-013).
///
/// Values are queued to a file a running app consumes; a wrong-typed value
/// used to be reported as applied while the app then refused it silently.
fn validate_value(key: &str, value: &Value) -> Result<(), String> {
    let Some(kind) = expected_value_kind(key) else {
        return Err(format!(
            "no type known for key (allowed keys: {})",
            ALLOWED_CONFIG_KEYS.join(", ")
        ));
    };
    match (kind, value) {
        (ValueKind::Bool, Value::Bool(_)) => Ok(()),
        (ValueKind::Number, Value::Number(n)) => {
            let v = n.as_f64().unwrap_or(f64::NAN);
            if !v.is_finite() {
                return Err(format!("must be a finite number, got {n}"));
            }
            if key == "font_size" && v < 1.0 {
                return Err(format!("must be >= 1, got {v}"));
            }
            Ok(())
        }
        (ValueKind::ShaderPath, Value::String(_)) | (ValueKind::ShaderPath, Value::Null) => Ok(()),
        (expected, _) => Err(format!(
            "expected {}",
            match expected {
                ValueKind::Bool => "a boolean (true/false)",
                ValueKind::Number => "a number",
                ValueKind::ShaderPath => "a shader path string or null",
            }
        )),
    }
}

/// Execute the `config_update` tool.
pub fn handle_config_update(params: &Value) -> Value {
    let arguments = match params.get("arguments") {
        Some(args) => args,
        None => {
            return super::tool_error("Missing 'arguments' in tools/call params");
        }
    };

    let updates = match arguments.get("updates") {
        Some(u) if u.is_object() => u,
        Some(_) => {
            return super::tool_error("'updates' must be a JSON object");
        }
        None => {
            return super::tool_error("Missing 'updates' in tool arguments");
        }
    };

    let path = config_update_path();
    write_config_updates(updates, &path)
}

/// Write config updates to the specified path atomically.
///
/// Rejects keys outside the allowlist and shader paths outside the shaders
/// directory before any disk I/O, then delegates to [`write_json_atomic`].
/// Every failure is
/// returned as an MCP tool-error result, never a panic.
pub fn write_config_updates(updates: &Value, path: &std::path::Path) -> Value {
    // SEC-005: enforce an explicit key allowlist BEFORE any disk I/O. The
    // original implementation wrote caller-supplied keys verbatim, so any
    // local MCP client could flip security-sensitive settings like
    // `bypassPermissions` or `permissions`. Unknown keys (which includes all
    // security-sensitive ones) are rejected with the list of allowed keys.
    let updates_obj = match updates.as_object() {
        Some(o) => o,
        None => return super::tool_error("'updates' must be a JSON object"),
    };
    let rejected: Vec<&str> = updates_obj
        .keys()
        .filter(|k| !ALLOWED_CONFIG_KEYS.contains(&k.as_str()))
        .map(String::as_str)
        .collect();
    if !rejected.is_empty() {
        return super::tool_error(&format!(
            "Rejected unknown config key(s): [{}]. Allowed keys: [{}]",
            rejected.join(", "),
            ALLOWED_CONFIG_KEYS.join(", ")
        ));
    }

    // PT-013: a wrong-typed value (string for a bool, a negative font_size)
    // used to be queued and reported applied although the app refused it.
    // Validate every value against the key's expected type before any disk
    // I/O, naming the offending key and value.
    for (key, value) in updates_obj {
        if let Err(reason) = validate_value(key, value) {
            return super::tool_error(&format!(
                "Rejected invalid value for {key}: {reason} (got: {value})"
            ));
        }
    }

    // SEC-003: a shader path value is GPU code the renderer compiles every
    // frame, so it must name an existing file inside the shaders directory —
    // never e.g. a GLSL file the agent wrote to the auto-approved temp dir.
    // The app re-checks on apply (`agent_config.rs`); this gives the agent a
    // clear error instead of a reported success the app then refuses.
    for key in SHADER_PATH_KEYS {
        if let Some(name) = updates_obj.get(*key).and_then(Value::as_str)
            && let Err(e) = par_term_config::Config::validate_agent_shader_path(name)
        {
            return super::tool_error(&format!("Rejected {key}: {e}"));
        }
    }

    // Atomic, owner-only (0o600 on Unix) write: temp file, then rename.
    if let Err(e) = write_json_atomic(updates, path) {
        return super::tool_error(&format!("Failed to write config update: {e}"));
    }

    let keys: Vec<&str> = updates
        .as_object()
        .map(|obj| obj.keys().map(|k| k.as_str()).collect())
        .unwrap_or_default();

    eprintln!(
        "[mcp-server] config_update: wrote {} key(s) to {}",
        keys.len(),
        path.display()
    );

    serde_json::json!({
        "content": [{
            "type": "text",
            "text": format!(
                "Queued config update ({} key(s): {}) for par-term",
                keys.len(),
                keys.join(", ")
            )
        }]
    })
}

#[cfg(test)]
mod pt013_tests {
    use super::*;

    /// PT-013: a string value for a bool key is rejected naming the key,
    /// and nothing is written to disk.
    #[test]
    fn pt013_rejects_string_for_bool_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update.json");
        let updates = serde_json::json!({ "custom_shader_enabled": "yes" });
        let result = write_config_updates(&updates, &path);
        assert_eq!(result["isError"], true);
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("custom_shader_enabled"), "text was: {text}");
        assert!(!path.exists(), "rejection still wrote the file");
    }

    /// PT-013: a negative font_size is rejected naming the key.
    #[test]
    fn pt013_rejects_negative_font_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update.json");
        let updates = serde_json::json!({ "font_size": -1 });
        let result = write_config_updates(&updates, &path);
        assert_eq!(result["isError"], true);
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("font_size"), "text was: {text}");
        assert!(!path.exists(), "rejection still wrote the file");
    }

    /// PT-013: a non-finite number (1e400) never reaches the handler —
    /// serde_json rejects the frame at parse time, which is the boundary
    /// before this validator's is_finite defense.
    #[test]
    fn pt013_non_finite_number_is_rejected_at_parse() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update.json");
        let parsed = serde_json::from_str::<Value>(r#"{ "font_size": 1e400 }"#);
        assert!(
            parsed.is_err(),
            "serde_json accepted an out-of-range number"
        );
        assert!(!path.exists());
    }

    /// PT-013: valid values still pass, and the success message reports the
    /// update as queued rather than applied.
    #[test]
    fn pt013_valid_values_pass_and_report_queued() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update.json");
        let updates = serde_json::json!({
            "custom_shader_enabled": true,
            "font_size": 14.0,
            "custom_shader": serde_json::Value::Null,
        });
        let result = write_config_updates(&updates, &path);
        assert!(
            result.get("isError").is_none(),
            "text was: {:?}",
            result["content"][0]["text"]
        );
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("Queued config update"), "text was: {text}");
        assert!(path.exists());
    }
}
