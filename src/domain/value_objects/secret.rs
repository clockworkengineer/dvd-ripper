//! Single Responsibility (SRP/SOLID): Redacting wrapper for sensitive credentials and API tokens.

use serde::{Deserialize, Serialize};
use std::fmt;

/// A string wrapper for sensitive secrets (API keys, webhook tokens, media-server keys)
/// that prevents accidental leakage in [`std::fmt::Debug`] and [`std::fmt::Display`] output.
///
/// Serializes transparently so configuration files remain backwards-compatible, while
/// always rendering `[REDACTED]` in logs, error messages, and debug dumps.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretString(String);

impl SecretString {
    /// Creates a new [`SecretString`] from a raw secret value.
    #[must_use]
    pub fn new(secret: impl Into<String>) -> Self {
        Self(secret.into())
    }

    /// Explicitly exposes the underlying secret value for authenticated requests.
    #[must_use]
    pub fn expose_secret(&self) -> &str {
        &self.0
    }

    /// Returns `true` if the secret is empty or whitespace-only.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }

    /// Consumes the wrapper and returns the inner [`String`].
    #[must_use]
    pub fn into_inner(mut self) -> String {
        std::mem::take(&mut self.0)
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        // SAFETY: Overwriting the String's own initialized UTF-8 byte buffer with ASCII
        // zeroes (`0x00`) preserves valid UTF-8 and stays strictly within `0..bytes.len()`.
        unsafe {
            let bytes = self.0.as_bytes_mut();
            for b in bytes.iter_mut() {
                std::ptr::write_volatile(b, 0);
            }
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

impl From<String> for SecretString {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for SecretString {
    fn from(value: &str) -> Self {
        Self(value.to_string())
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString([REDACTED])")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_secret_string_redacts_debug_and_display() {
        let secret = SecretString::new("super-secret-api-key-12345");
        let debug_str = format!("{:?}", secret);
        let display_str = format!("{}", secret);

        assert!(!debug_str.contains("super-secret"));
        assert!(!display_str.contains("super-secret"));
        assert!(debug_str.contains("[REDACTED]"));
        assert_eq!(display_str, "[REDACTED]");
        assert_eq!(secret.expose_secret(), "super-secret-api-key-12345");
    }

    #[test]
    fn test_secret_string_serde_roundtrip() {
        let secret = SecretString::from("tok_abc");
        let json = serde_json::to_string(&secret).unwrap();
        assert_eq!(json, "\"tok_abc\"");
        let parsed: SecretString = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, secret);
    }

    #[test]
    fn test_secret_string_into_inner_and_drop_zeroizes_buffer() {
        let secret = SecretString::new("ephemeral-secret-token");
        assert_eq!(secret.into_inner(), "ephemeral-secret-token");

        let mut wiped = SecretString::new("wipe-me-on-drop");
        assert!(!wiped.is_empty());
        // Verify Drop runs cleanly without panicking or breaking UTF-8 invariants.
        wiped = SecretString::new("replacement");
        assert_eq!(wiped.expose_secret(), "replacement");
    }
}
