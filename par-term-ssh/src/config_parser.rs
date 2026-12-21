//! Parser for ~/.ssh/config files.
//!
//! Reads SSH config and extracts host entries with their connection parameters.
//!
//! Only the keys par-term can use are read: `Host`, `HostName`, `User`, `Port`,
//! `IdentityFile`, and `ProxyJump` (case-insensitive, separated by whitespace
//! or `=`, with `=` only acting as a separator when it directly follows the
//! keyword). Every other directive is ignored; `Include` is not followed, so
//! hosts defined in included files are not discovered. A `Match` line ends the
//! current `Host` block: Match-only options cannot be resolved statically, so
//! the block's directives are ignored (with a warning) rather than applied to
//! the preceding `Host`.

use super::types::{SshHost, SshHostSource};
use std::path::Path;

/// Parse an SSH config file and return discovered hosts.
///
/// Skips wildcard-only hosts (e.g., `Host *`) since they're defaults, not connectable targets.
/// Handles multi-host lines like `Host foo bar` by creating separate entries.
///
/// A file that cannot be read logs a warning and yields an empty list, so
/// discovery never fails on a missing or unreadable config.
pub fn parse_ssh_config(path: &Path) -> Vec<SshHost> {
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            log::warn!("Failed to read SSH config file {}: {}", path.display(), e);
            return Vec::new();
        }
    };
    parse_ssh_config_str(&content)
}

/// Parse SSH config from a string (for testing).
///
/// Each alias of a `Host` line becomes its own [`SshHost`] with
/// [`SshHostSource::Config`], sharing the block's settings. Aliases containing
/// `*` or `?` are dropped, a `Port` that does not parse is treated as unset,
/// and a leading `~/` in `IdentityFile` is expanded to the home directory.
pub fn parse_ssh_config_str(content: &str) -> Vec<SshHost> {
    let mut hosts = Vec::new();
    let mut current_aliases: Vec<String> = Vec::new();
    let mut hostname: Option<String> = None;
    let mut user: Option<String> = None;
    let mut port: Option<u16> = None;
    let mut identity_file: Option<String> = None;
    let mut proxy_jump: Option<String> = None;
    let mut warned_about_match = false;

    for line in content.lines() {
        let line = line.trim();

        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let Some((key, value)) = split_keyword_value(line) else {
            continue;
        };

        match key.to_lowercase().as_str() {
            "host" => {
                flush_host_block(
                    &current_aliases,
                    &hostname,
                    &user,
                    &port,
                    &identity_file,
                    &proxy_jump,
                    &mut hosts,
                );

                current_aliases = value
                    .split_whitespace()
                    .filter(|a| !a.contains('*') && !a.contains('?'))
                    .map(String::from)
                    .collect();
                hostname = None;
                user = None;
                port = None;
                identity_file = None;
                proxy_jump = None;
            }
            // PT-010: a `Match` line ends the current Host block. Match-only
            // options cannot be resolved statically (they depend on the
            // connection), so the block's directives are ignored rather than
            // applied to the preceding Host.
            "match" => {
                flush_host_block(
                    &current_aliases,
                    &hostname,
                    &user,
                    &port,
                    &identity_file,
                    &proxy_jump,
                    &mut hosts,
                );
                current_aliases.clear();
                hostname = None;
                user = None;
                port = None;
                identity_file = None;
                proxy_jump = None;
                if !warned_about_match {
                    log::warn!(
                        "SSH config contains a Match block; Match-aware evaluation is \
                         not implemented, so its options are ignored"
                    );
                    warned_about_match = true
                }
            }
            "hostname" => hostname = Some(value.to_string()),
            "user" => user = Some(value.to_string()),
            "port" => port = value.parse().ok(),
            "identityfile" => {
                let expanded = if let Some(rest) = value.strip_prefix("~/") {
                    if let Some(home) = dirs::home_dir() {
                        format!("{}/{}", home.display(), rest)
                    } else {
                        value.to_string()
                    }
                } else {
                    value.to_string()
                };
                identity_file = Some(expanded);
            }
            "proxyjump" => proxy_jump = Some(value.to_string()),
            _ => {}
        }
    }

    flush_host_block(
        &current_aliases,
        &hostname,
        &user,
        &port,
        &identity_file,
        &proxy_jump,
        &mut hosts,
    );

    hosts
}

/// Split a config line into keyword and value following the ssh config
/// grammar (PT-030): whitespace is the separator; `=` separates only when it
/// directly follows the keyword token (`Keyword=Value`, optionally with
/// spaces around it). In `Host a=b` the `=` belongs to the pattern, so the
/// whole `a=b` stays the value.
fn split_keyword_value(line: &str) -> Option<(&str, &str)> {
    let ws = line.find(char::is_whitespace);
    let eq = line.find('=');
    match (ws, eq) {
        // `Keyword=Value...`: '=' comes before any whitespace, so the text
        // before it is the keyword.
        (Some(w), Some(e)) if e < w => Some((line[..e].trim(), line[e + 1..].trim())),
        (Some(w), _) => {
            // `Keyword value...`, where `Keyword = value` (spaces around the
            // '=') is the same form; any other '=' belongs to the value.
            let rest = line[w..].trim();
            if let Some(stripped) = rest.strip_prefix('=') {
                Some((line[..w].trim(), stripped.trim()))
            } else {
                Some((line[..w].trim(), rest))
            }
        }
        (None, Some(e)) => Some((line[..e].trim(), line[e + 1..].trim())),
        (None, None) => None,
    }
}

fn flush_host_block(
    aliases: &[String],
    hostname: &Option<String>,
    user: &Option<String>,
    port: &Option<u16>,
    identity_file: &Option<String>,
    proxy_jump: &Option<String>,
    hosts: &mut Vec<SshHost>,
) {
    for alias in aliases {
        hosts.push(SshHost {
            alias: alias.clone(),
            hostname: hostname.clone(),
            user: user.clone(),
            port: *port,
            identity_file: identity_file.clone(),
            proxy_jump: proxy_jump.clone(),
            source: SshHostSource::Config,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_basic_host() {
        let config = r#"
Host myserver
    HostName 192.168.1.100
    User deploy
    Port 2222
"#;
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].alias, "myserver");
        assert_eq!(hosts[0].hostname.as_deref(), Some("192.168.1.100"));
        assert_eq!(hosts[0].user.as_deref(), Some("deploy"));
        assert_eq!(hosts[0].port, Some(2222));
    }

    #[test]
    fn test_parse_multiple_hosts() {
        let config = r#"
Host web
    HostName web.example.com
    User www

Host db
    HostName db.example.com
    User postgres
    Port 5432
"#;
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].alias, "web");
        assert_eq!(hosts[1].alias, "db");
    }

    #[test]
    fn test_skip_wildcard_hosts() {
        let config = r#"
Host *
    ServerAliveInterval 60

Host *.example.com
    User admin

Host myserver
    HostName 10.0.0.1
"#;
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].alias, "myserver");
    }

    #[test]
    fn test_multi_alias_host_line() {
        let config = r#"
Host foo bar
    HostName shared.example.com
    User shared
"#;
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].alias, "foo");
        assert_eq!(hosts[1].alias, "bar");
        assert_eq!(hosts[0].hostname, hosts[1].hostname);
    }

    #[test]
    fn test_proxy_jump() {
        let config = r#"
Host internal
    HostName 10.0.0.5
    ProxyJump bastion
"#;
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].proxy_jump.as_deref(), Some("bastion"));
    }

    #[test]
    fn test_identity_file_tilde_expansion() {
        let config = r#"
Host myhost
    IdentityFile ~/.ssh/id_work
"#;
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts.len(), 1);
        assert!(hosts[0].identity_file.is_some());
        assert!(!hosts[0].identity_file.as_ref().unwrap().starts_with("~"));
    }

    #[test]
    fn test_equals_syntax() {
        let config = r#"
Host eqhost
    HostName=eq.example.com
    User=equser
    Port=3022
"#;
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].hostname.as_deref(), Some("eq.example.com"));
        assert_eq!(hosts[0].user.as_deref(), Some("equser"));
        assert_eq!(hosts[0].port, Some(3022));
    }

    #[test]
    fn test_comments_and_empty_lines() {
        let config = r#"
# This is a comment
Host server1
    # HostName commented.out
    HostName real.example.com

    User admin
"#;
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].hostname.as_deref(), Some("real.example.com"));
    }

    #[test]
    fn test_empty_config() {
        let hosts = parse_ssh_config_str("");
        assert!(hosts.is_empty());
    }

    #[test]
    fn test_ssh_args_basic() {
        let host = SshHost {
            alias: "myhost".to_string(),
            hostname: Some("10.0.0.1".to_string()),
            user: Some("deploy".to_string()),
            port: Some(2222),
            identity_file: None,
            proxy_jump: None,
            source: SshHostSource::Config,
        };
        let args = host.ssh_args();
        assert_eq!(args, vec!["-p", "2222", "deploy@10.0.0.1"]);
    }

    #[test]
    fn test_ssh_args_default_port() {
        let host = SshHost {
            alias: "myhost".to_string(),
            hostname: Some("10.0.0.1".to_string()),
            user: None,
            port: Some(22),
            identity_file: None,
            proxy_jump: None,
            source: SshHostSource::Config,
        };
        let args = host.ssh_args();
        assert_eq!(args, vec!["10.0.0.1"]);
    }

    #[test]
    fn test_connection_string() {
        let host = SshHost {
            alias: "myhost".to_string(),
            hostname: Some("10.0.0.1".to_string()),
            user: Some("deploy".to_string()),
            port: Some(2222),
            identity_file: None,
            proxy_jump: None,
            source: SshHostSource::Config,
        };
        assert_eq!(host.connection_string(), "deploy@10.0.0.1:2222");
    }
}

#[cfg(test)]
mod pt_fix_tests {
    use super::*;

    /// PT-010: a `Match` block after a `Host` block must not leak its
    /// options into the preceding Host (the bastion override pattern).
    #[test]
    fn pt010_match_block_does_not_leak_into_previous_host() {
        let config = r#"
Host prod
    HostName prod.internal
    Port 22

Match host web1
    HostName example.invalid
    User deploy
    Port 2222
"#;
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts.len(), 1, "hosts were: {:?}", hosts);
        assert_eq!(hosts[0].alias, "prod");
        assert_eq!(hosts[0].hostname.as_deref(), Some("prod.internal"));
        assert_eq!(hosts[0].port, Some(22));
    }

    /// PT-010: the flushed Host block keeps all its own fields, and
    /// directives after the Match block attach to no host.
    #[test]
    fn pt010_host_before_match_keeps_user_and_identity() {
        let config = r#"
Host web1
    HostName example.invalid
    User deploy
    IdentityFile ~/.ssh/id_web

Match finalhost
    User other
    ProxyJump bastion
"#;
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].alias, "web1");
        assert_eq!(hosts[0].user.as_deref(), Some("deploy"));
        assert!(hosts[0].identity_file.is_some());
        assert!(hosts[0].proxy_jump.is_none(), "Match options leaked");
    }

    /// PT-030: `Host a=b` is the single legal alias `a=b`, not a
    /// keyword/value split at the first `=`.
    #[test]
    fn pt030_host_alias_containing_equals_parses() {
        let config = "Host a=b\n    HostName real\n";
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts.len(), 1, "hosts were: {:?}", hosts);
        assert_eq!(hosts[0].alias, "a=b");
        assert_eq!(hosts[0].hostname.as_deref(), Some("real"));
    }

    /// PT-030: `Host foo=bar= baz` keeps both legal aliases.
    #[test]
    fn pt030_multi_alias_line_with_equals_keeps_all_aliases() {
        let config = "Host foo=bar= baz\n    HostName real\n";
        let hosts = parse_ssh_config_str(config);
        let aliases: Vec<&str> = hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(aliases, vec!["foo=bar=", "baz"]);
    }

    /// PT-030: the `Keyword=Value` form still splits at the `=`.
    #[test]
    fn pt030_equals_form_still_splits() {
        let config = "Host eqhost\nHostName=eq.example.com\nUser=equser\nPort=3022\n";
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].hostname.as_deref(), Some("eq.example.com"));
        assert_eq!(hosts[0].user.as_deref(), Some("equser"));
        assert_eq!(hosts[0].port, Some(3022));
    }

    /// PT-030: `Keyword = Value` with spaces around `=` still splits.
    #[test]
    fn pt030_equals_with_spaces_still_splits() {
        let config = "Host eqhost\n    HostName = spaced.example.com\n";
        let hosts = parse_ssh_config_str(config);
        assert_eq!(hosts[0].hostname.as_deref(), Some("spaced.example.com"));
    }
}
