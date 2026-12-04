//! Single Responsibility (SRP/SOLID): Pure domain value object and logic for filesystem-safe naming.

/// Windows reserved device filenames (case-insensitive, with or without extension).
const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Returns `true` if the stem (before the first `.`) matches a Windows reserved device name.
#[must_use]
pub fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim();
    WINDOWS_RESERVED_NAMES
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(stem))
}

/// Sanitizes a string to make it safe for filesystem folders and file names across all operating systems.
///
/// Strips illegal characters (`:`, `\`, `/`, `*`, `?`, `"`, `<`, `>`, `|`), control characters,
/// collapses excessive whitespace in a single pass, removes `..` traversal sequences and
/// leading/trailing dots, and prefixes Windows reserved device names (`CON`, `NUL`, `COM1`, etc.)
/// with an underscore.
#[must_use]
pub fn sanitize_filename(name: &str) -> String {
    let mut result = String::with_capacity(name.len());
    let mut pending_space = false;

    for raw in name.chars() {
        let mapped = match raw {
            ':' => ' ',
            '\\' | '/' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => ' ',
            c => c,
        };
        if mapped.is_whitespace() {
            if !result.is_empty() {
                pending_space = true;
            }
        } else {
            if pending_space {
                result.push(' ');
                pending_space = false;
            }
            result.push(mapped);
        }
    }

    // Strip leading/trailing dots and spaces first, then neutralize internal `..` traversal sequences.
    let mut cleaned = result
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_string();
    while cleaned.contains("..") {
        cleaned = cleaned.replace("..", "_");
    }
    cleaned = cleaned
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_string();

    if !cleaned.is_empty() && is_windows_reserved_name(&cleaned) {
        cleaned.insert(0, '_');
    }

    cleaned
}

/// An immutable, validated sanitized string suitable for file and directory names.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct SanitizedName(String);

impl SanitizedName {
    /// Creates a new [`SanitizedName`] by sanitizing `raw` for safe cross-platform filesystem use.
    #[must_use]
    pub fn new(raw: &str) -> Self {
        Self(sanitize_filename(raw))
    }

    /// Borrows the sanitized string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Consumes the wrapper and returns the inner [`String`].
    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl AsRef<str> for SanitizedName {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for SanitizedName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_filename() {
        assert_eq!(
            sanitize_filename("The Matrix: Reloaded"),
            "The Matrix Reloaded"
        );
        assert_eq!(
            sanitize_filename("A/B\\C*D?E\"F<G>H|I"),
            "A_B_C_D_E_F_G_H_I"
        );
        assert_eq!(sanitize_filename("  Extra   Spaces  "), "Extra Spaces");
    }

    #[test]
    fn test_sanitize_filename_blocks_traversal_and_reserved_names() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "___etc_passwd");
        assert_eq!(sanitize_filename("CON"), "_CON");
        assert_eq!(sanitize_filename("nul.txt"), "_nul.txt");
        assert_eq!(sanitize_filename("COM1"), "_COM1");
        assert_eq!(sanitize_filename("...hidden..."), "hidden");
        assert_eq!(sanitize_filename("Dr. Strangelove."), "Dr. Strangelove");
        assert_eq!(sanitize_filename("bad\x00name\x1f"), "bad name");
    }

    #[test]
    fn test_sanitized_name_value_object() {
        let name = SanitizedName::new("Movie: Special Edition");
        assert_eq!(name.as_str(), "Movie Special Edition");
        assert_eq!(name.to_string(), "Movie Special Edition");
    }
}
