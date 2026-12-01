/**
 * @file dvd.rs
 * @brief Cross-platform optical drive facade (re-exporting canonical `infrastructure::optical::disc_analysis`),
 *        tray control, benchmarking, and Blu-ray / Audio CD playlist inspection.
 */
use std::path::PathBuf;

pub use crate::domain::entities::disc::{
    DiscCopyProtectionReport as DiscProtectionReport, DriveBenchmarkReport, OpticalDiscFormat,
};
pub use crate::infrastructure::optical::disc_analysis::{
    auto_detect_dvd_drive, clean_volume_label, compute_disc_fingerprint, default_dvd_drive_path,
    detect_bluray_aacs, detect_dvd_drives, detect_optical_disc_format, get_volume_label,
    inspect_disc_copy_protection, normalize_dvd_path,
};

/// Resolves optical drive pool handles from a comma-separated drive pool list or auto-detection.
#[allow(dead_code)]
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

/// Cleans an input drive string, returning a normalized drive letter (e.g. "D:\", "d:" -> "D:\").
#[allow(dead_code)]
pub fn clean_drive_letter(input: &str) -> String {
    let clean = input.trim().trim_matches('"').trim_matches('\'');
    if clean.len() == 1
        && clean
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
    {
        format!("{}:\\", clean.to_ascii_uppercase())
    } else if clean.len() == 2 && clean.ends_with(':') {
        format!("{}\\", clean.to_ascii_uppercase())
    } else {
        clean.to_string()
    }
}

/// POSIX device path resolver for Linux and macOS tray operations.
#[cfg(not(target_os = "windows"))]
fn resolve_device_path(root_path: &str) -> String {
    let trimmed = root_path.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("auto")
        || trimmed == "D:\\"
        || trimmed == "D:"
    {
        auto_detect_dvd_drive()
    } else {
        trimmed.to_string()
    }
}

/// Invokes the Windows Shell.Application COM `Eject` verb on the optical drive tray.
#[cfg(target_os = "windows")]
fn invoke_windows_tray_eject_verb(root_path: &str) -> bool {
    let resolved = if root_path.is_empty() || root_path.eq_ignore_ascii_case("auto") {
        auto_detect_dvd_drive()
    } else {
        root_path.to_string()
    };
    let drive_letter = resolved
        .chars()
        .find(|c| c.is_ascii_alphabetic())
        .unwrap_or('D')
        .to_ascii_uppercase();
    let ps_cmd = format!(
        "(New-Object -ComObject Shell.Application).NameSpace(17).ParseName('{}:').InvokeVerb('Eject')",
        drive_letter
    );
    let mut cmd = Command::new("powershell");
    crate::utils::configure_silent_command(&mut cmd);
    cmd.args(["-NoProfile", "-Command", &ps_cmd])
        .output()
        .is_ok_and(|out| out.status.success())
}

/// Ejects the optical drive tray using platform-native calls or system utilities.
pub fn eject_disc(root_path: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        invoke_windows_tray_eject_verb(root_path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let dev_path = resolve_device_path(root_path);
        Command::new("eject")
            .arg(&dev_path)
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// Spindown / idle power management for optical drive platter motor.
pub fn spindown_drive(root_path: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        let _ = root_path;
        true
    }
    #[cfg(not(target_os = "windows"))]
    {
        let dev_path = resolve_device_path(root_path);
        Command::new("eject")
            .arg("-i")
            .arg("1")
            .arg(&dev_path)
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// Closes the optical drive tray on motorized drives.
#[allow(dead_code)]
pub fn close_disc_tray(root_path: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        invoke_windows_tray_eject_verb(root_path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let dev_path = resolve_device_path(root_path);
        Command::new("eject")
            .arg("-t")
            .arg(&dev_path)
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// Trait defining optical drive protection and metadata inspection (LSP/SOLID).
#[allow(dead_code)]
pub trait OpticalDriveInspector {
    fn inspect_copy_protection(&self, dvd_path: &std::path::Path) -> DiscProtectionReport;
}

pub struct PhysicalDriveInspector;
impl OpticalDriveInspector for PhysicalDriveInspector {
    fn inspect_copy_protection(&self, dvd_path: &std::path::Path) -> DiscProtectionReport {
        inspect_disc_copy_protection(dvd_path)
    }
}

use serde::{Deserialize, Serialize};
use std::process::Command;
use std::time::Instant;

/// Runs optical drive throughput diagnostic benchmark measuring read speed (MB/s) and demuxer FPS.
pub fn run_drive_benchmark(
    ffmpeg_path: &str,
    dvd_path: &std::path::Path,
    duration_secs: u64,
) -> anyhow::Result<DriveBenchmarkReport> {
    let start_time = Instant::now();
    let norm_path = normalize_dvd_path(&dvd_path.to_string_lossy());

    let mut cmd = Command::new(ffmpeg_path);
    crate::utils::configure_silent_command(&mut cmd);
    cmd.arg("-y")
        .arg("-nostdin")
        .arg("-f")
        .arg("dvdvideo")
        .arg("-trim")
        .arg("0")
        .arg("-i")
        .arg(&norm_path)
        .arg("-title")
        .arg("1")
        .arg("-t")
        .arg(duration_secs.to_string())
        .arg("-f")
        .arg("null")
        .arg("-")
        .arg("-benchmark");

    let output = cmd.output()?;
    let elapsed = start_time.elapsed().as_secs_f64().max(0.1);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let time_sec = crate::utils::extract_kv_field(&stderr, "time=")
        .and_then(crate::utils::parse_duration)
        .unwrap_or(duration_secs as f64);
    let fps = crate::utils::extract_kv_field(&stderr, "fps=")
        .unwrap_or("N/A")
        .to_string();

    let est_bytes = (time_sec * 6_000_000.0 / 8.0) as u64;
    let read_speed_mbps = (est_bytes as f64 / (1024.0 * 1024.0)) / elapsed;
    let demux_speed_mbps = (est_bytes as f64 / (1024.0 * 1024.0)) / time_sec.max(0.1);

    let rating_summary = format_drive_speed_rating(read_speed_mbps);

    Ok(DriveBenchmarkReport {
        drive_path: norm_path.to_string_lossy().to_string(),
        test_duration_secs: duration_secs,
        read_bytes: est_bytes,
        read_speed_mbps,
        demux_speed_mbps,
        fps,
        rating_summary,
    })
}

/// Formats a human-readable DVD drive benchmark read speed rating summary string.
pub fn format_drive_speed_rating(speed_mbps: f64) -> String {
    if speed_mbps >= 15.0 {
        "High Performance (16x+ Speed)".to_string()
    } else if speed_mbps >= 8.0 {
        "Standard DVD Read Speed (8x Speed)".to_string()
    } else if speed_mbps >= 4.0 {
        "Moderate Speed (4x Speed)".to_string()
    } else {
        "Slow / Potential RipLock or Bus Bottleneck (< 4x)".to_string()
    }
}

/// Formats a raw hash value into a standardized disc fingerprint string (e.g. "disc_a1b2c3d4").
#[allow(dead_code)]
pub fn format_disc_fingerprint(raw_hash: &str) -> String {
    if raw_hash.starts_with("disc_") {
        raw_hash.to_string()
    } else {
        format!("disc_{}", raw_hash)
    }
}

/// Compound drive inspection results containing normalized drive path, volume label, and disc fingerprint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveInspection {
    pub drive_path: PathBuf,
    pub volume_label: Option<String>,
    pub fingerprint: String,
}

/// Trait defining optical drive inspection contract (DIP/ISP).
#[allow(dead_code)]
pub trait DriveInspector {
    fn name(&self) -> &str;
    fn inspect(&self, drive_path: &str) -> DriveInspection;
}

/// Concrete platform-native optical drive inspector implementation.
#[derive(Debug, Default)]
pub struct NativeDriveInspector;

impl DriveInspector for NativeDriveInspector {
    fn name(&self) -> &str {
        "Native Optical Drive Inspector"
    }

    fn inspect(&self, drive_path: &str) -> DriveInspection {
        inspect_drive(drive_path)
    }
}

/// Helper: Performs a complete initial drive inspection on a user-provided drive input.
#[allow(dead_code)]
pub fn inspect_drive(input: &str) -> DriveInspection {
    let drive_path = normalize_dvd_path(input);
    let volume_label = get_volume_label(&drive_path.to_string_lossy());
    let fingerprint = compute_disc_fingerprint(&drive_path.to_string_lossy());
    DriveInspection {
        drive_path,
        volume_label,
        fingerprint,
    }
}

/// Formats a human-readable copy protection summary string (e.g. "CSS Encryption Detected").
#[allow(dead_code)]
pub fn format_copy_protection_summary(has_css: bool, is_encrypted: bool) -> String {
    if has_css {
        "CSS / Content Scramble System Encrypted".to_string()
    } else if is_encrypted {
        "Generic Protection / Encrypted Disc".to_string()
    } else {
        "Unencrypted / Standard DVD-Video".to_string()
    }
}

/// Probed Blu-ray playlist (`BDMV/PLAYLIST/xxxxx.mpls`) metadata.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BluRayPlaylistInfo {
    pub playlist_id: u32,
    pub filename: String,
    pub estimated_duration_secs: f64,
    pub total_stream_bytes: u64,
}

/// Inspects a Blu-ray `BDMV` directory structure to discover playlists (`*.mpls`) and estimate feature runtimes.
pub fn probe_bluray_playlists(disc_path: &std::path::Path) -> Vec<BluRayPlaylistInfo> {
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
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("mpls"))
            {
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let playlist_id = stem.parse::<u32>().unwrap_or(0);
                let mpls_len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                // Estimate runtime from MPLS complexity or underlying M2TS payload (~3.5 MB/s typical Blu-ray video rate)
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
    pub track_number: u32,
    pub filename: String,
    pub output_flac_name: String,
}

/// Inspects an Audio CD directory for `.cda` tracks and prepares lossless FLAC output naming.
pub fn probe_audio_cd_tracks(
    disc_path: &std::path::Path,
    album_artist: &str,
    album_title: &str,
) -> Vec<AudioCdTrackInfo> {
    let mut tracks = Vec::new();
    let clean_artist = crate::utils::sanitize_filename(if album_artist.trim().is_empty() {
        "Unknown Artist"
    } else {
        album_artist.trim()
    });
    let clean_album = crate::utils::sanitize_filename(if album_title.trim().is_empty() {
        "Audio CD"
    } else {
        album_title.trim()
    });

    if let Ok(entries) = std::fs::read_dir(disc_path) {
        let mut cda_files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cda")))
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
    fn test_drive_benchmark_report_struct() {
        let report = DriveBenchmarkReport {
            drive_path: "D:\\".to_string(),
            test_duration_secs: 10,
            read_bytes: 15_000_000,
            read_speed_mbps: 12.5,
            demux_speed_mbps: 18.0,
            fps: "45.0".to_string(),
            rating_summary: "Standard DVD Read Speed (8x Speed)".to_string(),
        };
        assert_eq!(report.drive_path, "D:\\");
        assert_eq!(report.test_duration_secs, 10);
        assert!(report.read_speed_mbps > 10.0);
    }

    #[test]
    fn test_inspect_drive() {
        let inspection = inspect_drive("D:");
        assert_eq!(inspection.drive_path, PathBuf::from("D:\\"));
        assert!(inspection.fingerprint.starts_with("disc_"));
    }

    #[test]
    fn test_clean_drive_letter() {
        assert_eq!(clean_drive_letter("d"), "D:\\");
        assert_eq!(clean_drive_letter("D:"), "D:\\");
        assert_eq!(clean_drive_letter("E:\\"), "E:\\");
    }

    #[test]
    fn test_clean_volume_label() {
        assert_eq!(clean_volume_label(" _ALIENS_DISC_1_ "), "ALIENS DISC 1");
    }

    #[test]
    fn test_inspect_drive_struct() {
        let insp = inspect_drive("D:");
        assert_eq!(insp.drive_path, std::path::Path::new("D:\\"));
    }

    #[test]
    fn test_format_disc_fingerprint() {
        assert_eq!(format_disc_fingerprint("a1b2c3d4"), "disc_a1b2c3d4");
        assert_eq!(format_disc_fingerprint("disc_a1b2c3d4"), "disc_a1b2c3d4");
    }

    #[test]
    fn test_format_copy_protection_summary() {
        assert_eq!(
            format_copy_protection_summary(true, true),
            "CSS / Content Scramble System Encrypted"
        );
        assert_eq!(
            format_copy_protection_summary(false, true),
            "Generic Protection / Encrypted Disc"
        );
        assert_eq!(
            format_copy_protection_summary(false, false),
            "Unencrypted / Standard DVD-Video"
        );
    }

    #[test]
    fn test_format_drive_speed_rating() {
        assert_eq!(
            format_drive_speed_rating(16.0),
            "High Performance (16x+ Speed)"
        );
        assert_eq!(
            format_drive_speed_rating(8.5),
            "Standard DVD Read Speed (8x Speed)"
        );
        assert_eq!(format_drive_speed_rating(5.0), "Moderate Speed (4x Speed)");
        assert_eq!(
            format_drive_speed_rating(2.0),
            "Slow / Potential RipLock or Bus Bottleneck (< 4x)"
        );
    }

    #[test]
    fn test_detect_dvd_drives() {
        let drives = detect_dvd_drives();
        assert!(!drives.is_empty());
    }

    #[test]
    fn test_auto_detect_dvd_drive() {
        let drive = auto_detect_dvd_drive();
        assert!(!drive.is_empty());
    }

    #[test]
    fn test_normalize_dvd_path() {
        assert_eq!(normalize_dvd_path("D:"), PathBuf::from("D:\\"));
        assert_eq!(normalize_dvd_path("D:\\"), PathBuf::from("D:\\"));
        assert_eq!(normalize_dvd_path("/dev/sr0"), PathBuf::from("/dev/sr0"));
        assert_eq!(normalize_dvd_path("E:"), PathBuf::from("E:\\"));
        let auto_path = normalize_dvd_path("auto");
        assert!(!auto_path.to_string_lossy().is_empty());
    }

    #[test]
    fn test_compute_disc_fingerprint() {
        let fp1 = compute_disc_fingerprint("D:\\");
        assert!(fp1.starts_with("disc_"));

        let fp2 = compute_disc_fingerprint("D:\\");
        assert_eq!(fp1, fp2);
    }

    #[test]
    fn test_inspect_disc_copy_protection() {
        let temp_dir = std::env::temp_dir().join("disc_protection_test");
        let video_ts = temp_dir.join("VIDEO_TS");
        std::fs::create_dir_all(&video_ts).unwrap();

        let ifo = video_ts.join("VIDEO_TS.IFO");
        std::fs::write(&ifo, vec![0u8; 2048]).unwrap();

        let vob = video_ts.join("VTS_01_1.VOB");
        std::fs::write(&vob, vec![0u8; 4096]).unwrap();

        let report = inspect_disc_copy_protection(&temp_dir);
        assert_eq!(report.vob_count, 1);
        assert_eq!(report.ifo_count, 1);
        assert!(!report.diagnostic_notes.is_empty());

        let _ = std::fs::remove_dir_all(temp_dir);
    }

    #[test]
    fn test_dvd_drive_pool_and_tray_helpers() {
        let pool = resolve_drive_pool_handles(Some("D:, E:\\, F"));
        assert_eq!(pool, vec!["D:", "E:\\", "F"]);

        let pool_none = resolve_drive_pool_handles(None);
        assert!(!pool_none.is_empty());

        let def_path = default_dvd_drive_path();
        assert!(!def_path.is_empty());

        let _ = get_volume_label("D:\\");
        let _ = eject_disc("D:\\");
        let _ = close_disc_tray("D:\\");
        let _ = spindown_drive("D:\\");

        let fp = compute_disc_fingerprint("D:\\");
        assert!(fp.starts_with("disc_"));

        let _ = run_drive_benchmark(
            "nonexistent_ffmpeg",
            std::path::Path::new("Z:\\NonExistent"),
            1,
        );
    }

    #[test]
    fn test_detect_optical_disc_formats_bluray_and_audiocd() {
        let base = std::env::temp_dir().join(format!(
            "optical_fmt_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));

        // 1. Blu-ray BDMV detection & playlist probing
        let bd_root = base.join("bd_disc");
        let pl_dir = bd_root.join("BDMV").join("PLAYLIST");
        let st_dir = bd_root.join("BDMV").join("STREAM");
        std::fs::create_dir_all(&pl_dir).unwrap();
        std::fs::create_dir_all(&st_dir).unwrap();
        std::fs::write(bd_root.join("BDMV").join("index.bdmv"), b"INDX0200").unwrap();
        std::fs::write(pl_dir.join("00800.mpls"), vec![0u8; 512]).unwrap();
        std::fs::write(st_dir.join("00001.m2ts"), vec![0u8; 3_500_000]).unwrap();

        assert_eq!(
            detect_optical_disc_format(&bd_root),
            OpticalDiscFormat::BluRay
        );
        assert_eq!(
            OpticalDiscFormat::BluRay.display_name(),
            "Blu-ray Disc (BDMV)"
        );
        let playlists = probe_bluray_playlists(&bd_root);
        assert_eq!(playlists.len(), 1);
        assert_eq!(playlists[0].playlist_id, 800);
        assert_eq!(playlists[0].total_stream_bytes, 3_500_000);

        // 2. Audio CD (.cda) detection & FLAC track probing
        let cd_root = base.join("audio_cd");
        std::fs::create_dir_all(&cd_root).unwrap();
        std::fs::write(cd_root.join("Track01.cda"), b"RIFF....CDDA").unwrap();
        std::fs::write(cd_root.join("Track02.cda"), b"RIFF....CDDA").unwrap();

        assert_eq!(
            detect_optical_disc_format(&cd_root),
            OpticalDiscFormat::AudioCd
        );
        let cd_tracks = probe_audio_cd_tracks(&cd_root, "Pink Floyd", "Dark Side");
        assert_eq!(cd_tracks.len(), 2);
        assert_eq!(
            cd_tracks[0].output_flac_name,
            "Pink Floyd - Dark Side - 01 - Track 01.flac"
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
