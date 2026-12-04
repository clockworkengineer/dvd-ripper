//! Optical disc analysis: volume label extraction, deterministic fingerprinting, and copy protection inspection.

use crate::domain::entities::disc::{DiscCopyProtectionReport, OpticalDiscFormat};
use std::path::{Path, PathBuf};

/// Normalizes a DVD/Blu-ray drive or folder path into a clean `PathBuf`
/// (resolving `"auto"`, empty strings, single drive letters, and trailing backslashes).
pub fn normalize_dvd_path(input: &str) -> PathBuf {
    let clean = input.trim().trim_matches('"').trim_matches('\'');
    let resolved = if clean.is_empty() || clean.eq_ignore_ascii_case("auto") {
        auto_detect_dvd_drive()
    } else {
        clean.to_string()
    };

    #[cfg(target_os = "windows")]
    {
        if resolved.len() == 1
            && resolved
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
        {
            return PathBuf::from(format!("{}:\\", resolved.to_ascii_uppercase()));
        }
        if resolved.len() == 2 && resolved.ends_with(':') {
            return PathBuf::from(format!("{}\\", resolved.to_ascii_uppercase()));
        }
        if resolved.ends_with(':') {
            return PathBuf::from(format!("{}\\", resolved));
        }
    }
    PathBuf::from(resolved)
}

/// Cleans and sanitizes a raw optical volume label string (e.g. `" _ALIENS_DISC_1_\0 "` -> `"ALIENS DISC 1"`).
pub fn clean_volume_label(label: &str) -> String {
    label
        .trim()
        .trim_matches(char::from(0))
        .trim()
        .trim_matches('_')
        .replace('_', " ")
        .trim()
        .to_string()
}

/// Automatically detects the active DVD drive containing an inserted disc, or the primary optical drive.
pub fn auto_detect_dvd_drive() -> String {
    let drives = detect_dvd_drives();
    for drive in &drives {
        if get_volume_label(drive).is_some() {
            return drive.clone();
        }
    }
    drives
        .into_iter()
        .next()
        .unwrap_or_else(|| default_dvd_drive_path().to_string())
}

/// Returns the default primary optical DVD drive device path string for the target operating system.
pub fn default_dvd_drive_path() -> &'static str {
    if cfg!(target_os = "windows") {
        "D:\\"
    } else if cfg!(target_os = "macos") {
        "/Volumes/DVD"
    } else {
        "/dev/sr0"
    }
}

/// Detects all optical DVD/CD drives attached to the operating system.
#[cfg(target_os = "windows")]
pub fn detect_dvd_drives() -> Vec<String> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDriveStringsW};
    use windows::core::PCWSTR;

    let mut drives = Vec::new();
    let mut buffer = [0u16; 512];
    // SAFETY: `buffer` is a valid mutable UTF-16 slice, `len` is clamped to `buffer.len()`,
    // and each `drive_wide` slice passed to `GetDriveTypeW` is NUL-terminated.
    unsafe {
        let len = (GetLogicalDriveStringsW(Some(&mut buffer)) as usize).min(buffer.len());
        if len > 0 {
            let mut i = 0;
            while i < len && buffer[i] != 0 {
                let mut end = i;
                while end < len && buffer[end] != 0 {
                    end += 1;
                }
                let drive_str = String::from_utf16_lossy(&buffer[i..end]);
                let drive_wide = crate::infrastructure::system::win32::to_wide_null(&drive_str);
                if GetDriveTypeW(PCWSTR::from_raw(drive_wide.as_ptr())) == 5 {
                    drives.push(drive_str);
                }
                i = end + 1;
            }
        }
    }
    if drives.is_empty() {
        drives.push("D:\\".to_string());
    }
    drives
}

/// Detects all optical DVD/CD drives attached to Linux system.
#[cfg(target_os = "linux")]
pub fn detect_dvd_drives() -> Vec<String> {
    let mut drives = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/sys/block") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("sr") {
                drives.push(format!("/dev/{}", name));
            }
        }
    }
    if drives.is_empty() && std::path::Path::new("/dev/dvd").exists() {
        drives.push("/dev/dvd".to_string());
    }
    if drives.is_empty() && std::path::Path::new("/dev/cdrom").exists() {
        drives.push("/dev/cdrom".to_string());
    }
    if drives.is_empty() {
        drives.push("/dev/sr0".to_string());
    }
    drives
}

/// Detects all optical DVD/CD drives attached to macOS system.
#[cfg(target_os = "macos")]
pub fn detect_dvd_drives() -> Vec<String> {
    let mut drives = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/Volumes") {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.join("VIDEO_TS").exists()
                || path.join("video_ts").exists()
                || path.join("BDMV").exists()
            {
                drives.push(path.to_string_lossy().to_string());
            }
        }
    }
    if drives.is_empty() {
        drives.push("/Volumes/DVD".to_string());
    }
    drives
}

/// Fallback drive detection for unhandled target OS platforms.
#[cfg(all(
    not(target_os = "windows"),
    not(target_os = "linux"),
    not(target_os = "macos")
))]
pub fn detect_dvd_drives() -> Vec<String> {
    vec!["/dev/sr0".to_string()]
}

/// Retrieves the local volume label of a DVD drive using platform-native calls.
#[cfg(target_os = "windows")]
pub fn get_volume_label(root_path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::GetVolumeInformationW;
    use windows::core::PCWSTR;

    let target_path = if root_path.is_empty() || root_path.eq_ignore_ascii_case("auto") {
        auto_detect_dvd_drive()
    } else {
        root_path.to_string()
    };

    if (target_path.to_lowercase().ends_with(".iso")
        || target_path.to_lowercase().ends_with(".img"))
        && let Some(stem) = std::path::Path::new(&target_path).file_stem()
    {
        return Some(clean_volume_label(&stem.to_string_lossy()));
    }

    let mut normalized_root = target_path;
    if !normalized_root.ends_with('\\') && !normalized_root.ends_with('/') {
        normalized_root.push('\\');
    }
    let path_wide = crate::infrastructure::system::win32::to_wide_null(&normalized_root);

    let mut volume_name = [0u16; 260];

    // SAFETY: `path_wide` is a NUL-terminated UTF-16 vector valid for the duration of the call,
    // and `volume_name` is a writable stack buffer of length 260 UTF-16 code units.
    unsafe {
        let result = GetVolumeInformationW(
            PCWSTR::from_raw(path_wide.as_ptr()),
            Some(&mut volume_name),
            None,
            None,
            None,
            None,
        );
        if result.is_ok() {
            let name = String::from_utf16_lossy(&volume_name);
            let trimmed = name.trim_matches(char::from(0)).trim().to_string();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

/// Retrieves the local volume label of a DVD drive using platform-native calls.
#[cfg(not(target_os = "windows"))]
pub fn get_volume_label(root_path: &str) -> Option<String> {
    use std::fs::File;
    use std::io::{Read, Seek, SeekFrom};

    let dev_path = if root_path.is_empty() || root_path.eq_ignore_ascii_case("auto") {
        auto_detect_dvd_drive()
    } else {
        root_path.to_string()
    };

    if (dev_path.to_lowercase().ends_with(".iso") || dev_path.to_lowercase().ends_with(".img"))
        && let Some(stem) = std::path::Path::new(&dev_path).file_stem()
    {
        return Some(clean_volume_label(&stem.to_string_lossy()));
    }

    let target_file = Path::new(&dev_path);
    if target_file.is_dir() {
        // Mounted disc directory (e.g. macOS `/Volumes/MY_MOVIE` or Linux `/media/user/DISC`):
        // reading a directory as a raw file fails with EISDIR, so use the mount folder name.
        if let Some(name) = target_file.file_name().and_then(|n| n.to_str()) {
            let cleaned = clean_volume_label(name);
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
        return None;
    }
    if target_file.exists()
        && let Ok(mut f) = File::open(target_file)
    {
        let _ = f.seek(SeekFrom::Start(0x8000));
        let mut buf = [0u8; 2048];
        if f.read_exact(&mut buf).is_ok() && buf[0] == 0x01 && &buf[1..6] == b"CD001" {
            let raw_label = String::from_utf8_lossy(&buf[40..72]);
            let trimmed = raw_label.trim().to_string();
            if !trimmed.is_empty() {
                return Some(clean_volume_label(&trimmed));
            }
        }
    }

    None
}

/// Computes a deterministic disc fingerprint hash based on volume descriptors or VTS header metadata.
pub fn compute_disc_fingerprint(root_path: &str) -> String {
    let resolved = normalize_dvd_path(root_path);
    let mut hasher_data = Vec::new();

    // 1. Try reading Sector 16 Primary Volume Descriptor (if raw device or ISO)
    if let Ok(mut f) = std::fs::File::open(&resolved) {
        use std::io::{Read, Seek, SeekFrom};
        let _ = f.seek(SeekFrom::Start(0x8000));
        let mut sector_buf = [0u8; 2048];
        if f.read_exact(&mut sector_buf).is_ok() {
            hasher_data.extend_from_slice(&sector_buf);
        }
    }

    // 2. Try inspecting VIDEO_TS/VTS_01_0.IFO if mounted directory
    let video_ts = if resolved.join("VIDEO_TS").exists() {
        resolved.join("VIDEO_TS")
    } else if resolved.join("video_ts").exists() {
        resolved.join("video_ts")
    } else {
        resolved.clone()
    };

    if let Ok(entries) = std::fs::read_dir(&video_ts) {
        let mut ifo_files: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ifo"))
            })
            .collect();
        ifo_files.sort();
        for ifo in ifo_files {
            if let Ok(metadata) = std::fs::metadata(&ifo) {
                hasher_data.extend_from_slice(&metadata.len().to_le_bytes());
            }
        }
    }

    if hasher_data.is_empty() {
        let label = get_volume_label(root_path).unwrap_or_else(|| "UNKNOWN".to_string());
        hasher_data.extend_from_slice(label.as_bytes());
    }

    let hash = crate::infrastructure::storage::hash::fnv1a_64(&hasher_data);

    format!("disc_{:016x}", hash)
}

/// Inspects the disc directory structure to detect CSS indicators, IFO/VOB file topologies, and integrity.
pub fn inspect_disc_copy_protection(dvd_path: &Path) -> DiscCopyProtectionReport {
    let video_ts = if dvd_path
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("VIDEO_TS"))
    {
        dvd_path.to_path_buf()
    } else {
        dvd_path.join("VIDEO_TS")
    };

    let mut vob_count = 0;
    let mut ifo_count = 0;
    let mut total_bytes = 0u64;
    let mut diagnostic_notes = Vec::new();
    let mut has_css_indicators = false;

    if video_ts.exists() && video_ts.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&video_ts) {
            for entry in entries.flatten() {
                let path = entry.path();
                if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
                    let ext_upper = ext.to_uppercase();
                    if ext_upper == "VOB" {
                        vob_count += 1;
                        if let Ok(meta) = entry.metadata() {
                            total_bytes += meta.len();
                        }
                    } else if ext_upper == "IFO" {
                        ifo_count += 1;
                        if let Ok(meta) = entry.metadata() {
                            total_bytes += meta.len();
                        }
                        if path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .is_some_and(|s| s.eq_ignore_ascii_case("VIDEO_TS.IFO"))
                            && let Ok(mut f) = std::fs::File::open(&path)
                        {
                            use std::io::Read;
                            let mut buf = [0u8; 2048];
                            if f.read(&mut buf).is_ok()
                                && (buf[0x0014] & 0x01 != 0 || buf[0x0015] != 0)
                            {
                                has_css_indicators = true;
                            }
                        }
                    }
                }
            }
        }
    } else {
        let normalized = normalize_dvd_path(&dvd_path.to_string_lossy());
        let bdmv = if dvd_path.join("BDMV").exists() {
            dvd_path.join("BDMV")
        } else {
            normalized.join("BDMV")
        };
        let aacs = if dvd_path.join("AACS").exists() {
            dvd_path.join("AACS")
        } else {
            normalized.join("AACS")
        };

        if bdmv.exists() && bdmv.is_dir() {
            diagnostic_notes.push("Blu-ray Disc (BDMV) filesystem structure detected.".to_string());
            if aacs.exists() && aacs.is_dir() {
                has_css_indicators = true;
                diagnostic_notes.push(
                    "AACS copy protection detected in /AACS directory: hardware decryption or MakeMKV required."
                        .to_string(),
                );
            }
            let stream_dir = bdmv.join("STREAM");
            if let Ok(entries) = std::fs::read_dir(stream_dir) {
                for entry in entries.flatten() {
                    if let Ok(meta) = entry.metadata() {
                        total_bytes += meta.len();
                        vob_count += 1;
                    }
                }
            }
        } else {
            diagnostic_notes.push(format!(
                "VIDEO_TS directory not found at path {}",
                dvd_path.display()
            ));
        }
    }

    if vob_count > 0 && total_bytes < 50 * 1024 * 1024 {
        diagnostic_notes.push("Disc total size is suspiciously small for DVD-Video".to_string());
    }

    if has_css_indicators {
        diagnostic_notes.push(
            "Encrypted CSS disc headers detected: decryption keys or MakeMKV/libdvdcss required"
                .to_string(),
        );
    } else {
        diagnostic_notes.push("No explicit CSS indicators found in VIDEO_TS.IFO".to_string());
    }

    DiscCopyProtectionReport {
        has_css_indicators,
        vob_count,
        ifo_count,
        total_bytes,
        diagnostic_notes,
    }
}

/// Returns true if a Blu-ray disc path contains an `/AACS` copy-protection directory.
pub fn detect_bluray_aacs(drive_path: &Path) -> bool {
    let normalized = normalize_dvd_path(&drive_path.to_string_lossy());
    normalized.join("AACS").is_dir()
        || normalized.join("aacs").is_dir()
        || drive_path.join("AACS").is_dir()
        || drive_path.join("aacs").is_dir()
}

/// Automatically detects whether a mounted optical disc path is a DVD-Video, Blu-ray (`BDMV`), or Audio CD (`CDDA`).
pub fn detect_optical_disc_format(drive_path: &Path) -> OpticalDiscFormat {
    let normalized = normalize_dvd_path(&drive_path.to_string_lossy());
    if normalized.join("BDMV").join("index.bdmv").exists()
        || normalized.join("BDMV").join("INDEX.BDMV").exists()
        || normalized.join("bdmv").join("index.bdmv").exists()
        || normalized.join("BDMV").is_dir()
        || normalized.join("bdmv").is_dir()
        || drive_path.join("BDMV").exists()
        || drive_path.join("bdmv").exists()
    {
        return OpticalDiscFormat::BluRay;
    }

    if normalized.join("VIDEO_TS").is_dir()
        || normalized.join("video_ts").is_dir()
        || normalized.join("VIDEO_TS.IFO").exists()
        || drive_path.join("VIDEO_TS").is_dir()
        || drive_path.join("video_ts").is_dir()
        || drive_path.join("VIDEO_TS.IFO").exists()
    {
        return OpticalDiscFormat::DvdVideo;
    }

    if let Ok(entries) = std::fs::read_dir(drive_path) {
        for entry in entries.flatten() {
            if entry
                .path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("cda"))
            {
                return OpticalDiscFormat::AudioCd;
            }
        }
    }

    OpticalDiscFormat::Unknown
}

/// Detects both the optical disc format and whether Blu-ray AACS encryption is present.
pub fn detect_disc_format_and_encryption(drive_path: &Path) -> (OpticalDiscFormat, bool) {
    let format = detect_optical_disc_format(drive_path);
    let is_encrypted = format.is_bluray() && detect_bluray_aacs(drive_path);
    (format, is_encrypted)
}

/// Resolves optical drive pool handles from a comma-separated list or auto-detection.
pub fn resolve_drive_pool_handles(pool_csv: Option<&str>) -> Vec<String> {
    if let Some(csv) = pool_csv {
        let items: Vec<String> = csv
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if !items.is_empty() {
            return items;
        }
    }
    detect_dvd_drives()
}

/// Ejects the optical drive tray via the active platform backend.
pub fn eject_disc(root_path: &str) -> bool {
    super::platform::current::eject_tray(Path::new(root_path))
}

/// Closes the optical drive tray via the active platform backend.
pub fn close_disc_tray(root_path: &str) -> bool {
    super::platform::current::close_tray(Path::new(root_path))
}

/// Issues a drive motor spindown command via the active platform backend.
pub fn spindown_drive(root_path: &str) -> bool {
    super::platform::current::spindown(Path::new(root_path))
}

/// Probed Blu-ray playlist (`BDMV/PLAYLIST/xxxxx.mpls`) metadata.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BluRayPlaylistInfo {
    /// Numeric playlist identifier parsed from the `.mpls` filename stem.
    pub playlist_id: u32,
    /// Original playlist filename (e.g., `"00800.mpls"`).
    pub filename: String,
    /// Estimated playback duration in seconds derived from stream sizes.
    pub estimated_duration_secs: f64,
    /// Combined size in bytes of discovered `BDMV/STREAM` transport stream files.
    pub total_stream_bytes: u64,
}

/// Inspects a Blu-ray `BDMV` directory structure to discover playlists (`*.mpls`) and estimate runtimes.
pub fn probe_bluray_playlists(disc_path: &Path) -> Vec<BluRayPlaylistInfo> {
    let playlist_dirs = [
        disc_path.join("BDMV").join("PLAYLIST"),
        disc_path.join("bdmv").join("playlist"),
    ];
    let stream_dirs = [
        disc_path.join("BDMV").join("STREAM"),
        disc_path.join("bdmv").join("stream"),
    ];

    let total_stream_bytes: u64 = stream_dirs
        .iter()
        .find(|d| d.is_dir())
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| e.metadata().ok().map(|m| m.len()))
                .sum()
        })
        .unwrap_or(0);

    let mut playlists = Vec::new();
    if let Some(pl_dir) = playlist_dirs.into_iter().find(|d| d.is_dir())
        && let Ok(entries) = std::fs::read_dir(pl_dir)
    {
        for entry in entries.flatten() {
            let path = entry.path();
            if crate::infrastructure::storage::has_extension_ci(&path, "mpls") {
                let playlist_id = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                let mpls_len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                let est_secs = if total_stream_bytes > 0 {
                    (total_stream_bytes as f64 / 3_500_000.0).max(60.0)
                } else {
                    (mpls_len as f64 * 2.5).max(60.0)
                };
                playlists.push(BluRayPlaylistInfo {
                    playlist_id,
                    filename: path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                    estimated_duration_secs: est_secs,
                    total_stream_bytes,
                });
            }
        }
    }
    playlists.sort_by_key(|p| p.playlist_id);
    playlists
}

/// Probed Audio CD track entry.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AudioCdTrackInfo {
    /// 1-based Audio CD track number.
    pub track_number: u32,
    /// Source `.cda` track filename on the disc.
    pub filename: String,
    /// Suggested sanitized output `.flac` filename for this track.
    pub output_flac_name: String,
}

/// Inspects an Audio CD directory for `.cda` tracks and prepares lossless FLAC output naming.
pub fn probe_audio_cd_tracks(
    disc_path: &Path,
    album_artist: &str,
    album_title: &str,
) -> Vec<AudioCdTrackInfo> {
    let mut tracks = Vec::new();
    let clean_artist =
        crate::domain::value_objects::sanitize_filename(if album_artist.trim().is_empty() {
            "Unknown Artist"
        } else {
            album_artist.trim()
        });
    let clean_album =
        crate::domain::value_objects::sanitize_filename(if album_title.trim().is_empty() {
            "Audio CD"
        } else {
            album_title.trim()
        });

    if let Ok(entries) = std::fs::read_dir(disc_path) {
        let mut cda_files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| crate::infrastructure::storage::has_extension_ci(p, "cda"))
            .collect();
        cda_files.sort();

        for (idx, path) in cda_files.into_iter().enumerate() {
            let track_num = (idx + 1) as u32;
            let filename = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| format!("Track{:02}.cda", track_num));
            let output_flac_name = format!(
                "{} - {} - {:02} - Track {:02}.flac",
                clean_artist, clean_album, track_num, track_num
            );
            tracks.push(AudioCdTrackInfo {
                track_number: track_num,
                filename,
                output_flac_name,
            });
        }
    }
    tracks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_dvd_path_windows() {
        if cfg!(target_os = "windows") {
            assert_eq!(normalize_dvd_path("D").to_str().unwrap(), "D:\\");
            assert_eq!(normalize_dvd_path("d:").to_str().unwrap(), "D:\\");
            assert_eq!(normalize_dvd_path("E:\\").to_str().unwrap(), "E:\\");
        }
    }

    #[test]
    fn test_clean_volume_label() {
        assert_eq!(clean_volume_label("THE_MATRIX\0"), "THE MATRIX");
        assert_eq!(clean_volume_label("  PULP_FICTION  "), "PULP FICTION");
    }

    #[test]
    fn test_compute_disc_fingerprint_fallback() {
        let fp = compute_disc_fingerprint("Z:\\NonExistentPath_Test");
        assert!(fp.starts_with("disc_"));
    }

    #[test]
    fn test_inspect_disc_copy_protection_nonexistent() {
        let rep = inspect_disc_copy_protection(Path::new("Z:\\NonExistentPath"));
        assert!(!rep.has_css_indicators);
        assert_eq!(rep.vob_count, 0);
        assert_eq!(rep.ifo_count, 0);
        assert!(!rep.diagnostic_notes.is_empty());
    }

    #[test]
    fn test_detect_optical_disc_format_and_aacs() {
        use crate::domain::ports::testing::TestTempDir;

        // 1. Empty directory -> Unknown
        let empty = TestTempDir::new("disc_fmt_unknown");
        assert_eq!(
            detect_optical_disc_format(empty.path()),
            OpticalDiscFormat::Unknown
        );
        assert!(!detect_bluray_aacs(empty.path()));

        // 2. DVD-Video (VIDEO_TS)
        let dvd = TestTempDir::new("disc_fmt_dvd");
        std::fs::create_dir_all(dvd.path().join("VIDEO_TS")).unwrap();
        assert_eq!(
            detect_optical_disc_format(dvd.path()),
            OpticalDiscFormat::DvdVideo
        );

        // 3. Blu-ray (BDMV + AACS)
        let bd = TestTempDir::new("disc_fmt_bd");
        std::fs::create_dir_all(bd.path().join("BDMV")).unwrap();
        std::fs::write(bd.path().join("BDMV").join("index.bdmv"), b"INDX").unwrap();
        assert_eq!(
            detect_optical_disc_format(bd.path()),
            OpticalDiscFormat::BluRay
        );
        assert!(!detect_bluray_aacs(bd.path()));
        std::fs::create_dir_all(bd.path().join("AACS")).unwrap();
        assert!(detect_bluray_aacs(bd.path()));

        // 4. Audio CD (.cda)
        let cd = TestTempDir::new("disc_fmt_cdda");
        std::fs::write(cd.path().join("Track01.cda"), b"RIFF").unwrap();
        assert_eq!(
            detect_optical_disc_format(cd.path()),
            OpticalDiscFormat::AudioCd
        );
    }

    #[test]
    fn test_inspect_disc_copy_protection_dvd_and_bluray_topologies() {
        use crate::domain::ports::testing::TestTempDir;

        // DVD-Video with CSS indicator bit set in VIDEO_TS.IFO
        let dvd = TestTempDir::new("disc_prot_dvd");
        let vts = dvd.path().join("VIDEO_TS");
        std::fs::create_dir_all(&vts).unwrap();
        let mut ifo_bytes = vec![0u8; 2048];
        ifo_bytes[0x0014] = 0x01; // CSS indicator
        std::fs::write(vts.join("VIDEO_TS.IFO"), &ifo_bytes).unwrap();
        std::fs::write(vts.join("VTS_01_1.VOB"), vec![0u8; 4096]).unwrap();

        let dvd_report = inspect_disc_copy_protection(dvd.path());
        assert!(dvd_report.has_css_indicators);
        assert_eq!(dvd_report.ifo_count, 1);
        assert_eq!(dvd_report.vob_count, 1);
        assert_eq!(dvd_report.total_bytes, 2048 + 4096);
        assert!(
            dvd_report
                .diagnostic_notes
                .iter()
                .any(|n| n.contains("suspiciously small"))
        );

        // Blu-ray with BDMV/STREAM + AACS
        let bd = TestTempDir::new("disc_prot_bd");
        std::fs::create_dir_all(bd.path().join("BDMV").join("STREAM")).unwrap();
        std::fs::create_dir_all(bd.path().join("AACS")).unwrap();
        std::fs::write(
            bd.path().join("BDMV").join("STREAM").join("00001.m2ts"),
            vec![0u8; 1024],
        )
        .unwrap();

        let bd_report = inspect_disc_copy_protection(bd.path());
        assert!(bd_report.has_css_indicators);
        assert_eq!(bd_report.vob_count, 1);
        assert_eq!(bd_report.total_bytes, 1024);
        assert!(
            bd_report
                .diagnostic_notes
                .iter()
                .any(|n| n.contains("AACS copy protection"))
        );
    }

    #[test]
    fn test_compute_disc_fingerprint_determinism() {
        use crate::domain::ports::testing::TestTempDir;

        let dvd = TestTempDir::new("disc_fp_det");
        let vts = dvd.path().join("VIDEO_TS");
        std::fs::create_dir_all(&vts).unwrap();
        std::fs::write(vts.join("VIDEO_TS.IFO"), b"DVDVIDEO-VMG-V1").unwrap();

        let fp1 = compute_disc_fingerprint(dvd.path().to_str().unwrap());
        let fp2 = compute_disc_fingerprint(dvd.path().to_str().unwrap());
        assert_eq!(fp1, fp2);
        assert!(fp1.starts_with("disc_"));

        std::fs::write(vts.join("VIDEO_TS.IFO"), b"DVDVIDEO-VMG-V2-CHANGED").unwrap();
        let fp3 = compute_disc_fingerprint(dvd.path().to_str().unwrap());
        assert_ne!(fp1, fp3);
    }
}
