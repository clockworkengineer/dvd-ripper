//! Shared Windows FFI wide-string and raw drive path helpers.

#[cfg(target_os = "windows")]
use std::ffi::OsStr;

/// Encodes an [`OsStr`] into a null-terminated UTF-16 buffer suitable for Win32 `*W` APIs.
#[cfg(target_os = "windows")]
pub fn to_wide_null(s: impl AsRef<OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// Extracts the uppercase ASCII drive letter from a Windows path (e.g. `"D:\\"`, `"d:"`, `"\\\\.\\E:"`),
/// falling back to `'D'` if none is present.
pub fn extract_windows_drive_letter(path: &str) -> char {
    let trimmed = path.trim();
    let stripped = trimmed
        .strip_prefix(r"\\.\")
        .or_else(|| trimmed.strip_prefix(r"\\?\"))
        .unwrap_or(trimmed);
    stripped
        .chars()
        .next()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or('D')
}

/// Formats a raw Win32 volume device path (`\\.\X:`) from a drive path or letter.
pub fn format_raw_device_path(path: &str) -> String {
    format!(r"\\.\{}:", extract_windows_drive_letter(path))
}

/// Resolves a trusted Windows system binary inside `%SystemRoot%\System32` (avoiding PATH hijacking).
#[cfg(target_os = "windows")]
pub fn resolve_system32_tool(exe_name: &str) -> std::path::PathBuf {
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    if exe_name.eq_ignore_ascii_case("powershell.exe") {
        let full = std::path::PathBuf::from(&sys_root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        if full.exists() {
            return full;
        }
    }
    if exe_name.eq_ignore_ascii_case("explorer.exe") {
        let full = std::path::PathBuf::from(&sys_root).join("explorer.exe");
        if full.exists() {
            return full;
        }
    }
    let full = std::path::PathBuf::from(&sys_root)
        .join("System32")
        .join(exe_name);
    if full.exists() {
        full
    } else {
        std::path::PathBuf::from(exe_name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_windows_drive_letter_and_raw_device_path() {
        assert_eq!(extract_windows_drive_letter("D:\\"), 'D');
        assert_eq!(extract_windows_drive_letter("  e: "), 'E');
        assert_eq!(extract_windows_drive_letter(r"\\.\f:"), 'F');
        assert_eq!(extract_windows_drive_letter(r"\\?\g:\VIDEO_TS"), 'G');
        // Non-alphabetic or empty falls back to 'D'
        assert_eq!(extract_windows_drive_letter(""), 'D');
        assert_eq!(extract_windows_drive_letter("123"), 'D');

        assert_eq!(format_raw_device_path("e:\\"), r"\\.\E:");
        assert_eq!(format_raw_device_path(r"\\.\h:"), r"\\.\H:");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn test_to_wide_null_and_resolve_system32_tool() {
        let wide = to_wide_null("AB");
        assert_eq!(wide, vec![b'A' as u16, b'B' as u16, 0]);

        let ps = resolve_system32_tool("powershell.exe");
        assert!(
            ps.to_string_lossy()
                .to_ascii_lowercase()
                .ends_with("powershell.exe")
        );

        let cmd = resolve_system32_tool("cmd.exe");
        assert!(
            cmd.to_string_lossy()
                .to_ascii_lowercase()
                .ends_with("cmd.exe")
        );

        let nonexistent = resolve_system32_tool("definitely_nonexistent_sys32_tool_xyz.exe");
        assert_eq!(
            nonexistent,
            std::path::PathBuf::from("definitely_nonexistent_sys32_tool_xyz.exe")
        );
    }
}
