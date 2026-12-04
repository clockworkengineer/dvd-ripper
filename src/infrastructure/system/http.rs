//! Shared HTTP client pooling, zero-dependency URL validation, SSRF policy, query encoding, and JSON escaping.

use anyhow::{Result, anyhow};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Maximum JSON response body size accepted from external metadata endpoints (2 MiB).
pub const MAX_HTTP_JSON_BYTES: usize = 2 * 1024 * 1024;
/// Maximum poster/artwork image size accepted from external metadata endpoints (10 MiB).
pub const MAX_HTTP_IMAGE_BYTES: usize = 10 * 1024 * 1024;

/// Outbound SSRF protection policy for HTTP requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum SsrfPolicy {
    /// Permits RFC 1918 private LAN and loopback hosts (for self-hosted Plex, Jellyfin, Emby,
    /// and LAN webhooks) while still blocking cloud metadata link-local endpoints (`169.254.0.0/16`,
    /// `fe80::/10`, `0.0.0.0/8`).
    #[default]
    AllowPrivateLan,
    /// Blocks all private, loopback, link-local, and unspecified IP literals in addition to
    /// `localhost` hostnames (recommended for exposed/multi-tenant deployments).
    PublicInternetOnly,
}

#[cfg(feature = "http")]
mod client_impl {
    use super::*;
    use std::io::Read;
    use std::sync::OnceLock;
    use std::time::Duration;

    static SHARED_HTTP_CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    static SHARED_NO_REDIRECT_CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();

    fn build_client(follow_redirects: bool) -> reqwest::blocking::Client {
        let redirect_policy = if follow_redirects {
            reqwest::redirect::Policy::limited(5)
        } else {
            reqwest::redirect::Policy::none()
        };
        reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(10))
            .redirect(redirect_policy)
            .min_tls_version(reqwest::tls::Version::TLS_1_2)
            .user_agent(concat!("dvd-ripper/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("Failed to initialize reqwest blocking TLS HTTP client")
    }

    /// Returns a reference to the process-wide pooled blocking HTTP client (TLS >= 1.2, 3s connect / 10s total).
    pub fn shared_http_client() -> &'static reqwest::blocking::Client {
        SHARED_HTTP_CLIENT.get_or_init(|| build_client(true))
    }

    /// Returns a pooled blocking HTTP client with redirects disabled (`Policy::none()`),
    /// preventing secret headers (`X-Webhook-Secret`, `X-Plex-Token`, `X-Emby-Token`) from
    /// leaking across cross-origin HTTP 30x redirects.
    pub fn shared_no_redirect_http_client() -> &'static reqwest::blocking::Client {
        SHARED_NO_REDIRECT_CLIENT.get_or_init(|| build_client(false))
    }

    /// Reads an HTTP response body into memory while enforcing a hard `max_bytes` upper bound.
    pub fn read_response_bytes_capped(
        resp: reqwest::blocking::Response,
        max_bytes: usize,
    ) -> Result<Vec<u8>> {
        if let Some(len) = resp.content_length()
            && len as usize > max_bytes
        {
            return Err(anyhow!(
                "HTTP response Content-Length ({} bytes) exceeds limit ({} bytes)",
                len,
                max_bytes
            ));
        }
        let mut buf = Vec::new();
        let mut limited = resp.take((max_bytes as u64).saturating_add(1));
        limited.read_to_end(&mut buf)?;
        if buf.len() > max_bytes {
            return Err(anyhow!(
                "HTTP response body exceeded maximum allowed size of {} bytes",
                max_bytes
            ));
        }
        Ok(buf)
    }

    /// Reads an HTTP response body as UTF-8 text while enforcing a hard `max_bytes` upper bound.
    pub fn read_response_text_capped(
        resp: reqwest::blocking::Response,
        max_bytes: usize,
    ) -> Result<String> {
        let bytes = read_response_bytes_capped(resp, max_bytes)?;
        String::from_utf8(bytes).map_err(|e| anyhow!("HTTP response was not valid UTF-8: {}", e))
    }
}

#[cfg(feature = "http")]
pub use client_impl::{
    read_response_bytes_capped, read_response_text_capped, shared_http_client,
    shared_no_redirect_http_client,
};

fn is_always_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_link_local()
                || v4.is_unspecified()
                || v4.octets()[0] == 0
                || v4.is_broadcast()
                || v4.is_multicast()
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_always_blocked_ip(IpAddr::V4(mapped));
            }
            v6.is_unspecified() || v6.is_multicast() || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

fn is_private_or_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_private()
                || v4.is_loopback()
                || is_always_blocked_ip(IpAddr::V4(v4))
                || is_cgnat_v4(v4)
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_private_or_loopback_ip(IpAddr::V4(mapped));
            }
            v6.is_loopback() || is_always_blocked_ip(IpAddr::V6(v6)) || is_ula_v6(v6)
        }
    }
}

fn is_cgnat_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    o[0] == 100 && (64..=127).contains(&o[1])
}

fn is_ula_v6(v6: Ipv6Addr) -> bool {
    (v6.segments()[0] & 0xfe00) == 0xfc00
}

/// Parses `(scheme, host_unbracketed, port_opt)` from an HTTP/HTTPS URL with zero external crates.
fn parse_http_authority(url: &str) -> Result<(&str, &str, Option<u16>)> {
    let (scheme, rest) = if let Some(r) = url.strip_prefix("https://") {
        ("https", r)
    } else if let Some(r) = url.strip_prefix("http://") {
        ("http", r)
    } else if url.len() >= 8 && url[..8].eq_ignore_ascii_case("https://") {
        ("https", &url[8..])
    } else if url.len() >= 7 && url[..7].eq_ignore_ascii_case("http://") {
        ("http", &url[7..])
    } else {
        return Err(anyhow!(
            "URL scheme is not permitted (must be http or https)"
        ));
    };

    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err(anyhow!("URL is missing a valid host authority"));
    }
    if authority.contains('@') {
        return Err(anyhow!(
            "URL userinfo credentials (user:pass@host) are not permitted"
        ));
    }

    let (host, port_str) = if let Some(after_open) = authority.strip_prefix('[') {
        let close = after_open
            .find(']')
            .ok_or_else(|| anyhow!("Unclosed IPv6 bracket in URL host"))?;
        let host = &after_open[..close];
        let rem = &after_open[close + 1..];
        let port = if rem.is_empty() {
            None
        } else if let Some(p) = rem.strip_prefix(':') {
            Some(p)
        } else {
            return Err(anyhow!("Invalid characters after IPv6 host in URL"));
        };
        (host, port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        (h, Some(p))
    } else {
        (authority, None)
    };

    if host.is_empty() || host.contains(char::is_whitespace) {
        return Err(anyhow!("URL is missing a valid host authority"));
    }
    let port = match port_str {
        Some(p) => {
            let parsed: u16 = p
                .parse()
                .map_err(|_| anyhow!("Invalid port '{}' in URL", p))?;
            Some(parsed)
        }
        None => None,
    };

    Ok((scheme, host, port))
}

/// Validates that an outbound URL uses `http://` or `https://`, has a valid host authority,
/// contains no userinfo or control/CRLF bytes, and satisfies the specified [`SsrfPolicy`].
pub fn validate_http_url_with_policy(url: &str, policy: SsrfPolicy) -> Result<&str> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("URL cannot be empty"));
    }
    if trimmed.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return Err(anyhow!(
            "URL contains forbidden control or newline characters"
        ));
    }

    let (_scheme, host_unbracketed, _port) = parse_http_authority(trimmed)?;

    if let Ok(ip) = host_unbracketed.parse::<IpAddr>() {
        if is_always_blocked_ip(ip) {
            return Err(anyhow!(
                "URL targets a blocked link-local or unspecified IP address ({})",
                ip
            ));
        }
        if policy == SsrfPolicy::PublicInternetOnly && is_private_or_loopback_ip(ip) {
            return Err(anyhow!(
                "URL targets a private or loopback IP address ({}) blocked by policy",
                ip
            ));
        }
    } else {
        let lower = host_unbracketed.to_ascii_lowercase();
        if lower == "metadata.google.internal" || lower == "metadata" {
            return Err(anyhow!(
                "URL targets a blocked cloud metadata hostname ('{}')",
                host_unbracketed
            ));
        }
        if policy == SsrfPolicy::PublicInternetOnly
            && (lower == "localhost" || lower.ends_with(".localhost"))
        {
            return Err(anyhow!(
                "URL targets loopback hostname ('{}') blocked by policy",
                host_unbracketed
            ));
        }
    }

    Ok(trimmed)
}

/// Validates an outbound HTTP/HTTPS URL using the default [`SsrfPolicy::AllowPrivateLan`] policy.
pub fn validate_safe_http_url(url: &str) -> Result<&str> {
    validate_http_url_with_policy(url, SsrfPolicy::AllowPrivateLan)
}

/// Redacts path tokens and query strings from a URL so webhook/API secrets never appear in logs.
#[must_use]
pub fn redact_url_for_log(raw_url: &str) -> String {
    if let Ok((scheme, host, port)) = parse_http_authority(raw_url.trim()) {
        match port {
            Some(p) => format!("{}://{}:{}/[REDACTED]", scheme, host, p),
            None => format!("{}://{}/[REDACTED]", scheme, host),
        }
    } else {
        "[REDACTED_URL]".to_string()
    }
}

/// Performs full RFC 3986 percent-decoding and `+` → space conversion for URL query values.
#[must_use]
pub fn decode_url_query_value(encoded: &str) -> String {
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-encodes special characters in URL query parameter values.
#[must_use]
pub fn url_query_escape(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len() + 16);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(b as char);
            }
            b' ' => encoded.push('+'),
            _ => {
                let _ = std::fmt::write(&mut encoded, format_args!("%{:02X}", b));
            }
        }
    }
    encoded
}

/// Escapes special characters and ASCII control characters for JSON string literals.
#[must_use]
pub fn escape_json_str(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len() + 16);
    for c in input.chars() {
        match c {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            '\x08' => escaped.push_str("\\b"),
            '\x0C' => escaped.push_str("\\f"),
            c if c < ' ' => {
                let _ = std::fmt::write(&mut escaped, format_args!("\\u{:04x}", c as u32));
            }
            c => escaped.push(c),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_safe_http_url_accepts_valid_lan_and_public() {
        assert!(validate_safe_http_url("https://example.com/hook").is_ok());
        assert!(validate_safe_http_url("http://192.168.1.50:32400/library").is_ok());
        assert!(validate_safe_http_url("http://localhost:8096").is_ok());
    }

    #[test]
    fn test_validate_safe_http_url_blocks_ssrf_and_injection() {
        assert!(validate_safe_http_url("").is_err());
        assert!(validate_safe_http_url("file:///etc/passwd").is_err());
        assert!(validate_safe_http_url("http://user:pass@example.com").is_err());
        assert!(validate_safe_http_url("http://example.com\r\nX-Injected: 1").is_err());
        assert!(validate_safe_http_url("http://169.254.169.254/latest/meta-data/").is_err());
        assert!(validate_safe_http_url("http://metadata.google.internal/").is_err());
        assert!(validate_safe_http_url("http://0.0.0.0:8080/").is_err());
        assert!(
            validate_http_url_with_policy(
                "http://192.168.1.10/hook",
                SsrfPolicy::PublicInternetOnly
            )
            .is_err()
        );
        assert!(
            validate_http_url_with_policy("http://localhost:8080/", SsrfPolicy::PublicInternetOnly)
                .is_err()
        );
    }

    #[test]
    fn test_decode_url_query_value_rfc3986() {
        assert_eq!(decode_url_query_value("D%3A%5CVIDEO_TS"), r"D:\VIDEO_TS");
        assert_eq!(
            decode_url_query_value("The+Matrix%20Reloaded%2F1"),
            "The Matrix Reloaded/1"
        );
    }

    #[test]
    fn test_redact_url_for_log() {
        assert_eq!(
            redact_url_for_log("https://discord.com/api/webhooks/12345/secret_token?wait=true"),
            "https://discord.com/[REDACTED]"
        );
    }

    #[test]
    fn test_escape_json_str() {
        assert_eq!(
            escape_json_str("a\"b\\c\n\r\t\x01"),
            "a\\\"b\\\\c\\n\\r\\t\\u0001"
        );
    }
}
