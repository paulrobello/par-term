//! HTTP fetch logic for remote dynamic profile sources.
//!
//! Fetches YAML profile lists from remote URLs with:
//! - HTTPS-only policy (HTTP requires explicit opt-in)
//! - Authentication header protection over HTTP
//! - Redirects followed manually with caller-supplied headers confined to
//!   the original origin (SEC-011)
//! - Configurable timeouts and response size limits
//! - Automatic cache write on successful fetch

use anyhow::Context;
use par_term_config::DynamicProfileSource;
use url::Url;

use crate::profile::dynamic::cache::write_cache;

/// Maximum redirect hops the manual follow loop allows (the same bound ureq
/// applies for its automatic following).
const MAX_REDIRECT_HOPS: usize = 10;

/// Scheme-plus-host(plus explicit port) origin of `url`.
///
/// Redirects may only carry caller-supplied headers while they stay on the
/// origin the user configured (SEC-011); this is the comparison key.
fn origin_of(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    Some(match parsed.port() {
        Some(port) => format!("{}://{}:{port}", parsed.scheme(), host),
        None => format!("{}://{}", parsed.scheme(), host),
    })
}

/// Resolve a `Location` header value against the URL it came from, handling
/// relative locations.
fn resolve_location(current: &str, location: &str) -> anyhow::Result<String> {
    let base = Url::parse(current).map_err(|e| anyhow::anyhow!("Invalid URL {current:?}: {e}"))?;
    let next = base
        .join(location)
        .map_err(|e| anyhow::anyhow!("Invalid redirect location {location:?}: {e}"))?;
    Ok(next.to_string())
}

/// Result of fetching profiles from a remote source.
#[derive(Debug, Clone)]
pub struct FetchResult {
    /// The source URL that was fetched.
    pub url: String,
    /// Successfully parsed profiles (empty on error).
    pub profiles: Vec<par_term_config::Profile>,
    /// HTTP ETag header from the response.
    pub etag: Option<String>,
    /// Error message if the fetch failed.
    pub error: Option<String>,
}

/// Fetch profiles from a remote URL.
pub fn fetch_profiles(source: &DynamicProfileSource) -> FetchResult {
    let url = &source.url;
    crate::debug_info!("DYNAMIC_PROFILE", "Fetching profiles from {}", url);

    match fetch_profiles_inner(source) {
        Ok((profiles, etag)) => {
            crate::debug_info!(
                "DYNAMIC_PROFILE",
                "Fetched {} profiles from {}",
                profiles.len(),
                url
            );
            if let Err(e) = write_cache(url, &profiles, etag.clone()) {
                crate::debug_error!(
                    "DYNAMIC_PROFILE",
                    "Failed to cache profiles from {}: {}",
                    url,
                    e
                );
            }
            FetchResult {
                url: url.clone(),
                profiles,
                etag,
                error: None,
            }
        }
        Err(e) => {
            crate::debug_error!("DYNAMIC_PROFILE", "Failed to fetch from {}: {}", url, e);
            FetchResult {
                url: url.clone(),
                profiles: Vec::new(),
                etag: None,
                error: Some(e.to_string()),
            }
        }
    }
}

/// Internal fetch implementation.
fn fetch_profiles_inner(
    source: &DynamicProfileSource,
) -> anyhow::Result<(Vec<par_term_config::Profile>, Option<String>)> {
    use par_term_config::url_policy::{Transport, validate_scheme};
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

    // SECURITY: Profile data fetched over plain HTTP can be intercepted and
    // replaced by a network-level attacker (MITM). A malicious profile could
    // influence shell execution, environment, or other terminal behaviour.
    // HTTPS is the default requirement; HTTP is an explicit opt-in via
    // `allow_http_profiles: true`.
    //
    // ARC-006: the scheme policy is shared with the other caller-supplied-URL
    // paths so the copies cannot drift. It allowlists https (plus http under the
    // opt-in) rather than denylisting `file://`, which is what previously let
    // `ftp:`, `data:` and single-slash `file:` through once the opt-in was set.
    let transport = validate_scheme(&source.url, source.allow_http)
        .map_err(|e| anyhow::anyhow!("Dynamic profile source rejected: {e}"))?;

    if transport == Transport::Http {
        // The opt-in permits plaintext transport, but never plaintext credentials:
        // refuse the fetch outright rather than send these headers in the clear.
        if source.headers.keys().any(|k| {
            let lower = k.to_lowercase();
            lower == "authorization" || lower.contains("token") || lower.contains("secret")
        }) {
            anyhow::bail!(
                "Refusing to send authentication headers over insecure HTTP for {}. Use HTTPS.",
                source.url
            );
        }

        // User has explicitly opted in to HTTP — warn but proceed.
        crate::debug_error!(
            "DYNAMIC_PROFILE",
            "SECURITY WARNING: {} is using insecure HTTP (not HTTPS). \
             A MITM attacker could inject malicious profiles. Use HTTPS.",
            source.url
        );
        log::warn!(
            "par-term dynamic profile: fetching '{}' over insecure HTTP \
             (allow_http_profiles is enabled). MITM injection of profiles is possible. \
             Switch to HTTPS when possible.",
            source.url
        );
    }

    // Create an agent with the source-specific timeout
    let tls_config = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls_config)
        // SEC-011: redirects are followed manually below so caller-supplied
        // headers never leave the configured origin. Automatic following is
        // disabled entirely (0 keeps every 3xx as an ordinary response).
        .max_redirects(0)
        // Per-hop scheme floor: with `https_only` every request par-term
        // issues — each manual hop included — refuses a plain-HTTP hop when
        // the source validated as HTTPS (the ARC-006 guarantee, per hop).
        .https_only(transport == Transport::Https)
        .timeout_global(Some(std::time::Duration::from_secs(
            source.fetch_timeout_secs,
        )))
        .build()
        .into();

    // SEC-011: follow redirects hop by hop. ureq's automatic following keeps
    // custom headers such as `X-API-Key` on every hop, so an open redirect or
    // a compromised profile service could exfiltrate configured credentials
    // to another host. Caller-supplied headers are attached only while the
    // hop stays on the original origin; every hop is re-validated by the
    // same agent config (scheme floor, timeout, size cap).
    let original_origin = origin_of(&source.url)
        .ok_or_else(|| anyhow::anyhow!("Invalid profile source URL: {}", source.url))?;
    let mut current_url = source.url.clone();
    let mut response = None;
    for hop in 0..=MAX_REDIRECT_HOPS {
        let mut request = agent.get(&current_url);
        if origin_of(&current_url).as_deref() == Some(original_origin.as_str()) {
            for (key, value) in &source.headers {
                request = request.header(key.as_str(), value.as_str());
            }
        } else {
            log::info!(
                "par-term dynamic profile: redirect left the original origin \
                 ({} -> {}); configured headers are not forwarded",
                source.url,
                current_url
            );
        }

        let resp = request
            .call()
            .with_context(|| format!("HTTP request failed for {}", current_url))?;

        if !resp.status().is_redirection() {
            response = Some(resp);
            break;
        }
        if hop == MAX_REDIRECT_HOPS {
            anyhow::bail!("Too many redirects fetching {}", source.url);
        }

        let location = resp
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                anyhow::anyhow!("Redirect without a Location header from {}", current_url)
            })?;
        current_url = resolve_location(&current_url, location)?;
    }
    let mut response =
        response.ok_or_else(|| anyhow::anyhow!("Redirect follow did not produce a response"))?;

    let etag = response
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    let body = response
        .body_mut()
        .with_config()
        .limit(source.max_size_bytes as u64)
        .read_to_string()
        .with_context(|| format!("Failed to read response body from {}", source.url))?;

    let profiles: Vec<par_term_config::Profile> = par_term_config::yaml::from_str(&body)
        .with_context(|| format!("Failed to parse YAML from {}", source.url))?;

    Ok((profiles, etag))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SEC-011: the origin key that decides header forwarding must not treat
    /// a different host, port, or scheme as the same origin.
    #[test]
    fn origin_of_distinguishes_hosts_ports_and_schemes() {
        assert_eq!(
            origin_of("https://profiles.example.com/list.yaml"),
            Some("https://profiles.example.com".to_string())
        );
        assert_eq!(
            origin_of("https://profiles.example.com:8443/list.yaml"),
            Some("https://profiles.example.com:8443".to_string())
        );
        assert_ne!(
            origin_of("https://a.example.com/x"),
            origin_of("https://b.example.com/x")
        );
        assert_ne!(
            origin_of("https://profiles.example.com/x"),
            origin_of("https://profiles.example.com:8443/x")
        );
        assert_ne!(
            origin_of("https://profiles.example.com/x"),
            origin_of("http://profiles.example.com/x")
        );
        assert_eq!(origin_of("not a url"), None);
    }

    /// SEC-011: relative and absolute Location values both resolve.
    #[test]
    fn resolve_location_handles_relative_and_absolute() {
        assert_eq!(
            resolve_location("https://a.example.com/dir/list.yaml", "other.yaml").expect("join"),
            "https://a.example.com/dir/other.yaml"
        );
        assert_eq!(
            resolve_location("https://a.example.com/list.yaml", "https://b.example.com/x")
                .expect("absolute"),
            "https://b.example.com/x"
        );
        // A relative value that merely looks odd is a path on the same
        // origin; only a Location that fails to parse is an error.
        assert_eq!(
            resolve_location("https://a.example.com/", "::not-a-url").expect("odd relative"),
            "https://a.example.com/::not-a-url"
        );
        assert!(
            resolve_location("https://a.example.com/", "https://[:::1]").is_err(),
            "an absolute Location that does not parse must be rejected"
        );
    }
}
