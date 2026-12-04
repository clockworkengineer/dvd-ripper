//! Use case for executing single movie or TV episode ripping jobs.

use anyhow::Result;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::lifecycle::{RipLifecycleExecutor, RipLifecycleSpec};
use crate::domain::entities::media::FilmMetadata;
use crate::domain::ports::notification::Notifier;
use crate::domain::ports::storage::{DiskSpaceGuard, HistoryRepository};
use crate::domain::ports::transcoder::{ProgressObserver, TranscodeJob, Transcoder};

/// Request parameter object for executing a single movie or episode ripping job.
#[derive(Debug, Clone)]
pub struct RipSingleTitleRequest {
    /// Path to the source optical drive or mounted DVD folder.
    pub source_dvd: PathBuf,
    /// 1-based DVD title number to extract.
    pub title_number: u32,
    /// Destination path for the ripped output file.
    pub output_path: PathBuf,
    /// Human-readable title displayed in logs, history records, and notifications.
    pub display_title: String,
    /// Expected runtime in seconds used to compute progress percentages, if known.
    pub expected_duration_secs: Option<f64>,
    /// Optional resolved film or series metadata used for NFO sidecar generation.
    pub metadata: Option<FilmMetadata>,
    /// Minimum required free disk space in gigabytes on the destination partition.
    pub min_free_gb: u64,
}

impl RipSingleTitleRequest {
    /// Creates a new fluent builder for constructing a [`RipSingleTitleRequest`].
    ///
    /// # Parameters
    /// - `source_dvd`: Path to optical disc drive or mounted DVD folder.
    /// - `title_number`: Optical disc title index (1-based).
    /// - `output_path`: Target file destination (e.g., `Movie.mp4`).
    ///
    /// # Examples
    ///
    /// ```
    /// use dvd_ripper::application::RipSingleTitleRequest;
    ///
    /// let request = RipSingleTitleRequest::builder("D:\\", 1, "C:\\Videos\\Movie.mp4")
    ///     .display_title("The Matrix")
    ///     .min_free_gb(15)
    ///     .build()
    ///     .unwrap();
    ///
    /// assert_eq!(request.title_number, 1);
    /// assert_eq!(request.display_title, "The Matrix");
    /// ```
    ///
    /// # Panics
    /// Never panics.
    pub fn builder(
        source_dvd: impl Into<PathBuf>,
        title_number: u32,
        output_path: impl Into<PathBuf>,
    ) -> RipSingleTitleRequestBuilder {
        RipSingleTitleRequestBuilder::new(source_dvd, title_number, output_path)
    }
}

/// Fluent builder for constructing [`RipSingleTitleRequest`] instances.
#[derive(Debug, Clone)]
pub struct RipSingleTitleRequestBuilder {
    source_dvd: PathBuf,
    title_number: u32,
    output_path: PathBuf,
    display_title: Option<String>,
    expected_duration_secs: Option<f64>,
    metadata: Option<FilmMetadata>,
    min_free_gb: u64,
}

impl RipSingleTitleRequestBuilder {
    /// Creates a new [`RipSingleTitleRequestBuilder`] for the given disc path, title index, and output path.
    pub fn new(
        source_dvd: impl Into<PathBuf>,
        title_number: u32,
        output_path: impl Into<PathBuf>,
    ) -> Self {
        Self {
            source_dvd: source_dvd.into(),
            title_number,
            output_path: output_path.into(),
            display_title: None,
            expected_duration_secs: None,
            metadata: None,
            min_free_gb: 10,
        }
    }

    /// Sets the human-readable display title for logs, notifications, and history records.
    pub fn display_title(mut self, title: impl Into<String>) -> Self {
        self.display_title = Some(title.into());
        self
    }

    /// Sets the expected title duration in seconds for progress reporting.
    pub fn expected_duration(mut self, secs: f64) -> Self {
        self.expected_duration_secs = Some(secs);
        self
    }

    /// Attaches resolved [`FilmMetadata`] for NFO sidecar generation and media classification.
    pub fn metadata(mut self, metadata: FilmMetadata) -> Self {
        self.metadata = Some(metadata);
        self
    }

    /// Sets the minimum required free disk space threshold in gigabytes.
    pub fn min_free_gb(mut self, gb: u64) -> Self {
        self.min_free_gb = gb;
        self
    }

    /// Finalizes and returns the configured [`RipSingleTitleRequest`].
    pub fn build(self) -> Result<RipSingleTitleRequest> {
        let display_title = self.display_title.unwrap_or_else(|| {
            self.output_path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| format!("Title {}", self.title_number))
        });

        Ok(RipSingleTitleRequest {
            source_dvd: self.source_dvd,
            title_number: self.title_number,
            output_path: self.output_path,
            display_title,
            expected_duration_secs: self.expected_duration_secs,
            metadata: self.metadata,
            min_free_gb: self.min_free_gb,
        })
    }
}

/// Use case that orchestrates the single-title ripping workflow:
/// 1. Verifies free disk space threshold.
/// 2. Dispatches RipStarted notification.
/// 3. Executes transcoding with live progress observer.
/// 4. Generates sidecar .nfo file and saves artwork if metadata exists.
/// 5. Records event in persistent history.
/// 6. Dispatches RipSuccess, RipCancelled, or RipFailed notification.
pub struct RipSingleTitleUseCase {
    transcoder: Arc<dyn Transcoder>,
    lifecycle: RipLifecycleExecutor,
}

impl RipSingleTitleUseCase {
    /// Creates a new [`RipSingleTitleUseCase`] with the required domain port implementations.
    pub fn new(
        transcoder: Arc<dyn Transcoder>,
        notifier: Arc<dyn Notifier>,
        disk_guard: Arc<dyn DiskSpaceGuard>,
        history_repo: Arc<dyn HistoryRepository>,
    ) -> Self {
        Self {
            transcoder,
            lifecycle: RipLifecycleExecutor::new(notifier, disk_guard, history_repo),
        }
    }

    /// Executes the single-title ripping workflow.
    ///
    /// # Parameters
    /// - `request`: Specification for source disc, title, and output path.
    /// - `observer`: Optional progress and log stream callback handler.
    /// - `cancel_flag`: Optional cooperative thread cancellation token.
    ///
    /// # Errors
    /// Returns [`DvdError::InsufficientDiskSpace`](crate::domain::entities::error::DvdError::InsufficientDiskSpace)
    /// if available free space falls below `min_free_gb`.
    /// Returns an error if the underlying transcoder fails or process execution errors out.
    ///
    /// # Panics
    /// Never panics.
    pub fn execute(
        &self,
        request: &RipSingleTitleRequest,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        self.execute_with_chapter_range(request, None, observer, cancel_flag)
    }

    /// Executes the single-title ripping workflow constrained to an optional `(start_chapter, end_chapter)` span.
    pub fn execute_with_chapter_range(
        &self,
        request: &RipSingleTitleRequest,
        chapter_range: Option<(u32, u32)>,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        let media_type = if request.metadata.as_ref().is_some_and(|m| m.is_series) {
            "tv"
        } else {
            "movie"
        };

        let spec = RipLifecycleSpec {
            source_dvd: &request.source_dvd,
            output_path: &request.output_path,
            extra_space_check_paths: &[],
            min_free_gb: request.min_free_gb,
            display_title: &request.display_title,
            media_type,
            volume_label: None,
            metadata: request.metadata.as_ref(),
            codec: None,
        };

        self.lifecycle.execute(
            &spec,
            cancel_flag.as_ref(),
            |_| None,
            || {
                let job = TranscodeJob {
                    source_dvd: &request.source_dvd,
                    title_number: request.title_number,
                    output_path: &request.output_path,
                    display_title: &request.display_title,
                    expected_duration_secs: request.expected_duration_secs,
                };
                if chapter_range.is_some() {
                    self.transcoder.transcode_chapter_range(
                        &job,
                        chapter_range,
                        observer,
                        cancel_flag.clone(),
                    )?;
                } else {
                    self.transcoder
                        .transcode(&job, observer, cancel_flag.clone())?;
                }
                if let Some(obs) = observer {
                    obs.on_title_complete(request.title_number, &request.output_path);
                }
                Ok(())
            },
        )
    }
}
