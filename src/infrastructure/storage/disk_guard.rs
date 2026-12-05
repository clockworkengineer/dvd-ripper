//! Cross-platform filesystem free disk space inspection and [`DiskSpaceGuard`] implementation.

use crate::domain::ports::storage::DiskSpaceGuard;
use anyhow::{Result, anyhow};
use std::path::{Path, PathBuf};

/// Resolves `dir_path` to the nearest existing ancestor directory without creating any directories.
fn resolve_nearest_existing_dir(dir_path: &Path) -> PathBuf {
    let abs_path = if dir_path.as_os_str().is_empty() {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    } else if dir_path.is_relative() {
        std::env::current_dir()
            .map(|cwd| cwd.join(dir_path))
            .unwrap_or_else(|_| dir_path.to_path_buf())
    } else {
        dir_path.to_path_buf()
    };

    let mut target = abs_path;
    while !target.exists() {
        match target.parent() {
            Some(parent) if !parent.as_os_str().is_empty() && parent != target => {
                target = parent.to_path_buf();
            }
            _ => break,
        }
    }
    target
}

/// Queries available free disk space on the specified directory in bytes.
#[cfg(target_os = "windows")]
pub fn get_free_disk_space_bytes(dir_path: &Path) -> Result<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let target = resolve_nearest_existing_dir(dir_path);
    let normalized = crate::infrastructure::optical::disc_analysis::normalize_dvd_path(
        &target.to_string_lossy(),
    );
    let path_wide = crate::infrastructure::system::win32::to_wide_null(normalized.as_os_str());

    let mut free_bytes_available: u64 = 0;
    let mut total_number_of_bytes: u64 = 0;
    let mut total_number_of_free_bytes: u64 = 0;

    // SAFETY: `path_wide` is a NUL-terminated UTF-16 buffer valid for the duration of the call,
    // and all output pointers reference properly aligned stack-allocated `u64` variables.
    let res = unsafe {
        GetDiskFreeSpaceExW(
            windows::core::PCWSTR(path_wide.as_ptr()),
            Some(&mut free_bytes_available),
            Some(&mut total_number_of_bytes),
            Some(&mut total_number_of_free_bytes),
        )
    };

    if let Err(primary_err) = res {
        return Err(anyhow!(
            "Failed to query free disk space for '{}': {}",
            dir_path.display(),
            primary_err
        ));
    }

    Ok(free_bytes_available)
}

/// Queries available free disk space on Unix (Linux / macOS) via `libc::statvfs`.
#[cfg(unix)]
pub fn get_free_disk_space_bytes(dir_path: &Path) -> Result<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let target = resolve_nearest_existing_dir(dir_path);
    let effective = if target.exists() {
        target
    } else {
        PathBuf::from("/")
    };
    let c_path = CString::new(effective.as_os_str().as_bytes())
        .map_err(|_| anyhow!("Path '{}' contains interior NUL byte", effective.display()))?;

    // SAFETY: `libc::statvfs` is a plain-old-data C struct whose all-zero representation is valid.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c_path` is a valid NUL-terminated C string and `&mut stat` is a valid writable struct.
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return Err(anyhow!(
            "statvfs failed for '{}': {}",
            effective.display(),
            std::io::Error::last_os_error()
        ));
    }
    let block_size = if stat.f_frsize > 0 {
        stat.f_frsize as u64
    } else {
        stat.f_bsize as u64
    };
    Ok((stat.f_bavail as u64).saturating_mul(block_size))
}

/// Verifies that available free disk space on `target_dir` exceeds `min_free_gb` threshold.
pub fn check_disk_space_guard(target_dir: &Path, min_free_gb: u64) -> Result<u64> {
    if min_free_gb == 0 {
        let free = get_free_disk_space_bytes(target_dir).unwrap_or(0);
        return Ok(free);
    }
    let free_bytes = get_free_disk_space_bytes(target_dir)?;
    let required_bytes = min_free_gb.saturating_mul(1024 * 1024 * 1024);
    if free_bytes < required_bytes {
        let free_gb = free_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        return Err(anyhow!(
            "Disk Space Guard Safeguard Triggered: Only {:.2} GB free space available in '{}', but minimum threshold is {} GB.",
            free_gb,
            target_dir.display(),
            min_free_gb
        ));
    }
    Ok(free_bytes)
}

/// Verifies available disk space, falling back to secondary `fallback_dir` if primary space is below `min_free_gb`.
pub fn check_disk_space_guard_with_fallback(
    primary_dir: &Path,
    fallback_dir: Option<&Path>,
    min_free_gb: u64,
) -> Result<PathBuf> {
    match check_disk_space_guard(primary_dir, min_free_gb) {
        Ok(_) => Ok(primary_dir.to_path_buf()),
        Err(e) => {
            if let Some(fb) = fallback_dir
                && check_disk_space_guard(fb, min_free_gb).is_ok()
            {
                return Ok(fb.to_path_buf());
            }
            Err(e)
        }
    }
}

/// Concrete [`DiskSpaceGuard`] querying OS filesystem free capacity.
#[derive(Debug, Default, Clone)]
pub struct SystemDiskSpaceGuard;

impl SystemDiskSpaceGuard {
    /// Creates a new [`SystemDiskSpaceGuard`].
    pub fn new() -> Self {
        Self
    }
}

impl DiskSpaceGuard for SystemDiskSpaceGuard {
    fn check_free_space(&self, path: &Path, min_free_gb: u64) -> Result<()> {
        check_disk_space_guard(path, min_free_gb).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_system_disk_space_guard_zero_gb() {
        let guard = SystemDiskSpaceGuard::new();
        assert!(guard.check_free_space(Path::new("."), 0).is_ok());

        // Extremely high threshold (including u64::MAX overflow test) triggers safeguard cleanly
        let err_res = guard.check_free_space(Path::new("."), u64::MAX);
        assert!(err_res.is_err());
        assert!(
            err_res
                .unwrap_err()
                .to_string()
                .contains("Disk Space Guard Safeguard Triggered")
        );
    }

    #[test]
    fn test_resolve_nearest_existing_dir_and_fallback_guard() {
        use crate::domain::ports::testing::TestTempDir;

        let dir = TestTempDir::new("disk_guard_ancestors");
        let deep_nonexistent = dir.path().join("a").join("b").join("c");
        let resolved = resolve_nearest_existing_dir(&deep_nonexistent);
        assert_eq!(resolved, dir.path());

        let empty_resolved = resolve_nearest_existing_dir(Path::new(""));
        assert!(empty_resolved.exists());

        let rel_resolved = resolve_nearest_existing_dir(Path::new("nonexistent_rel_subdir_xyz"));
        assert!(rel_resolved.exists());

        // check_disk_space_guard_with_fallback returns primary when threshold is 0
        let chosen =
            check_disk_space_guard_with_fallback(dir.path(), Some(Path::new(".")), 0).unwrap();
        assert_eq!(chosen, dir.path());

        // When both primary and fallback fail impossible threshold, returns error
        let both_fail =
            check_disk_space_guard_with_fallback(dir.path(), Some(Path::new(".")), u64::MAX);
        assert!(both_fail.is_err());

        // Without fallback, returns primary error
        let no_fb = check_disk_space_guard_with_fallback(dir.path(), None, u64::MAX);
        assert!(no_fb.is_err());
    }
}
