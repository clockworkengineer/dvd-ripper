use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use super::disc::{DriveBenchmarkReport, OpticalDiscFormat, TitleStreamDetails, TvEpisodeInfo};
use super::media::{FilmMetadata, SearchCandidate};

/// Execution status of an optical rip job.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum JobStatus {
    Pending,
    InProgress,
    Completed,
    Failed(String),
    Cancelled,
}

/// Dynamic progress metrics emitted during transcoding.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RipProgress {
    pub percent: f64,
    pub fps: String,
    pub speed: String,
    pub eta_secs: Option<u64>,
}

/// Historical record of a completed, cancelled, or failed rip.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RipRecord {
    #[serde(alias = "title_name")]
    pub title: String,
    pub media_type: String,
    pub output_path: String,
    pub timestamp: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_codec: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_lang: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitles_enabled: Option<bool>,
}

impl RipRecord {
    pub fn new(title: &str, media_type: &str, output_path: &str, status: &str) -> Self {
        let now = chrono::Local::now();
        Self {
            title: title.to_string(),
            media_type: media_type.to_string(),
            output_path: output_path.to_string(),
            timestamp: now.format("%Y-%m-%d %H:%M:%S").to_string(),
            status: status.to_string(),
            disc_label: None,
            year: None,
            duration_secs: None,
            file_size_bytes: None,
            video_codec: None,
            audio_lang: None,
            subtitles_enabled: None,
        }
    }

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
        let now = chrono::Local::now();
        Self {
            title: title.to_string(),
            media_type: media_type.to_string(),
            output_path: output_path.to_string(),
            timestamp: now.format("%Y-%m-%d %H:%M:%S").to_string(),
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
    pub id: String,
    pub title: String,
    pub media_type: String,
    pub drive: String,
    pub status: String,
    pub timestamp: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spool_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    #[serde(default)]
    pub progress: f64,
    #[serde(default)]
    pub priority: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_number: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub episode: Option<u32>,
}

/// Represents a tracked TV series season box set state across multi-disc insertions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BoxSetRecord {
    pub show_name: String,
    pub season: u32,
    pub last_episode: u32,
    pub total_discs_ripped: u32,
    pub updated_at: String,
}

/// Comprehensive progress and notification event emitted during ripping and discovery operations.
#[derive(Debug, Clone)]
pub enum ProgressEvent {
    Log(String),
    Metadata(FilmMetadata),
    SearchResults(Vec<SearchCandidate>),
    TvEpisodesDetected(Vec<TvEpisodeInfo>),
    TvEpisodeStarted {
        title_num: u32,
    },
    TvEpisodeCompleted {
        title_num: u32,
        output_path: PathBuf,
    },
    BenchmarkFinished(DriveBenchmarkReport),
    DetectedTitle {
        title_num: u32,
        duration_secs: f64,
    },
    TitleThumbnailReady {
        title_num: u32,
        image_bytes: Vec<u8>,
    },
    TitleStreamsProbed(TitleStreamDetails),
    DiscFormatDetected {
        format: OpticalDiscFormat,
        volume_label: Option<String>,
        drive_path: String,
        is_encrypted: bool,
    },
    PreviewClipReady(PathBuf),
    Progress {
        percent: f64,
        fps: String,
        speed: String,
    },
    Success(PathBuf),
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
