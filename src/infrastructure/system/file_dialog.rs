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

/// Opens a directory path in the operating system's native file explorer.
pub fn open_folder_in_explorer(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("explorer");
        cmd.arg(path);
        spawn_and_reap(cmd);
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        cmd.arg(path);
        spawn_and_reap(cmd);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(path);
        spawn_and_reap(cmd);
    }
}

/// Opens a file in the operating system's default registered application (creating it if missing).
pub fn open_file_in_default_app(path: &Path) {
    let target_path = if path.is_relative() {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    };

    if !target_path.exists() {
        let _ = ensure_parent_dir(&target_path);
        let _ = std::fs::File::create(&target_path);
    }

    #[cfg(target_os = "windows")]
    {
        let wide_path = crate::infrastructure::system::win32::to_wide_null(target_path.as_os_str());
        let wide_op = crate::infrastructure::system::win32::to_wide_null("open");

        #[link(name = "shell32")]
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
            let mut cmd = std::process::Command::new("notepad");
            cmd.arg(&target_path);
            spawn_and_reap(cmd);
        }
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        cmd.arg(&target_path);
        spawn_and_reap(cmd);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(&target_path);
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
}
