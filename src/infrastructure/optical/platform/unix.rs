//! Unix / Linux optical drive platform implementation using POSIX block devices and `eject`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "windows"))]
use std::process::Command;

/// Scans standard Linux optical drive block device paths (`/dev/sr*`, `/dev/cdrom`, `/dev/dvd`),
/// deduplicating symlinks (e.g. `/dev/cdrom` -> `/dev/sr0`) via canonical path resolution.
pub fn detect_drives() -> Vec<PathBuf> {
    let candidates = ["/dev/sr0", "/dev/sr1", "/dev/sr2", "/dev/cdrom", "/dev/dvd"];
    let mut seen_canonical = HashSet::new();
    let mut detected = Vec::new();
    for candidate in candidates {
        let p = Path::new(candidate);
        if p.exists() {
            let canonical = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            if seen_canonical.insert(canonical) {
                detected.push(p.to_path_buf());
            }
        }
    }
    detected
}

/// Automatically detects the primary Linux optical drive.
pub fn auto_detect_primary() -> Option<PathBuf> {
    let candidates = ["/dev/sr0", "/dev/cdrom", "/dev/dvd", "/dev/sr1"];
    candidates
        .iter()
        .map(Path::new)
        .find(|p| p.exists())
        .map(Path::to_path_buf)
}

/// Ejects optical tray on Linux using `eject <device>`.
pub fn eject_tray(drive_path: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        let _ = drive_path;
        true
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new("eject")
            .arg("--")
            .arg(drive_path)
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// Closes optical tray on Linux using `eject -t <device>`.
pub fn close_tray(drive_path: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        let _ = drive_path;
        true
    }
    #[cfg(not(target_os = "windows"))]
    {
        Command::new("eject")
            .args(["-t", "--"])
            .arg(drive_path)
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// Requests optical drive motor spindown on Linux without locking the hardware eject button.
///
/// Uses `sg_start --stop` when available; otherwise performs a safe no-op returning `true`.
pub fn spindown(drive_path: &Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        let _ = drive_path;
        true
    }
    #[cfg(not(target_os = "windows"))]
    {
        if crate::infrastructure::system::command_exists("sg_start") {
            Command::new("sg_start")
                .arg("--stop")
                .arg(drive_path)
                .status()
                .is_ok_and(|s| s.success())
        } else {
            let _ = drive_path;
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unix_platform_detection_never_panics() {
        let _ = detect_drives();
        let _ = auto_detect_primary();
        #[cfg(target_os = "windows")]
        {
            let dummy = Path::new("/dev/sr0");
            assert!(eject_tray(dummy));
            assert!(close_tray(dummy));
            assert!(spindown(dummy));
        }
    }
}
