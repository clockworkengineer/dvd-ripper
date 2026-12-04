//! Domain port for platform-native file, folder, and shell open dialogs.

use std::path::{Path, PathBuf};

/// Abstraction for platform-specific file/folder picker dialogs.
pub trait FileDialogService: Send + Sync {
    /// Opens a directory selection dialog and returns the chosen folder path, if confirmed.
    fn pick_folder(&self, starting_dir: Option<&Path>, title: &str) -> Option<PathBuf>;
    /// Opens a file selection dialog with optional extension filtering and returns the chosen file path.
    fn pick_file(
        &self,
        starting_dir: Option<&Path>,
        title: &str,
        filter_name: Option<&str>,
        extensions: Option<&[&str]>,
    ) -> Option<PathBuf>;
    /// Opens the given directory in the operating system's native file manager.
    fn open_in_explorer(&self, directory: &Path);
    /// Opens the given file using the operating system's default associated application.
    fn open_file(&self, path: &Path);
}
