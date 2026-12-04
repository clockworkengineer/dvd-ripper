//! FFmpeg optical drive read-throughput diagnostic benchmark service.

use crate::domain::entities::disc::DriveBenchmarkReport;
use crate::domain::ports::benchmark::DriveBenchmarkService;
use crate::infrastructure::ffmpeg::progress_parser::{extract_kv_field, parse_duration};
use crate::infrastructure::optical::disc_analysis::normalize_dvd_path;
use crate::infrastructure::system::process::configure_silent_command;
use anyhow::Result;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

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

/// Runs an optical drive throughput diagnostic benchmark measuring read speed (MB/s) and demuxer FPS.
pub fn run_drive_benchmark(
    ffmpeg_path: &str,
    dvd_path: &Path,
    duration_secs: u64,
) -> Result<DriveBenchmarkReport> {
    let start_time = Instant::now();
    let norm_path = normalize_dvd_path(&dvd_path.to_string_lossy());
    let safe_src = crate::infrastructure::system::validate_local_media_input_path(&norm_path)?;
    let clamped_duration = duration_secs.clamp(1, 300);

    let mut cmd = Command::new(ffmpeg_path);
    configure_silent_command(&mut cmd);
    cmd.args(["-y", "-nostdin", "-f", "dvdvideo", "-trim", "0", "-i"])
        .arg(&safe_src)
        .args(["-title", "1", "-t"])
        .arg(clamped_duration.to_string())
        .args(["-f", "null", "-", "-benchmark"]);

    let output = crate::infrastructure::system::run_command_with_timeout(
        cmd,
        std::time::Duration::from_secs(clamped_duration + 30),
        crate::infrastructure::system::DEFAULT_MAX_CMD_OUTPUT_BYTES,
    )?;
    let elapsed = start_time.elapsed().as_secs_f64().max(0.1);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let time_sec = extract_kv_field(&stderr, "time=")
        .and_then(parse_duration)
        .unwrap_or(duration_secs as f64);
    let fps = extract_kv_field(&stderr, "fps=")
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

/// Concrete [`DriveBenchmarkService`] implementation using FFmpeg optical reading diagnostics.
#[derive(Debug, Clone)]
pub struct FfmpegDriveBenchmarkService {
    ffmpeg_path: String,
}

impl FfmpegDriveBenchmarkService {
    /// Creates a new `FfmpegDriveBenchmarkService` backed by the specified `ffmpeg` executable.
    pub fn new(ffmpeg_path: impl Into<String>) -> Self {
        Self {
            ffmpeg_path: ffmpeg_path.into(),
        }
    }
}

impl DriveBenchmarkService for FfmpegDriveBenchmarkService {
    fn benchmark(&self, drive_path: &Path, duration_secs: u64) -> Result<DriveBenchmarkReport> {
        run_drive_benchmark(&self.ffmpeg_path, drive_path, duration_secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_benchmark_service_and_speed_ratings() {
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

        let service = FfmpegDriveBenchmarkService::new("ffmpeg");
        assert_eq!(service.ffmpeg_path, "ffmpeg");
        let cloned = service.clone();
        assert_eq!(format!("{:?}", service), format!("{:?}", cloned));
        let _ = service.benchmark(Path::new("Z:\\NonExistent_Drive"), 1);
    }
}
