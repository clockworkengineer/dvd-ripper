//! Rip job lifecycle, progress metrics, history records, queue items, and streaming events.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use super::disc::{DriveBenchmarkReport, OpticalDiscFormat, TitleStreamDetails, TvEpisodeInfo};
use super::media::{FilmMetadata, SearchCandidate};

/// Execution status of an optical rip job.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum JobStatus {
    /// Job is queued and waiting to start.
    Pending,
    /// Job is actively ripping or transcoding.
    InProgress,
    /// Job finished successfully.
    Completed,
    /// Job terminated with an error message.
    Failed(String),
    /// Job was cancelled before completion.
    Cancelled,
}

/// Dynamic progress metrics emitted during transcoding.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RipProgress {
    /// Completion percentage in `0.0..=100.0`.
    pub percent: f64,
    /// Formatted instantaneous encoding frame rate.
    pub fps: String,
    /// Formatted realtime encoding speed multiplier (for example, `"1.8x"`).
    pub speed: String,
    /// Estimated remaining time in seconds, if known.
    pub eta_secs: Option<u64>,
}

/// Historical record of a completed, cancelled, or failed rip.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RipRecord {
    /// Display title of the ripped movie or episode.
    #[serde(alias = "title_name")]
    pub title: String,
    /// Media category label (for example, `"Movie"` or `"TV"`).
    pub media_type: String,
    /// Filesystem path of the produced output file.
    pub output_path: String,
    /// UTC timestamp string recording when the rip finished.
    pub timestamp: String,
    /// Outcome status label (for example, `"Completed"`, `"Cancelled"`, or `"Failed"`).
    pub status: String,
    /// Optional optical disc volume label recorded during ripping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_label: Option<String>,
    /// Optional release year of the ripped title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u32>,
    /// Optional duration of the ripped title in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<f64>,
    /// Optional final output file size in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size_bytes: Option<u64>,
    /// Optional video codec identifier used for encoding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_codec: Option<String>,
    /// Optional primary audio language code retained in the output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_lang: Option<String>,
    /// Optional flag indicating whether subtitles were included in the output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitles_enabled: Option<bool>,
}

impl RipRecord {
    /// Creates a new [`RipRecord`] with core fields and the current UTC timestamp.
    pub fn new(title: &str, media_type: &str, output_path: &str, status: &str) -> Self {
        Self::with_details(
            title,
            media_type,
            output_path,
            status,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )
    }

    /// Creates a new [`RipRecord`] populated with full optional diagnostic and encoding metadata.
    #[allow(clippy::too_many_arguments)]
    pub fn with_details(
        title: &str,
        media_type: &str,
        output_path: &str,
        status: &str,
        disc_label: Option<String>,
        year: Option<u32>,
        duration_secs: Option<f64>,
        file_size_bytes: Option<u64>,
        video_codec: Option<String>,
        audio_lang: Option<String>,
        subtitles_enabled: Option<bool>,
    ) -> Self {
        Self {
            title: title.to_string(),
            media_type: media_type.to_string(),
            output_path: output_path.to_string(),
            timestamp: crate::domain::time::now_utc_timestamp_str(),
            status: status.to_string(),
            disc_label,
            year,
            duration_secs,
            file_size_bytes,
            video_codec,
            audio_lang,
            subtitles_enabled,
        }
    }
}

/// Represents a single queued ripping job item in the batch processing engine.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct JobItem {
    /// Unique identifier for the queued job.
    pub id: String,
    /// Human-readable title of the film or TV episode.
    pub title: String,
    /// Media category label (for example, `"Movie"` or `"TV"`).
    pub media_type: String,
    /// Optical drive path or source identifier associated with the job.
    pub drive: String,
    /// Current lifecycle state label of the queued job.
    pub status: String,
    /// UTC timestamp string indicating when the job was created or updated.
    pub timestamp: String,
    /// Optional temporary spool directory or image path staged prior to transcoding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spool_path: Option<String>,
    /// Optional final destination path for the encoded media file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    /// Current completion percentage in `0.0..=100.0`.
    #[serde(default)]
    pub progress: f64,
    /// Scheduling priority where higher values indicate higher urgency.
    #[serde(default)]
    pub priority: u8,
    /// Optional 1-based optical disc title number targeted by the job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_number: Option<u32>,
    /// Optional season number for television series jobs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season: Option<u32>,
    /// Optional episode number for television series jobs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode: Option<u32>,
}

/// Represents a tracked TV series season box set state across multi-disc insertions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BoxSetRecord {
    /// Name of the television series being tracked.
    pub show_name: String,
    /// Season number of the box set.
    pub season: u32,
    /// Highest episode number ripped so far for this season.
    pub last_episode: u32,
    /// Total number of discs ripped for this season box set.
    pub total_discs_ripped: u32,
    /// UTC timestamp string recording the most recent update.
    pub updated_at: String,
}

/// Comprehensive progress and notification event emitted during ripping and discovery operations.
#[derive(Debug, Clone)]
pub enum ProgressEvent {
    /// Informational or diagnostic log line.
    Log(String),
    /// Resolved film or TV series metadata.
    Metadata(FilmMetadata),
    /// Candidate matches returned by an online metadata search.
    SearchResults(Vec<SearchCandidate>),
    /// Detected TV episode title candidates on the current disc.
    TvEpisodesDetected(Vec<TvEpisodeInfo>),
    /// Notification that ripping has started for a specific TV episode title.
    TvEpisodeStarted {
        /// 1-based disc title number that started ripping.
        title_num: u32,
    },
    /// Notification that a specific TV episode title finished ripping.
    TvEpisodeCompleted {
        /// 1-based disc title number that completed.
        title_num: u32,
        /// Output file path produced for the episode.
        output_path: PathBuf,
    },
    /// Completed optical drive throughput benchmark report.
    BenchmarkFinished(DriveBenchmarkReport),
    /// Error message describing why a drive benchmark failed.
    BenchmarkFailed(String),
    /// Error message describing why disc or title detection failed.
    DetectionFailed(String),
    /// Computed perceptual auto-CRF calibration result.
    AutoCrfReady {
        /// Selected Constant Rate Factor value.
        crf: u8,
        /// Measured mean SSIM quality score across sampled clips.
        mean_ssim: f64,
    },
    /// Individual title discovered during disc inspection.
    DetectedTitle {
        /// 1-based title number on the disc.
        title_num: u32,
        /// Probed duration of the title in seconds.
        duration_secs: f64,
    },
    /// Extracted preview thumbnail image bytes for a disc title.
    TitleThumbnailReady {
        /// 1-based title number associated with the thumbnail.
        title_num: u32,
        /// Encoded JPEG/PNG thumbnail bytes.
        image_bytes: Vec<u8>,
    },
    /// Full stream and chapter details probed for a title.
    TitleStreamsProbed(TitleStreamDetails),
    /// Detected optical media format and encryption status for a drive.
    DiscFormatDetected {
        /// Classified optical disc format.
        format: OpticalDiscFormat,
        /// Optional disc volume label.
        volume_label: Option<String>,
        /// Optical drive path where the disc was detected.
        drive_path: String,
        /// Whether copy protection or encryption indicators were detected.
        is_encrypted: bool,
    },
    /// Path to a generated short video preview clip.
    PreviewClipReady(PathBuf),
    /// Live transcoding progress update.
    Progress {
        /// Completion percentage in `0.0..=100.0`.
        percent: f64,
        /// Formatted instantaneous frame rate string.
        fps: String,
        /// Formatted realtime speed multiplier string.
        speed: String,
    },
    /// Ripping completed successfully and produced the given output path.
    Success(PathBuf),
    /// Ripping or processing failed with an error description.
    Error(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rip_record_new_and_with_details() {
        let basic = RipRecord::new("Aliens", "Movie", "/out/Aliens.mkv", "Completed");
        assert_eq!(basic.title, "Aliens");
        assert_eq!(basic.media_type, "Movie");
        assert_eq!(basic.output_path, "/out/Aliens.mkv");
        assert_eq!(basic.status, "Completed");
        assert!(!basic.timestamp.is_empty());
        assert!(basic.disc_label.is_none());
        assert!(basic.year.is_none());
        assert!(basic.subtitles_enabled.is_none());

        let detailed = RipRecord::with_details(
            "Blade Runner",
            "Movie",
            "/out/Blade Runner (1982).mkv",
            "Completed",
            Some("BLADE_RUNNER".to_string()),
            Some(1982),
            Some(7020.0),
            Some(4_500_000_000),
            Some("h265".to_string()),
            Some("eng".to_string()),
            Some(true),
        );
        assert_eq!(detailed.disc_label.as_deref(), Some("BLADE_RUNNER"));
        assert_eq!(detailed.year, Some(1982));
        assert_eq!(detailed.duration_secs, Some(7020.0));
        assert_eq!(detailed.file_size_bytes, Some(4_500_000_000));
        assert_eq!(detailed.video_codec.as_deref(), Some("h265"));
        assert_eq!(detailed.audio_lang.as_deref(), Some("eng"));
        assert_eq!(detailed.subtitles_enabled, Some(true));
    }

    #[test]
    fn test_rip_record_serde_alias_and_skip_none() {
        let basic = RipRecord::new("Inception", "Movie", "/out/Inception.mp4", "Completed");
        let json = serde_json::to_string(&basic).unwrap();
        assert!(!json.contains("disc_label"));
        assert!(!json.contains("video_codec"));

        let legacy_json = r#"{
            "title_name": "Legacy Movie",
            "media_type": "Movie",
            "output_path": "/out/legacy.mp4",
            "timestamp": "2025-01-01 12:00:00",
            "status": "Success"
        }"#;
        let parsed: RipRecord = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.title, "Legacy Movie");
        assert_eq!(parsed.status, "Success");
        assert!(parsed.year.is_none());
    }

    #[test]
    fn test_job_status_progress_item_and_boxset_serde() {
        let status = JobStatus::Failed("IO error".to_string());
        let status_json = serde_json::to_string(&status).unwrap();
        assert_eq!(
            serde_json::from_str::<JobStatus>(&status_json).unwrap(),
            status
        );

        let progress = RipProgress {
            percent: 42.5,
            fps: "58.2".to_string(),
            speed: "1.94x".to_string(),
            eta_secs: Some(120),
        };
        let progress_json = serde_json::to_string(&progress).unwrap();
        assert_eq!(
            serde_json::from_str::<RipProgress>(&progress_json).unwrap(),
            progress
        );

        let minimal_job_json = r#"{
            "id": "job_1",
            "title": "Show",
            "media_type": "TV",
            "drive": "D:\\",
            "status": "Queued",
            "timestamp": "2026-01-01 00:00:00"
        }"#;
        let job: JobItem = serde_json::from_str(minimal_job_json).unwrap();
        assert_eq!(job.progress, 0.0);
        assert_eq!(job.priority, 0);
        assert!(job.season.is_none());

        let boxset = BoxSetRecord {
            show_name: "Firefly".to_string(),
            season: 1,
            last_episode: 4,
            total_discs_ripped: 1,
            updated_at: "2026-01-01 00:00:00".to_string(),
        };
        let boxset_json = serde_json::to_string(&boxset).unwrap();
        assert_eq!(
            serde_json::from_str::<BoxSetRecord>(&boxset_json).unwrap(),
            boxset
        );
    }
}
