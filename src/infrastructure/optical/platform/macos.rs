//! macOS optical drive platform implementation using `drutil` and mounted `/Volumes` inspection.

use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Command;

/// Parses `drutil list` output to extract attached optical drive indices (1-based).
#[cfg(any(test, target_os = "macos"))]
pub(crate) fn parse_drutil_drive_indices(output: &str) -> Vec<u32> {
    let mut indices = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(first_tok) = trimmed.split_whitespace().next()
            && let Ok(idx) = first_tok.parse::<u32>()
            && idx > 0
        {
            indices.push(idx);
        }
    }
    indices
}

/// Scans attached optical drives on macOS by checking mounted `/Volumes/*` containing optical
/// disc structures (`VIDEO_TS`, `BDMV`) rather than blindly probing internal `/dev/disk1..2` SSDs.
pub fn detect_drives() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let mut detected = Vec::new();
        if let Ok(entries) = std::fs::read_dir("/Volumes") {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.join("VIDEO_TS").exists()
                    || path.join("video_ts").exists()
                    || path.join("BDMV").exists()
                {
                    detected.push(path);
                }
            }
        }
        if detected.is_empty()
            && let Ok(out) = Command::new("drutil").arg("list").output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for idx in parse_drutil_drive_indices(&text) {
                detected.push(PathBuf::from(format!("drutil:{}", idx)));
            }
        }
        detected
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

/// Automatically detects primary optical drive on macOS.
pub fn auto_detect_primary() -> Option<PathBuf> {
    detect_drives().into_iter().next()
}

#[cfg(target_os = "macos")]
fn extract_drutil_drive_arg(drive_path: &Path) -> Option<String> {
    let s = drive_path.to_string_lossy();
    let trimmed = s.trim();
    if let Some(idx) = trimmed.strip_prefix("drutil:") {
        if !idx.is_empty() && idx.bytes().all(|b| b.is_ascii_digit()) {
            return Some(idx.to_string());
        }
    }
    None
}

/// Ejects optical tray on macOS using `drutil tray eject` (or `diskutil eject` for `/Volumes/*`).
pub fn eject_tray(drive_path: &Path) -> bool {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = drive_path;
        true
    }
    #[cfg(target_os = "macos")]
    {
        if drive_path.starts_with("/Volumes") {
            return Command::new("diskutil")
                .args(["eject"])
                .arg(drive_path)
                .status()
                .is_ok_and(|s| s.success());
        }
        let mut cmd = Command::new("drutil");
        if let Some(drive_idx) = extract_drutil_drive_arg(drive_path) {
            cmd.args(["-drive", &drive_idx]);
        }
        cmd.args(["tray", "eject"])
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// Closes optical tray on macOS using `drutil tray close`.
pub fn close_tray(drive_path: &Path) -> bool {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = drive_path;
        true
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("drutil");
        if let Some(drive_idx) = extract_drutil_drive_arg(drive_path) {
            cmd.args(["-drive", &drive_idx]);
        }
        cmd.args(["tray", "close"])
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// Motor spindown on macOS (non-blocking no-op; avoids indefinite blocking `drutil poll`).
pub fn spindown(_drive_path: &Path) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_macos_parse_drutil_drive_indices() {
        let sample = "   Vendor   Product           Rev \n1  APPLE    SUPERDRIVE        2.14\n2  LG       BD-RE WP50NB40    1.03\n";
        assert_eq!(parse_drutil_drive_indices(sample), vec![1, 2]);
        assert!(parse_drutil_drive_indices("No optical drives found.\n").is_empty());
        assert!(spindown(Path::new("/Volumes/DVD")));
    }
}
