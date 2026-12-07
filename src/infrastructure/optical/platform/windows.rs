//! Windows optical drive platform implementation using native Win32 Storage IOCTLs.

use crate::infrastructure::optical::disc_analysis::{auto_detect_dvd_drive, detect_dvd_drives};
use std::path::{Path, PathBuf};

/// Scans available Windows optical drives (e.g. `D:\`, `E:\`).
pub fn detect_drives() -> Vec<PathBuf> {
    detect_dvd_drives().into_iter().map(PathBuf::from).collect()
}

/// Automatically detects the first available optical drive on Windows.
pub fn auto_detect_primary() -> Option<PathBuf> {
    let auto = auto_detect_dvd_drive();
    (!auto.is_empty()).then(|| PathBuf::from(auto))
}

/// Extracts an explicit ASCII Windows drive letter from `drive_path`, resolving `"auto"` or empty
/// strings through `auto_detect_dvd_drive()`. Returns `None` if no valid drive letter is present.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn resolve_windows_drive_letter(drive_path: &Path) -> Option<char> {
    let raw = drive_path.to_string_lossy();
    let trimmed = raw.trim();
    let resolved = if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        auto_detect_dvd_drive()
    } else {
        trimmed.to_string()
    };
    let clean = resolved
        .trim_start_matches(r"\\.\")
        .trim_start_matches(r"\\?\");
    let first = clean.chars().next()?;
    if first.is_ascii_alphabetic() && (clean.len() == 1 || clean.as_bytes().get(1) == Some(&b':')) {
        Some(first.to_ascii_uppercase())
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
fn send_storage_media_ioctl(drive_path: &Path, ioctl_code: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::core::PCWSTR;

    let Some(drive_letter) = resolve_windows_drive_letter(drive_path) else {
        return false;
    };
    let raw_device = format!(r"\\.\{}:", drive_letter);
    let device_wide = crate::infrastructure::system::win32::to_wide_null(&raw_device);

    // SAFETY: `device_wide` is a NUL-terminated UTF-16 vector valid for `CreateFileW`,
    // `DeviceIoControl` passes no input/output buffers with a valid `bytes_returned` out-pointer,
    // and `handle` is closed unconditionally before returning.
    unsafe {
        let Ok(handle) = CreateFileW(
            PCWSTR::from_raw(device_wide.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            HANDLE::default(),
        ) else {
            return false;
        };

        let mut bytes_returned = 0u32;
        let ok = DeviceIoControl(
            handle,
            ioctl_code,
            None,
            0,
            None,
            0,
            Some(&mut bytes_returned),
            None,
        )
        .is_ok();

        let _ = CloseHandle(handle);
        ok
    }
}

#[cfg(not(target_os = "windows"))]
fn send_storage_media_ioctl(_drive_path: &Path, _ioctl_code: u32) -> bool {
    false
}

/// Ejects optical tray on Windows via native Win32 `IOCTL_STORAGE_EJECT_MEDIA`.
pub fn eject_tray(drive_path: &Path) -> bool {
    const IOCTL_STORAGE_EJECT_MEDIA: u32 = 0x002D_4808;
    send_storage_media_ioctl(drive_path, IOCTL_STORAGE_EJECT_MEDIA)
}

/// Closes (loads) optical tray on Windows via native Win32 `IOCTL_STORAGE_LOAD_MEDIA`.
pub fn close_tray(drive_path: &Path) -> bool {
    const IOCTL_STORAGE_LOAD_MEDIA: u32 = 0x002D_480C;
    send_storage_media_ioctl(drive_path, IOCTL_STORAGE_LOAD_MEDIA)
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
    fn test_windows_platform_drive_letter_resolution_and_spindown() {
        assert_eq!(resolve_windows_drive_letter(Path::new("E:\\")), Some('E'));
        assert_eq!(resolve_windows_drive_letter(Path::new("d:")), Some('D'));
        assert_eq!(
            resolve_windows_drive_letter(Path::new(r"\\.\F:")),
            Some('F')
        );
        assert_eq!(resolve_windows_drive_letter(Path::new("/dev/sr0")), None);
        assert!(spindown(Path::new("Z:\\")));
    }
}
