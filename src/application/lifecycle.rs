//! Shared application lifecycle coordinator for recording job completion and notifying observers (DRY).

use crate::domain::entities::error::DvdError;
use crate::domain::entities::job::RipRecord;
use crate::domain::entities::media::FilmMetadata;
use crate::domain::ports::notification::{NotificationEvent, Notifier};
use crate::domain::ports::storage::{DiskSpaceGuard, HistoryRepository};
use anyhow::Result;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Context parameter object for recording rip or dump outcomes.
#[derive(Debug, Clone)]
pub struct RipOutcomeContext<'a> {
    /// Human-readable display title recorded in history and notifications.
    pub display_title: &'a str,
    /// Media category label (e.g. `"movie"`, `"tv"`, or `"ISO Image"`).
    pub media_type: &'a str,
    /// Primary destination output file path.
    pub output_path: &'a Path,
    /// Optional raw optical disc volume label.
    pub volume_label: Option<String>,
    /// Optional release year associated with the media item.
    pub year: Option<u32>,
    /// Elapsed execution time in seconds.
    pub duration_secs: f64,
    /// Total bytes written to the destination, if measured directly.
    pub bytes_written: Option<u64>,
    /// Video codec identifier used for the rip, if applicable.
    pub codec: Option<String>,
}

/// Lifecycle specification passed to [`RipLifecycleExecutor::execute`].
pub struct RipLifecycleSpec<'a> {
    /// Source optical drive path or mounted DVD directory.
    pub source_dvd: &'a Path,
    /// Primary target output file path whose parent directory is checked for free space.
    pub output_path: &'a Path,
    /// Additional target file paths whose parent directories must also pass disk-space checks.
    pub extra_space_check_paths: &'a [&'a Path],
    /// Minimum required free disk space in gigabytes.
    pub min_free_gb: u64,
    /// Human-readable title displayed in notifications and history records.
    pub display_title: &'a str,
    /// Media category label recorded in history upon completion.
    pub media_type: &'a str,
    /// Optional raw optical disc volume label.
    pub volume_label: Option<String>,
    /// Optional resolved film or series metadata for NFO sidecar generation.
    pub metadata: Option<&'a FilmMetadata>,
    /// Optional video codec identifier recorded in rip history.
    pub codec: Option<String>,
}

/// Shared application lifecycle executor coordinating disk space guards, start notifications,
/// timing, optional NFO sidecar generation, history recording, and outcome notifications (DRY).
#[derive(Clone)]
pub struct RipLifecycleExecutor {
    /// Notification dispatcher port for start, success, cancel, and failure events.
    pub notifier: Arc<dyn Notifier>,
    /// Disk space guard port verifying free storage before starting a job.
    pub disk_guard: Arc<dyn DiskSpaceGuard>,
    /// Persistent history repository port recording job outcomes.
    pub history_repo: Arc<dyn HistoryRepository>,
}

impl RipLifecycleExecutor {
    /// Creates a new [`RipLifecycleExecutor`] with the given notification, disk guard, and history ports.
    pub fn new(
        notifier: Arc<dyn Notifier>,
        disk_guard: Arc<dyn DiskSpaceGuard>,
        history_repo: Arc<dyn HistoryRepository>,
    ) -> Self {
        Self {
            notifier,
            disk_guard,
            history_repo,
        }
    }

    /// Executes `run_fn` wrapped in the canonical rip/dump lifecycle:
    /// 1. Verifies free space on primary output parent + any extra target directories.
    /// 2. Emits `NotificationEvent::RipStarted`.
    /// 3. Measures execution duration of `run_fn`.
    /// 4. On success, optionally writes an `.nfo` sidecar when `spec.metadata` is set.
    /// 5. Records history and dispatches `RipSuccess` / `RipCancelled` / `RipFailed`.
    pub fn execute<T, F, B>(
        &self,
        spec: &RipLifecycleSpec<'_>,
        cancel_flag: Option<&Arc<AtomicBool>>,
        bytes_extractor: B,
        run_fn: F,
    ) -> Result<T>
    where
        F: FnOnce() -> Result<T>,
        B: FnOnce(&T) -> Option<u64>,
    {
        let primary_parent = spec
            .output_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(spec.output_path);
        self.disk_guard
            .check_free_space(primary_parent, spec.min_free_gb)?;

        for extra_path in spec.extra_space_check_paths {
            let parent = extra_path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(extra_path);
            self.disk_guard.check_free_space(parent, spec.min_free_gb)?;
        }

        let drive_str = spec.source_dvd.to_string_lossy();
        let _ = self.notifier.send(&NotificationEvent::RipStarted {
            title: spec.display_title,
            drive: &drive_str,
        });

        let start_time = std::time::Instant::now();
        let result = run_fn();
        let duration_secs = start_time.elapsed().as_secs_f64();

        let bytes_written = if let Ok(ref val) = result {
            if let Some(meta) = spec.metadata {
                let _ = crate::infrastructure::storage::nfo_writer::generate_nfo_file(
                    spec.output_path,
                    meta,
                    if meta.is_series { "tvshow" } else { "movie" },
                );
            }
            bytes_extractor(val)
        } else {
            None
        };

        let outcome_ctx = RipOutcomeContext {
            display_title: spec.display_title,
            media_type: spec.media_type,
            output_path: spec.output_path,
            volume_label: spec.volume_label.clone(),
            year: spec.metadata.and_then(|m| m.year),
            duration_secs,
            bytes_written,
            codec: spec.codec.clone(),
        };

        record_and_notify_outcome(
            result,
            outcome_ctx,
            self.history_repo.as_ref(),
            self.notifier.as_ref(),
            cancel_flag,
        )
    }
}

/// Records history and dispatches notifications for use cases upon completion or failure.
pub fn record_and_notify_outcome<T>(
    result: Result<T>,
    ctx: RipOutcomeContext<'_>,
    history_repo: &dyn HistoryRepository,
    notifier: &dyn Notifier,
    cancel_flag: Option<&Arc<AtomicBool>>,
) -> Result<T> {
    let out_str = ctx.output_path.to_string_lossy();
    match result {
        Ok(val) => {
            let record = RipRecord::with_details(
                ctx.display_title,
                ctx.media_type,
                &out_str,
                "Completed",
                ctx.volume_label,
                ctx.year,
                Some(ctx.duration_secs),
                ctx.bytes_written
                    .or_else(|| std::fs::metadata(ctx.output_path).ok().map(|m| m.len())),
                ctx.codec,
                None,
                None,
            );
            let _ = history_repo.append_record(&record, None);

            let _ = notifier.send(&NotificationEvent::RipSuccess {
                title: ctx.display_title,
                output_file: &out_str,
                duration_secs: ctx.duration_secs,
            });

            Ok(val)
        }
        Err(e) => {
            if DvdError::is_cancelled(&e, cancel_flag) {
                let record =
                    RipRecord::new(ctx.display_title, ctx.media_type, &out_str, "Cancelled");
                let _ = history_repo.append_record(&record, None);

                let _ = notifier.send(&NotificationEvent::RipCancelled {
                    title: ctx.display_title,
                });

                Err(DvdError::Cancelled.into())
            } else {
                let err_str = e.to_string();
                let record = RipRecord::new(ctx.display_title, ctx.media_type, &out_str, "Failed");
                let _ = history_repo.append_record(&record, None);

                let _ = notifier.send(&NotificationEvent::RipFailed {
                    title: ctx.display_title,
                    error_message: &err_str,
                });

                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::{InMemoryHistoryRepository, RecordingNotifier};

    #[test]
    fn test_record_and_notify_outcome_success() {
        let history = InMemoryHistoryRepository::new();
        let notifier = RecordingNotifier::new();
        let dummy_path = Path::new("test_out.mp4");

        let ctx = RipOutcomeContext {
            display_title: "Test Film",
            media_type: "Movie",
            output_path: dummy_path,
            volume_label: None,
            year: Some(2021),
            duration_secs: 100.0,
            bytes_written: Some(1024),
            codec: Some("h264".to_string()),
        };

        let res = record_and_notify_outcome(Ok(42), ctx, &history, &notifier, None);
        assert_eq!(res.unwrap(), 42);

        let records = history.load_history(None);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].status, "Completed");
        assert_eq!(records[0].title, "Test Film");

        assert_eq!(notifier.events().len(), 1);
    }

    #[test]
    fn test_record_and_notify_outcome_cancelled() {
        let history = InMemoryHistoryRepository::new();
        let notifier = RecordingNotifier::new();
        let dummy_path = Path::new("test_cancel.mp4");
        let flag = Arc::new(AtomicBool::new(true));

        let ctx = RipOutcomeContext {
            display_title: "Cancelled Film",
            media_type: "Movie",
            output_path: dummy_path,
            volume_label: None,
            year: None,
            duration_secs: 50.0,
            bytes_written: None,
            codec: None,
        };

        let res: Result<()> = record_and_notify_outcome(
            Err(anyhow::anyhow!("Operation cancelled")),
            ctx,
            &history,
            &notifier,
            Some(&flag),
        );
        assert!(res.is_err());

        let records = history.load_history(None);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].status, "Cancelled");
    }

    #[test]
    fn test_lifecycle_executor_nfo_generation_extra_space_checks_and_failure() {
        use crate::domain::ports::testing::{FixedDiskSpaceGuard, TestTempDir};

        let dir = TestTempDir::new("lifecycle_exec");
        let out_file = dir.file("Aliens (1986).mkv");
        let extra_file = dir.file("master.mkv");

        let history = Arc::new(InMemoryHistoryRepository::new());
        let notifier = Arc::new(RecordingNotifier::new());
        let guard = Arc::new(FixedDiskSpaceGuard::new(50));
        let exec = RipLifecycleExecutor::new(notifier.clone(), guard, history.clone());

        let meta = FilmMetadata {
            title: "Aliens".to_string(),
            year: Some(1986),
            is_series: false,
            ..Default::default()
        };
        let extras = [extra_file.as_path()];
        let spec = RipLifecycleSpec {
            source_dvd: Path::new("D:\\"),
            output_path: &out_file,
            extra_space_check_paths: &extras,
            min_free_gb: 5,
            display_title: "Aliens",
            media_type: "Movie",
            volume_label: Some("ALIENS".to_string()),
            metadata: Some(&meta),
            codec: Some("hevc".to_string()),
        };

        let bytes = exec
            .execute(&spec, None, |v| Some(*v), || Ok(123_456u64))
            .unwrap();
        assert_eq!(bytes, 123_456);
        // NFO sidecar written next to output file
        assert!(dir.file("Aliens (1986).nfo").exists());
        assert_eq!(notifier.events().len(), 2); // RipStarted + RipSuccess
        assert_eq!(history.load_history(None)[0].status, "Completed");

        // Failure branch records Failed history and RipFailed notification
        let fail_res: Result<()> = exec.execute(
            &spec,
            None,
            |_| None,
            || Err(anyhow::anyhow!("transcode exploded")),
        );
        assert!(fail_res.is_err());
        let all = history.load_history(None);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].status, "Failed");
        assert_eq!(all[1].status, "Completed");
        assert_eq!(notifier.events().last().unwrap().kind, "RipFailed");
    }
}
