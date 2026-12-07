//! Shared filesystem, atomic JSON persistence, path safety, and extension helpers.

use anyhow::{Result, anyhow};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static ATOMIC_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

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
#[must_use]
pub fn has_extension_ci(path: &Path, expected_ext: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(expected_ext.trim_start_matches('.')))
}

/// Returns the centralized application data directory following OS conventions, with automatic
/// backwards-compatible fallback to an existing legacy `~/.dvd-ripper` directory:
/// - **Linux/BSD:** `$XDG_DATA_HOME/dvd-ripper` or `$XDG_CONFIG_HOME/dvd-ripper` when set,
///   otherwise `~/.dvd-ripper` (if present) or `~/.local/share/dvd-ripper`.
/// - **macOS:** `~/Library/Application Support/dvd-ripper` (or existing `~/.dvd-ripper`).
/// - **Windows:** `%LOCALAPPDATA%\dvd-ripper` (or existing `%USERPROFILE%\.dvd-ripper`).
pub fn get_app_data_dir() -> PathBuf {
    // Explicit XDG override takes highest precedence on Unix platforms
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME")
            && !xdg_data.trim().is_empty()
        {
            return PathBuf::from(xdg_data.trim()).join("dvd-ripper");
        }
        if let Ok(xdg_cfg) = std::env::var("XDG_CONFIG_HOME")
            && !xdg_cfg.trim().is_empty()
        {
            return PathBuf::from(xdg_cfg.trim()).join("dvd-ripper");
        }
    }

    // Preserve existing legacy `~/.dvd-ripper` installations seamlessly
    if let Some(home) = get_home_dir() {
        let legacy = home.join(".dvd-ripper");
        if legacy.exists() {
            return legacy;
        }

        #[cfg(target_os = "macos")]
        {
            return home
                .join("Library")
                .join("Application Support")
                .join("dvd-ripper");
        }

        #[cfg(target_os = "windows")]
        {
            if let Ok(local_app_data) = std::env::var("LOCALAPPDATA")
                && !local_app_data.trim().is_empty()
            {
                return PathBuf::from(local_app_data.trim()).join("dvd-ripper");
            }
            return legacy;
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            return home.join(".local").join("share").join("dvd-ripper");
        }

        #[cfg(not(any(unix, target_os = "windows")))]
        {
            return legacy;
        }
    }

    PathBuf::from(".")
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
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Ok(xdg_videos) = std::env::var("XDG_VIDEOS_DIR")
        && !xdg_videos.trim().is_empty()
    {
        return PathBuf::from(xdg_videos.trim()).join("DVD Rips");
    }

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

fn build_unique_sibling_tmp(path: &Path) -> PathBuf {
    let seq = ATOMIC_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let tmp_name = format!(".{}.{}.{}.tmp", file_name, std::process::id(), seq);
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    }
}

fn atomic_write_file_inner(
    path: &Path,
    content: &[u8],
    private_permissions: bool,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        if private_permissions {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }

    let tmp_file = build_unique_sibling_tmp(path);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    if private_permissions {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }

    let write_res = (|| -> std::io::Result<()> {
        let mut file = opts.open(&tmp_file)?;
        file.write_all(content)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_file);
        return Err(err);
    }

    #[cfg(not(unix))]
    let _ = private_permissions;

    if let Err(err) = std::fs::rename(&tmp_file, path) {
        let _ = std::fs::remove_file(&tmp_file);
        return Err(err);
    }
    Ok(())
}

/// Writes content atomically to a file via a unique sibling temp file, `sync_all`, and rename.
pub fn atomic_write_file(path: &Path, content: impl AsRef<[u8]>) -> std::io::Result<()> {
    atomic_write_file_inner(path, content.as_ref(), false)
}

/// Writes sensitive content (e.g., configuration with API keys) atomically with restricted
/// owner-only permissions (`0o600` on Unix).
pub fn atomic_write_private_file(path: &Path, content: impl AsRef<[u8]>) -> std::io::Result<()> {
    atomic_write_file_inner(path, content.as_ref(), true)
}

/// Maximum size of local JSON state files read into memory (16 MiB).
pub const MAX_LOCAL_JSON_BYTES: usize = 16 * 1024 * 1024;
/// Maximum size of local configuration files read into memory (1 MiB).
pub const MAX_CONFIG_FILE_BYTES: usize = 1024 * 1024;

/// Reads a regular file into memory while enforcing a hard `max_bytes` cap to prevent OOM
/// from oversized files or special files (FIFOs, device nodes).
pub fn read_file_capped(path: &Path, max_bytes: usize) -> Result<Vec<u8>> {
    use std::io::Read;

    let meta = std::fs::metadata(path)
        .map_err(|e| anyhow!("Failed to stat '{}': {}", path.display(), e))?;
    if !meta.is_file() {
        return Err(anyhow!(
            "Refusing to read non-regular file '{}'",
            path.display()
        ));
    }
    if meta.len() > max_bytes as u64 {
        return Err(anyhow!(
            "File '{}' ({} bytes) exceeds maximum allowed size ({} bytes)",
            path.display(),
            meta.len(),
            max_bytes
        ));
    }
    let file = std::fs::File::open(path)
        .map_err(|e| anyhow!("Failed to open '{}': {}", path.display(), e))?;
    let mut buf = Vec::with_capacity((meta.len() as usize).min(max_bytes));
    let mut limited = file.take((max_bytes as u64).saturating_add(1));
    limited.read_to_end(&mut buf)?;
    if buf.len() > max_bytes {
        return Err(anyhow!(
            "File '{}' exceeded maximum allowed size ({} bytes) during read",
            path.display(),
            max_bytes
        ));
    }
    Ok(buf)
}

/// Reads a regular UTF-8 text file into memory while enforcing a hard `max_bytes` cap.
pub fn read_to_string_capped(path: &Path, max_bytes: usize) -> Result<String> {
    let bytes = read_file_capped(path, max_bytes)?;
    String::from_utf8(bytes)
        .map_err(|e| anyhow!("File '{}' is not valid UTF-8: {}", path.display(), e))
}

/// Loads and deserializes a JSON file from disk into a typed data structure (size-capped).
pub fn load_json_file<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    if !path.exists() {
        return None;
    }
    let content = read_to_string_capped(path, MAX_LOCAL_JSON_BYTES).ok()?;
    serde_json::from_str(&content).ok()
}

/// Loads and deserializes a JSON file, distinguishing a missing file (`Ok(None)`) from
/// I/O, size-cap, or JSON syntax corruption (`Err`).
pub fn load_json_file_strict<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    if !path.exists() {
        return Ok(None);
    }
    let content = read_to_string_capped(path, MAX_LOCAL_JSON_BYTES)?;
    let parsed = serde_json::from_str(&content)
        .map_err(|e| anyhow!("Corrupt JSON file '{}': {}", path.display(), e))?;
    Ok(Some(parsed))
}

/// Serializes a typed data structure to pretty JSON and writes atomically to disk.
pub fn save_json_file<T: serde::Serialize>(path: &Path, data: &T) -> Result<()> {
    let json = serde_json::to_string_pretty(data)?;
    atomic_write_file(path, json)?;
    Ok(())
}

/// Appends raw text content to a file, creating parent directories and the file if needed.
/// Refuses to follow symbolic links at `path` to prevent symlink overwrite attacks.
pub fn append_file_content(path: &Path, content: &str) -> Result<()> {
    ensure_parent_dir(path)?;
    if let Ok(meta) = std::fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(anyhow!(
            "Refusing to append to symbolic link '{}'",
            path.display()
        ));
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = opts.open(path)?;
    file.write_all(content.as_bytes())?;
    Ok(())
}

/// Appends a timestamped log line to the specified plain text log file.
pub fn append_to_log_file(log_path: &Path, line: &str) -> Result<()> {
    let formatted = format!(
        "[{}] {}\n",
        crate::domain::naming::now_timestamp_str(),
        line
    );
    append_file_content(log_path, &formatted)
}

/// Validates whether a filename string is safe from path traversal, separators, control chars, and Windows reserved names.
#[must_use]
pub fn is_safe_filename(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains(':')
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || trimmed.chars().any(|c| c.is_control())
    {
        return false;
    }
    !crate::domain::value_objects::sanitized_name::is_windows_reserved_name(trimmed)
}

fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(unc_rest) = s
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| s.strip_prefix(r"\\?\unc\"))
    {
        PathBuf::from(format!(r"\\{}", unc_rest))
    } else if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path.to_path_buf()
    }
}

fn path_starts_with_platform(path: &Path, base: &Path) -> bool {
    #[cfg(windows)]
    {
        let p_comps: Vec<String> = path
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
            .collect();
        let b_comps: Vec<String> = base
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
            .collect();
        p_comps.len() >= b_comps.len() && p_comps[..b_comps.len()] == b_comps[..]
    }
    #[cfg(not(windows))]
    {
        path.starts_with(base)
    }
}

fn has_ntfs_ads_or_device_prefix(raw: &str) -> bool {
    if raw.starts_with(r"\\.\") || raw.starts_with(r"\\?\") {
        return true;
    }
    // Reject colons outside a leading Windows drive prefix (`C:\...` or `C:/...`).
    let bytes = raw.as_bytes();
    let start_idx = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        2
    } else {
        0
    };
    raw[start_idx..].contains(':')
}

/// Validates that `target` stays strictly contained within `base` directory bounds.
///
/// Fails closed if `target` contains traversal tokens, control characters, Windows device
/// prefixes/alternate data streams, or if no existing canonical ancestor falls within `base`.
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

    if has_ntfs_ads_or_device_prefix(&target_str) {
        return Err(anyhow!(
            "Path Security Safeguard Triggered: Target path '{}' contains forbidden device prefix or alternate data stream.",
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
        base.canonicalize().map_err(|e| {
            anyhow!(
                "Path Security Safeguard Triggered: Failed to canonicalize base directory '{}': {}",
                base.display(),
                e
            )
        })?
    } else {
        // Walk up to nearest existing ancestor for non-existent base dirs so containment still resolves symlinks.
        let mut base_ancestor = base;
        let mut suffix_parts = Vec::new();
        while !base_ancestor.exists() {
            if let Some(name) = base_ancestor.file_name() {
                suffix_parts.push(name.to_os_string());
            }
            let Some(parent) = base_ancestor.parent() else {
                break;
            };
            if parent.as_os_str().is_empty() {
                break;
            }
            base_ancestor = parent;
        }
        if base_ancestor.exists() {
            let mut resolved = base_ancestor.canonicalize().map_err(|e| {
                anyhow!(
                    "Path Security Safeguard Triggered: Failed to canonicalize base ancestor '{}': {}",
                    base_ancestor.display(),
                    e
                )
            })?;
            for part in suffix_parts.into_iter().rev() {
                resolved.push(part);
            }
            resolved
        } else {
            base.to_path_buf()
        }
    };

    let full_target = if target.is_absolute() {
        target.to_path_buf()
    } else {
        base_canonical.join(target)
    };

    let norm_base = strip_verbatim_prefix(&base_canonical);
    let mut ancestor = full_target.as_path();
    while !ancestor.exists() {
        let Some(parent) = ancestor.parent() else {
            break;
        };
        if parent == ancestor {
            break;
        }
        ancestor = parent;
    }

    if !ancestor.exists() {
        return Err(anyhow!(
            "Path Traversal Safeguard Triggered: Target path '{}' has no resolvable ancestor within '{}'.",
            full_target.display(),
            base.display()
        ));
    }

    let ancestor_canonical = ancestor.canonicalize().map_err(|e| {
        anyhow!(
            "Path Security Safeguard Triggered: Failed to canonicalize target ancestor '{}': {}",
            ancestor.display(),
            e
        )
    })?;
    let norm_ancestor = strip_verbatim_prefix(&ancestor_canonical);

    // If `base` exists, every existing target ancestor must either be `norm_base` or beneath it.
    // If `base` itself does not exist yet, verify the full logical normalized target starts with `norm_base`.
    let norm_full_target = if full_target.exists() {
        strip_verbatim_prefix(&full_target.canonicalize()?)
    } else {
        let rel_tail = full_target.strip_prefix(ancestor).unwrap_or(Path::new(""));
        norm_ancestor.join(rel_tail)
    };

    if !path_starts_with_platform(&norm_full_target, &norm_base) {
        return Err(anyhow!(
            "Path Traversal Safeguard Triggered: Target path '{}' escapes base directory bounds '{}'.",
            full_target.display(),
            base.display()
        ));
    }

    Ok(norm_full_target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::TestTempDir;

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
        assert!(!is_safe_filename("trailing."));
        assert!(!is_safe_filename("file:ads"));
        assert!(!is_safe_filename("bad\x00name"));
    }

    #[test]
    fn test_strip_verbatim_unc_prefix() {
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\UNC\server\share\dir")),
            PathBuf::from(r"\\server\share\dir")
        );
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\C:\Media")),
            PathBuf::from(r"C:\Media")
        );
    }

    #[test]
    fn test_ensure_path_contained_blocks_escapes_and_ads() {
        let dir = TestTempDir::new("containment");
        let ok = ensure_path_contained(dir.path(), Path::new("Movies/Test/Test.mkv"));
        assert!(ok.is_ok());

        assert!(ensure_path_contained(dir.path(), Path::new("../escape.mkv")).is_err());
        assert!(ensure_path_contained(dir.path(), Path::new("movie.mkv:secret")).is_err());
        assert!(ensure_path_contained(dir.path(), Path::new(r"\\.\PhysicalDrive0")).is_err());
        #[cfg(windows)]
        assert!(
            ensure_path_contained(dir.path(), Path::new(r"\\nonexistent-host-xyz\share\a.mkv"))
                .is_err()
        );
        #[cfg(not(windows))]
        assert!(ensure_path_contained(dir.path(), Path::new("/etc/passwd")).is_err());
    }

    #[test]
    fn test_atomic_write_file_concurrent_threads() {
        let dir = TestTempDir::new("atomic_concurrent");
        let handles: Vec<_> = (0..8)
            .map(|i| {
                let p = dir.file(&format!("out_{}.json", i));
                std::thread::spawn(move || {
                    for iter in 0..5 {
                        atomic_write_file(&p, format!(r#"{{"i":{},"iter":{}}}"#, i, iter)).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert!(dir.file("out_7.json").exists());
    }

    #[test]
    fn test_read_file_capped_enforces_size_limit_and_regular_file() {
        let dir = TestTempDir::new("capped_read");
        let file = dir.file("sample.bin");
        std::fs::write(&file, vec![b'x'; 256]).unwrap();

        assert_eq!(read_file_capped(&file, 256).unwrap().len(), 256);
        assert!(read_file_capped(&file, 128).is_err());
        assert!(read_file_capped(dir.path(), 1024).is_err());
    }
}
