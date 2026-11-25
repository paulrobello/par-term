//! Private helpers for ACP agent message processing.
//!
//! Contains stateless utility functions used by `process_agent_messages_tick`:
//! - Sensitive-key detection for command redaction
//! - Command-line argument sanitisation (redacts secrets before sending auto-context)
//! - Tool-call name extraction for the terminal-screenshot permission check

const AUTO_CONTEXT_MAX_COMMAND_LEN: usize = 400;

/// Returns `true` if the flag/env-var name looks like it carries a sensitive value
/// (password, token, API key, auth credential, session cookie, etc.).
pub(super) fn is_sensitive_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        "pass",
        "password",
        "token",
        "secret",
        "key",
        "apikey",
        "api_key",
        "auth",
        "credential",
        "session",
        "cookie",
    ];
    MARKERS.iter().any(|marker| key.contains(marker))
}

/// Short options whose *value* is commonly a credential, matched exactly.
///
/// `-p`/`-P` (mysql, sshpass, psql password), `-u` (curl/wget user or
/// `user:password`). Matched as standalone tokens or attached to their value
/// (`-pSecret`, `-uuser:pass`). This is best-effort: the same letters mean
/// something harmless elsewhere (`sort -u`, `ssh -p 2222`), and those
/// values get over-redacted rather than leaked.
const SHORT_CREDENTIAL_OPTIONS: &[char] = &['p', 'P', 'u'];

/// Sanitise a shell command before sending it as auto-context to the agent.
///
/// Best-effort redaction (SEC-009); returns the sanitised string and a
/// boolean indicating whether any redaction occurred. Covered forms:
///
/// - `--flag value`, `--flag=value`, `KEY=value`, and single-dash
///   `-flag=value` where the key matches a sensitive marker.
/// - Quoted values spanning tokens: `--password "first second"` redacts the
///   whole value, not just the token before the space.
/// - Short credential options, standalone or attached: `sshpass -p secret`,
///   `mysql -pSecret`, `curl -u user:pass`.
/// - Credential-bearing URLs: the userinfo of `https://user:pass@host` is
///   replaced; the rest of the URL is kept.
pub(super) fn redact_auto_context_command(command: &str) -> (String, bool) {
    let mut redacted = false;
    // The next token is the value of a sensitive flag.
    let mut redact_next = false;
    // Inside a quoted redacted value: the quote character still open.
    let mut open_quote: Option<char> = None;
    let mut out: Vec<String> = Vec::new();

    for token in command.split_whitespace() {
        // Consuming the value of a sensitive flag: redact whole quoted
        // values (SEC-009) — keep redacting until the opening quote closes.
        if redact_next || open_quote.is_some() {
            out.push("[REDACTED]".to_string());
            redacted = true;
            if let Some(q) = open_quote {
                if token.ends_with(q) {
                    open_quote = None;
                }
            } else if redact_next {
                redact_next = false;
                if let Some(first) = token.chars().next()
                    && (first == '"' || first == '\'')
                    && !(token.len() > 1 && token.ends_with(first))
                {
                    // An unclosed quote: the value continues in the next
                    // token (`--password "first second`).
                    open_quote = Some(first);
                }
            }
            continue;
        }

        let cleaned = token.trim_matches(|c| c == '"' || c == '\'');

        // Credential-bearing URL: redact the userinfo, keep the rest
        // (`https://user:pass@host` -> `https://[REDACTED]@host`, and
        // `--proxy=https://u:p@h` keeps its `--proxy=` prefix).
        if let Some(scheme_start) = cleaned.find("://")
            && let Some(at) = cleaned[scheme_start + 3..].find('@')
        {
            let scheme_end = scheme_start + 3;
            let userinfo = &cleaned[scheme_end..scheme_end + at];
            if !userinfo.is_empty() {
                out.push(format!(
                    "{}{}[REDACTED]{}",
                    &cleaned[..scheme_start],
                    &cleaned[scheme_start..scheme_end],
                    &cleaned[scheme_end + at..]
                ));
                redacted = true;
                continue;
            }
        }

        if let Some(flag) = cleaned.strip_prefix("--") {
            if let Some((name, _value)) = flag.split_once('=')
                && is_sensitive_key(name)
            {
                let prefix = token.split_once('=').map(|(p, _)| p).unwrap_or(token);
                out.push(format!("{prefix}=[REDACTED]"));
                redacted = true;
                continue;
            }
            if is_sensitive_key(flag) {
                out.push(token.to_string());
                redact_next = true;
                continue;
            }
        }

        // Single-dash short options and `-flag=value`.
        if let Some(rest) = cleaned.strip_prefix('-').filter(|r| !r.is_empty()) {
            let first = rest.chars().next().expect("rest is non-empty");
            if SHORT_CREDENTIAL_OPTIONS.contains(&first) {
                if rest.len() == 1 {
                    // Standalone: `-p secret`, `-u user:pass`.
                    out.push(token.to_string());
                    redact_next = true;
                } else {
                    // Attached: `-pSecret`, `-uuser:pass`.
                    out.push("[REDACTED]".to_string());
                    redacted = true;
                }
                continue;
            }
            if let Some((name, _value)) = rest.split_once('=')
                && is_sensitive_key(name)
            {
                let prefix = token.split_once('=').map(|(p, _)| p).unwrap_or(token);
                out.push(format!("{prefix}=[REDACTED]"));
                redacted = true;
                continue;
            }
            if is_sensitive_key(rest) {
                out.push(token.to_string());
                redact_next = true;
                continue;
            }
        }

        if let Some((name, _value)) = cleaned.split_once('=')
            && is_sensitive_key(name)
        {
            let prefix = token.split_once('=').map(|(p, _)| p).unwrap_or(token);
            out.push(format!("{prefix}=[REDACTED]"));
            redacted = true;
            continue;
        }

        out.push(token.to_string());
    }

    let mut sanitized = out.join(" ");
    if sanitized.chars().count() > AUTO_CONTEXT_MAX_COMMAND_LEN {
        sanitized = sanitized
            .chars()
            .take(AUTO_CONTEXT_MAX_COMMAND_LEN)
            .collect();
        sanitized.push_str("...[truncated]");
    }
    (sanitized, redacted)
}

/// Returns `true` when `tool_call` refers to the `terminal_screenshot` permission tool.
///
/// Checks multiple JSON key paths because different ACP backends serialise the
/// tool name under different keys.
pub(super) fn is_terminal_screenshot_permission_tool(tool_call: &serde_json::Value) -> bool {
    let tool_name = tool_call
        .get("kind")
        .and_then(|v| v.as_str())
        .or_else(|| tool_call.get("name").and_then(|v| v.as_str()))
        .or_else(|| tool_call.get("toolName").and_then(|v| v.as_str()))
        .or_else(|| {
            tool_call
                .get("title")
                .and_then(|v| v.as_str())
                .and_then(|t| t.split_whitespace().next())
        })
        .unwrap_or("");
    let lower = tool_name.to_ascii_lowercase();
    lower == "terminal_screenshot" || lower.contains("par-term-config__terminal_screenshot")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redact(cmd: &str) -> String {
        redact_auto_context_command(cmd).0
    }

    /// SEC-009: a quoted value with spaces must be redacted whole, not just
    /// the token before the whitespace.
    #[test]
    fn quoted_value_with_space_is_redacted_whole() {
        let (out, redacted) = redact_auto_context_command("--password \"first second\"");
        assert!(redacted);
        assert!(!out.contains("first"), "leaked: {out}");
        assert!(!out.contains("second"), "leaked: {out}");
    }

    /// The same form with single quotes.
    #[test]
    fn single_quoted_value_with_space_is_redacted_whole() {
        let (out, redacted) = redact_auto_context_command("--api-key 'one two three'");
        assert!(redacted);
        assert!(!out.contains("one"), "leaked: {out}");
        assert!(!out.contains("three"), "leaked: {out}");
    }

    /// SEC-009: short credential options with a separate value.
    #[test]
    fn short_credential_option_with_separate_value_is_redacted() {
        let (out, redacted) = redact_auto_context_command("sshpass -p hunter2 ssh h");
        assert!(redacted);
        assert!(!out.contains("hunter2"), "leaked: {out}");
    }

    /// SEC-009: short credential options attached to their value.
    #[test]
    fn attached_short_credential_option_is_redacted() {
        let (out, redacted) = redact_auto_context_command("mysql -pSecret -h db");
        assert!(redacted);
        assert!(!out.contains("Secret"), "leaked: {out}");
        let (out, _) = redact_auto_context_command("curl -uuser:pass https://h");
        assert!(!out.contains("user:pass"), "leaked: {out}");
    }

    /// SEC-009: `curl -u user:pass`.
    #[test]
    fn curl_user_option_is_redacted() {
        let (out, redacted) = redact_auto_context_command("curl -u alice:s3cret https://h");
        assert!(redacted);
        assert!(!out.contains("alice"), "leaked: {out}");
        assert!(!out.contains("s3cret"), "leaked: {out}");
    }

    /// SEC-009: credential-bearing URLs redact the userinfo, keep the host.
    #[test]
    fn url_userinfo_is_redacted() {
        let out = redact("curl https://user:pass@api.example.com/v1?token=t");
        assert!(!out.contains("user:pass"), "leaked: {out}");
        assert!(out.contains("api.example.com"), "host lost: {out}");
        assert!(out.contains("://[REDACTED]@"), "form changed: {out}");
    }

    /// A URL without userinfo must not be rewritten.
    #[test]
    fn url_without_userinfo_is_untouched() {
        let out = redact("curl https://api.example.com/v1");
        assert_eq!(out, "curl https://api.example.com/v1");
    }

    /// Existing behavior: long-form sensitive flags.
    #[test]
    fn long_forms_still_redacted() {
        let out = redact("upload --token abc123 --password=xyz file");
        assert!(!out.contains("abc123"), "leaked: {out}");
        assert!(!out.contains("xyz"), "leaked: {out}");
        assert!(out.contains("--token"), "flag name should be kept: {out}");
    }

    /// Non-sensitive commands pass through unchanged.
    #[test]
    fn benign_command_is_untouched() {
        let out = redact("cargo build --release");
        assert_eq!(out, "cargo build --release");
    }

    /// Best-effort trade-off: `ssh -p 2222` over-redacts the port. Documented
    /// behavior, asserted so a future change is deliberate.
    #[test]
    fn short_p_over_redacts_non_credential_values() {
        let (out, redacted) = redact_auto_context_command("ssh -p 2222 host");
        assert!(redacted);
        assert!(
            out.contains("[REDACTED]"),
            "expected the port redacted: {out}"
        );
    }
}
