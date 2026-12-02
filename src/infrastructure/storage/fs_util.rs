//! Shared filesystem, atomic JSON persistence, path safety, and extension helpers.

use anyhow::{Result, anyhow};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Returns the user's home directory (`USERPROFILE` on Windows, `HOME` on Unix).
pub fn get_home_dir() -> Option<PathBuf> {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
}

/// Ensures that the parent directory for a target file path exists on disk.
pub fn ensure_parent_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

/// Case-insensitive file extension check (e.g., `has_extension_ci(path, "mkv")`).
pub fn has_extension_ci(path: &Path, expected_ext: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(expected_ext.trim_start_matches('.')))
}

/// Returns the centralized application data directory (`~/.dvd-ripper` or `%USERPROFILE%\.dvd-ripper`).
pub fn get_app_data_dir() -> PathBuf {
    get_home_dir()
        .map(|h| h.join(".dvd-ripper"))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Resolves a file path inside the centralized application data directory.
pub fn get_app_file_path(filename: &str) -> PathBuf {
    get_app_data_dir().join(filename)
}

/// Returns the default persistent log file path inside the centralized application data directory.
pub fn get_default_log_file_path() -> PathBuf {
    get_app_file_path("dvd-ripper.log")
}

/// Returns a sensible default directory for ripped media across operating systems.
pub fn get_default_rip_output_dir() -> PathBuf {
    if let Some(home_path) = get_home_dir() {
        let videos = home_path.join("Videos");
        if videos.exists() {
            return videos.join("DVD Rips");
        }
        let movies = home_path.join("Movies");
        if movies.exists() {
            return movies.join("DVD Rips");
        }
        return videos.join("DVD Rips");
    }
    PathBuf::from("DVD Rips")
}

/// Writes content atomically to a file by writing to a sibling temporary file and renaming.
pub fn atomic_write_file(path: &Path, content: impl AsRef<[u8]>) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let tmp_file = path.with_extension(format!("tmp_{}", std::process::id()));
    std::fs::write(&tmp_file, content)?;
    std::fs::rename(&tmp_file, path)?;
    Ok(())
}

/// Loads and deserializes a JSON file from disk into a typed data structure.
pub fn load_json_file<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    if !path.exists() {
        return None;
    }
    let content = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

/// Serializes a typed data structure to pretty JSON and writes atomically to disk.
pub fn save_json_file<T: serde::Serialize>(path: &Path, data: &T) -> Result<()> {
    let json = serde_json::to_string_pretty(data)?;
    atomic_write_file(path, json)?;
    Ok(())
}

/// Appends raw text content to a file, creating parent directories and the file if needed.
pub fn append_file_content(path: &Path, content: &str) -> Result<()> {
    ensure_parent_dir(path)?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(content.as_bytes())?;
    Ok(())
}

/// Appends a timestamped log line to the specified plain text log file.
pub fn append_to_log_file(log_path: &Path, line: &str) -> Result<()> {
    let formatted = format!("[{}] {}\n", crate::domain::naming::now_timestamp_str(), line);
    append_file_content(log_path, &formatted)
}

/// Validates whether a filename string is safe from path traversal, separators, control chars, and Windows reserved names.
pub fn is_safe_filename(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.starts_with('.')
        || trimmed.chars().any(|c| c.is_control())
    {
        return false;
    }
    let upper = trimmed.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or(&upper);
    const RESERVED: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    !RESERVED.contains(&stem)
}

fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path.to_path_buf()
    }
}

/// Validates that `target` stays strictly contained within `base` directory bounds.
pub fn ensure_path_contained(base: &Path, target: &Path) -> Result<PathBuf> {
    for component in target.components() {
        if matches!(component, std::path::Component::ParentDir) {
            return Err(anyhow!(
                "Path Traversal Safeguard Triggered: Target path '{}' contains '..' traversal segment.",
                target.display()
            ));
        }
    }

    let target_str = target.to_string_lossy();
    if target_str.chars().any(|c| c.is_control()) {
        return Err(anyhow!(
            "Path Security Safeguard Triggered: Target path '{}' contains non-printable control characters.",
            target.display()
        ));
    }

    if target_str.contains("/..")
        || target_str.contains("\\..")
        || target_str.contains("../")
        || target_str.contains("..\\")
    {
        return Err(anyhow!(
            "Path Traversal Safeguard Triggered: Target path '{}' attempts to escape base directory bounds.",
            target.display()
        ));
    }

    let base_canonical = if base.exists() {
        base.canonicalize().unwrap_or_else(|_| base.to_path_buf())
    } else {
        base.to_path_buf()
    };

    let full_target = if target.is_absolute() {
        target.to_path_buf()
    } else {
        base_canonical.join(target)
    };

    let norm_base = strip_verbatim_prefix(&base_canonical);
    let mut ancestor = full_target.as_path();
    while !ancestor.exists() && ancestor.parent().is_some() {
        ancestor = ancestor.parent().unwrap();
    }

    if ancestor.exists() {
        let ancestor_canonical = ancestor
            .canonicalize()
            .unwrap_or_else(|_| ancestor.to_path_buf());
        let norm_ancestor = strip_verbatim_prefix(&ancestor_canonical);
        if !norm_ancestor.starts_with(&norm_base) {
            return Err(anyhow!(
                "Path Traversal Safeguard Triggered: Target path '{}' escapes base directory bounds '{}'.",
                full_target.display(),
                base.display()
            ));
        }
    }

    Ok(full_target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_has_extension_ci() {
        assert!(has_extension_ci(Path::new("movie.MKV"), "mkv"));
        assert!(has_extension_ci(Path::new("movie.mkv"), ".MKV"));
        assert!(!has_extension_ci(Path::new("movie.mp4"), "mkv"));
        assert!(!has_extension_ci(Path::new("no_ext"), "mkv"));
    }

    #[test]
    fn test_is_safe_filename() {
        assert!(is_safe_filename("Movie_2026.mkv"));
        assert!(!is_safe_filename("../escape"));
        assert!(!is_safe_filename("CON.txt"));
        assert!(!is_safe_filename(".hidden"));
        assert!(!is_safe_filename("bad\x00name"));
    }
}
