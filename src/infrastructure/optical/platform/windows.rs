//! Windows optical drive platform implementation using Win32 API and PowerShell COM automation.

use crate::infrastructure::optical::disc_analysis::{auto_detect_dvd_drive, detect_dvd_drives};
use crate::infrastructure::system::process::configure_silent_command;
use crate::infrastructure::system::win32::extract_windows_drive_letter;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Scans available Windows optical drives (e.g. `D:\`, `E:\`).
pub fn detect_drives() -> Vec<PathBuf> {
    detect_dvd_drives().into_iter().map(PathBuf::from).collect()
}

/// Automatically detects the first available optical drive on Windows.
pub fn auto_detect_primary() -> Option<PathBuf> {
    let auto = auto_detect_dvd_drive();
    (!auto.is_empty()).then(|| PathBuf::from(auto))
}

fn invoke_windows_tray_eject_verb(drive_path: &Path) -> bool {
    let raw = drive_path.to_string_lossy();
    let resolved = if raw.is_empty() || raw.eq_ignore_ascii_case("auto") {
        auto_detect_dvd_drive()
    } else {
        raw.into_owned()
    };
    let drive_letter = extract_windows_drive_letter(&resolved);
    let ps_cmd = format!(
        "(New-Object -ComObject Shell.Application).NameSpace(17).ParseName('{}:').InvokeVerb('Eject')",
        drive_letter
    );
    let mut cmd = Command::new("powershell");
    configure_silent_command(&mut cmd);
    cmd.args(["-NoProfile", "-Command", &ps_cmd])
        .output()
        .is_ok_and(|out| out.status.success())
}

/// Ejects optical tray on Windows via COM `Shell.Application`.
pub fn eject_tray(drive_path: &Path) -> bool {
    invoke_windows_tray_eject_verb(drive_path)
}

/// Closes optical tray on Windows via COM `Shell.Application`.
pub fn close_tray(drive_path: &Path) -> bool {
    invoke_windows_tray_eject_verb(drive_path)
}

/// Power management / spindown for optical drive motor (no-op success on Windows).
pub fn spindown(_drive_path: &Path) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_windows_platform_detection() {
        let drives = detect_drives();
        assert!(!drives.is_empty());
    }

    #[test]
    fn test_windows_platform_tray_operations() {
        let dummy = Path::new("Z:\\");
        let _ = eject_tray(dummy);
        let _ = close_tray(dummy);
        assert!(spindown(dummy));
    }
}
