//! Shared HTTP client pooling, URL validation, query encoding, and JSON string escaping.

use anyhow::{Result, anyhow};
use std::sync::OnceLock;
use std::time::Duration;

static SHARED_HTTP_CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();

/// Returns a reference to the process-wide pooled blocking HTTP client.
pub fn shared_http_client() -> &'static reqwest::blocking::Client {
    SHARED_HTTP_CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(5))
            .user_agent(concat!("dvd-ripper/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_default()
    })
}

/// Returns a cheap Arc-cloned handle to the shared blocking HTTP client.
pub fn get_http_client() -> reqwest::blocking::Client {
    shared_http_client().clone()
}

/// Validates that an outbound URL uses `http://` or `https://`, has a valid host authority,
/// and contains no control/CRLF characters.
pub fn validate_safe_http_url(url: &str) -> Result<&str> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("URL cannot be empty"));
    }
    if trimmed.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return Err(anyhow!(
            "URL contains forbidden control or newline characters"
        ));
    }
    let after_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| anyhow!("URL must start with http:// or https://"))?;
    let host_part = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if host_part.is_empty() || host_part.starts_with(':') {
        return Err(anyhow!("URL is missing a valid host authority"));
    }
    Ok(trimmed)
}

/// Decodes URL `+` and `%20` spaces into plain spaces.
pub fn decode_url_query_value(encoded: &str) -> String {
    encoded.replace('+', " ").replace("%20", " ")
}

/// Percent-encodes special characters in URL query parameter values.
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
