//! Parser for ~/.ssh/known_hosts files.
//!
//! Extracts hostnames from known_hosts entries: plain hostnames, comma-separated
//! host lists, and bracketed `[host]:port` entries. Hashed entries (`|1|...`)
//! cannot be reversed to a hostname and are skipped, as are `@cert-authority`
//! and `@revoked` marker lines.

use super::types::{SshHost, SshHostSource};
use std::collections::HashSet;
use std::path::Path;

/// Parse a known_hosts file and return discovered hosts.
///
/// A file that cannot be read yields an empty list.
pub fn parse_known_hosts(path: &Path) -> Vec<SshHost> {
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    parse_known_hosts_str(&content)
}

/// Parse known_hosts from a string (for testing).
///
/// Each host becomes an [`SshHost`] with [`SshHostSource::KnownHosts`] and no
/// user or identity file. Entries are deduplicated on host plus port.
pub fn parse_known_hosts_str(content: &str) -> Vec<SshHost> {
    let mut seen = HashSet::new();
    let mut hosts = Vec::new();

    for line in content.lines() {
        let line = line.trim();

        if line.is_empty() || line.starts_with('#') || line.starts_with('@') {
            continue;
        }

        let host_field = match line.split_whitespace().next() {
            Some(f) => f,
            None => continue,
        };

        if host_field.starts_with("|1|") {
            continue;
        }

        for entry in host_field.split(',') {
            // PT-031: a `*`/`?` glob or a leading `!` negation is a match
            // pattern, not a connectable target (the config parser skips
            // wildcard aliases for the same reason). Skipped entries are
            // logged so a filtered known_hosts stays diagnosable.
            if entry.starts_with('!') || entry.contains('*') || entry.contains('?') {
                log::warn!(
                    "Skipping known_hosts pattern entry '{}' (not a connectable host)",
                    entry
                );
                continue;
            }

            let (hostname, port) = parse_host_entry(entry);

            if hostname.is_empty() {
                continue;
            }

            let key = format!("{}:{}", hostname, port.unwrap_or(22));
            if seen.contains(&key) {
                continue;
            }
            seen.insert(key);

            hosts.push(SshHost {
                alias: hostname.clone(),
                hostname: Some(hostname),
                user: None,
                port,
                identity_file: None,
                proxy_jump: None,
                source: SshHostSource::KnownHosts,
            });
        }
    }

    hosts
}

fn parse_host_entry(entry: &str) -> (String, Option<u16>) {
    if entry.starts_with('[') {
        if let Some(bracket_end) = entry.find(']') {
            let hostname = entry[1..bracket_end].to_string();
            let port = entry[bracket_end + 1..]
                .strip_prefix(':')
                .and_then(|p| p.parse().ok());
            (hostname, port)
        } else {
            (entry.to_string(), None)
        }
    } else {
        (entry.to_string(), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_basic_entries() {
        let content = "github.com ssh-ed25519 AAAAC3...\nbitbucket.org ssh-rsa AAAAB3...\n";
        let hosts = parse_known_hosts_str(content);
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].alias, "github.com");
        assert_eq!(hosts[1].alias, "bitbucket.org");
    }

    #[test]
    fn test_skip_hashed_entries() {
        let content = "|1|abc123|def456 ssh-rsa AAAAB3...\ngithub.com ssh-ed25519 AAAA...\n";
        let hosts = parse_known_hosts_str(content);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].alias, "github.com");
    }

    #[test]
    fn test_bracketed_port() {
        let content = "[myhost.example.com]:2222 ssh-rsa AAAAB3...\n";
        let hosts = parse_known_hosts_str(content);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].alias, "myhost.example.com");
        assert_eq!(hosts[0].port, Some(2222));
    }

    #[test]
    fn test_comma_separated_hostnames() {
        let content = "host1.example.com,192.168.1.1 ssh-rsa AAAAB3...\n";
        let hosts = parse_known_hosts_str(content);
        assert_eq!(hosts.len(), 2);
        assert_eq!(hosts[0].alias, "host1.example.com");
        assert_eq!(hosts[1].alias, "192.168.1.1");
    }

    #[test]
    fn test_dedup() {
        let content = "host.com ssh-rsa AAAA...\nhost.com ssh-ed25519 AAAA...\n";
        let hosts = parse_known_hosts_str(content);
        assert_eq!(hosts.len(), 1);
    }

    #[test]
    fn test_skip_comments_and_markers() {
        let content =
            "# comment\n@cert-authority *.example.com ssh-rsa AAAA...\nreal.host ssh-rsa AAAA...\n";
        let hosts = parse_known_hosts_str(content);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].alias, "real.host");
    }

    #[test]
    fn test_empty() {
        let hosts = parse_known_hosts_str("");
        assert!(hosts.is_empty());
    }
}

#[cfg(test)]
mod pt031_tests {
    use super::*;

    /// PT-031: glob and negation patterns are never offered as hosts; only
    /// the plain entry survives.
    #[test]
    fn pt031_pattern_entries_are_skipped() {
        let content = concat!(
            "*.example.com ssh-ed25519 AAAA...\n",
            "!bad.com,ok.com ssh-rsa AAAA...\n",
            "[10.0.0.*]:2222 ssh-rsa AAAA...\n",
            "ok.com ssh-ed25519 AAAA...\n",
        );
        let hosts = parse_known_hosts_str(content);
        assert_eq!(hosts.len(), 1, "hosts were: {:?}", hosts);
        assert_eq!(hosts[0].alias, "ok.com");
    }

    /// PT-031: bracketed plain host with port still parses.
    #[test]
    fn pt031_bracketed_plain_host_still_parses() {
        let content = "[ok.com]:2222 ssh-rsa AAAA...\n";
        let hosts = parse_known_hosts_str(content);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].alias, "ok.com");
        assert_eq!(hosts[0].port, Some(2222));
    }
}
