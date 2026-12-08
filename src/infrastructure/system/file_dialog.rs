//! Native file dialogs and OS shell file/folder openers.

use crate::domain::ports::dialogs::FileDialogService;
use crate::infrastructure::storage::fs_util::ensure_parent_dir;
use std::path::{Path, PathBuf};

/// Spawns a detached OS shell command and reaps its exit status on a background thread
/// so Unix systems never accumulate zombie child processes.
fn spawn_and_reap(mut cmd: std::process::Command) {
    if let Ok(mut child) = cmd.spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// Checks whether `path` is a safe local document, configuration, log, or media file
/// to pass to an OS default application opener (`ShellExecuteW`, `open`, or `xdg-open`).
///
/// Rejects empty strings, control/NUL characters, URI schemes (e.g. `http://`, `ms-msdt:`),
/// symbolic links, and executable/script file extensions.
#[must_use]
pub fn is_safe_openable_file_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c == '\0') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("://")
        || lower.starts_with("ms-")
        || lower.starts_with("javascript:")
        || lower.starts_with("mailto:")
        || lower.starts_with("shell:")
        || lower.starts_with("file:")
    {
        return false;
    }
    if let Ok(meta) = std::fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return false;
    }
    let Some(ext) = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
    else {
        return false;
    };
    matches!(
        ext.as_str(),
        "log"
            | "txt"
            | "toml"
            | "json"
            | "nfo"
            | "srt"
            | "vtt"
            | "mkv"
            | "mp4"
            | "m4v"
            | "avi"
            | "iso"
            | "img"
            | "jpg"
            | "jpeg"
            | "png"
            | "webp"
            | "sha256"
            | "md"
            | "csv"
            | "xml"
            | "yml"
            | "yaml"
    )
}

/// Opens a directory path (or a file's enclosing directory) in the operating system's native file explorer.
pub fn open_folder_in_explorer(path: &Path) {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c.is_control() || c == '\0')
        || trimmed.contains("://")
    {
        return;
    }

    let target_dir = if path.is_dir() {
        path
    } else if let Some(parent) = path.parent().filter(|p| p.is_dir()) {
        parent
    } else {
        return;
    };

    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new(
            crate::infrastructure::system::win32::resolve_system32_tool("explorer.exe"),
        );
        cmd.arg(target_dir);
        spawn_and_reap(cmd);
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        cmd.arg("--").arg(target_dir);
        spawn_and_reap(cmd);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut cmd = std::process::Command::new("xdg-open");
        let target_str = target_dir.to_string_lossy();
        cmd.arg(crate::infrastructure::system::process::sanitize_cli_path_arg(&target_str));
        spawn_and_reap(cmd);
    }
}

/// Opens a safe document, log, config, or media file in the operating system's default
/// registered application (creating it if missing). Refuses executables, scripts, URIs, and symlinks.
pub fn open_file_in_default_app(path: &Path) {
    let target_path = if path.is_relative() {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    };

    if !is_safe_openable_file_path(&target_path) {
        return;
    }

    if !target_path.exists() {
        let _ = ensure_parent_dir(&target_path);
        let _ = std::fs::File::create(&target_path);
    }

    #[cfg(target_os = "windows")]
    {
        let wide_path = crate::infrastructure::system::win32::to_wide_null(target_path.as_os_str());
        let wide_op = crate::infrastructure::system::win32::to_wide_null("open");

        #[link(name = "shell32")]
        // SAFETY: Standard Win32 `ShellExecuteW` signature from `shell32.dll`.
        unsafe extern "system" {
            fn ShellExecuteW(
                hwnd: *mut std::ffi::c_void,
                operation: *const u16,
                file: *const u16,
                parameters: *const u16,
                directory: *const u16,
                show_cmd: i32,
            ) -> isize;
        }

        // SAFETY: `wide_op` and `wide_path` are valid NUL-terminated UTF-16 vectors for the
        // duration of `ShellExecuteW`, and `target_path` has been validated by `is_safe_openable_file_path`.
        let ret = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                wide_op.as_ptr(),
                wide_path.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1, // SW_SHOWNORMAL
            )
        };

        if ret <= 32 {
            let mut cmd = std::process::Command::new(
                crate::infrastructure::system::win32::resolve_system32_tool("notepad.exe"),
            );
            cmd.arg(&target_path);
            spawn_and_reap(cmd);
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        cmd.arg("--").arg(&target_path);
        spawn_and_reap(cmd);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let safe_arg = crate::infrastructure::system::process::sanitize_cli_path_arg(
            &target_path.to_string_lossy(),
        );
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(safe_arg);
        spawn_and_reap(cmd);
    }
}

/// Concrete implementation of [`FileDialogService`] using `rfd` and OS shell commands.
#[derive(Debug, Default, Clone)]
pub struct NativeFileDialogService;

impl NativeFileDialogService {
    /// Creates a new `NativeFileDialogService` instance.
    pub fn new() -> Self {
        Self
    }
}

impl FileDialogService for NativeFileDialogService {
    fn pick_folder(&self, starting_dir: Option<&Path>, title: &str) -> Option<PathBuf> {
        #[cfg(feature = "gui")]
        {
            let mut dialog = rfd::FileDialog::new().set_title(title);
            if let Some(dir) = starting_dir {
                dialog = dialog.set_directory(dir);
            }
            dialog.pick_folder()
        }
        #[cfg(not(feature = "gui"))]
        {
            let _ = (starting_dir, title);
            None
        }
    }

    fn pick_file(
        &self,
        starting_dir: Option<&Path>,
        title: &str,
        filter_name: Option<&str>,
        extensions: Option<&[&str]>,
    ) -> Option<PathBuf> {
        #[cfg(feature = "gui")]
        {
            let mut dialog = rfd::FileDialog::new().set_title(title);
            if let Some(dir) = starting_dir {
                dialog = dialog.set_directory(dir);
            }
            if let (Some(name), Some(exts)) = (filter_name, extensions) {
                dialog = dialog.add_filter(name, exts);
            }
            dialog.pick_file()
        }
        #[cfg(not(feature = "gui"))]
        {
            let _ = (starting_dir, title, filter_name, extensions);
            None
        }
    }

    fn open_in_explorer(&self, directory: &Path) {
        open_folder_in_explorer(directory);
    }

    fn open_file(&self, path: &Path) {
        open_file_in_default_app(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_dialog_service_instantiation() {
        let service = NativeFileDialogService::new();
        let cloned = service.clone();
        assert_eq!(format!("{:?}", service), format!("{:?}", cloned));
    }

    #[test]
    fn test_is_safe_openable_file_path_blocks_executables_and_uris() {
        assert!(is_safe_openable_file_path(Path::new("rip.log")));
        assert!(is_safe_openable_file_path(Path::new("config.toml")));
        assert!(is_safe_openable_file_path(Path::new("Movie (2024).mkv")));
        assert!(is_safe_openable_file_path(Path::new("movie.nfo")));

        assert!(!is_safe_openable_file_path(Path::new("payload.exe")));
        assert!(!is_safe_openable_file_path(Path::new("script.bat")));
        assert!(!is_safe_openable_file_path(Path::new("evil.ps1")));
        assert!(!is_safe_openable_file_path(Path::new("shortcut.lnk")));
        assert!(!is_safe_openable_file_path(Path::new("run.sh")));
        assert!(!is_safe_openable_file_path(Path::new(
            "http://evil.example/a.log"
        )));
        assert!(!is_safe_openable_file_path(Path::new("ms-msdt:/id")));
        assert!(!is_safe_openable_file_path(Path::new("no_extension")));
        assert!(!is_safe_openable_file_path(Path::new("bad\nfile.log")));
    }
}
