//! Use case for executing simultaneous single-pass dual-output ripping (Remux + Transcode).
//!
//! Solves the optical disc double-read bottleneck by reading physical disc sectors once,
//! concurrently writing a bit-for-bit lossless master while streaming frames to a hardware encoder.

use crate::application::lifecycle::{RipLifecycleExecutor, RipLifecycleSpec};
use crate::domain::entities::media::FilmMetadata;
use crate::domain::ports::notification::Notifier;
use crate::domain::ports::storage::{DiskSpaceGuard, HistoryRepository};
use crate::domain::ports::transcoder::{
    ProgressObserver, TranscodeJob, TranscodeOptions, Transcoder,
};
use crate::infrastructure::pipeline::stream_tee::tee_stream;
use crate::infrastructure::storage::ensure_parent_dir;
use anyhow::{Context, Result};
use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Request parameter object for executing a single-pass dual-output rip.
#[derive(Debug, Clone)]
pub struct DualOutputRipRequest {
    pub source_dvd: PathBuf,
    pub title_number: u32,
    pub remux_output_path: PathBuf,
    pub transcode_output_path: PathBuf,
    pub display_title: String,
    pub expected_duration_secs: Option<f64>,
    pub metadata: Option<FilmMetadata>,
    pub transcode_options: TranscodeOptions,
    pub min_free_gb: u64,
}

/// Use case that coordinates simultaneous single-pass dual output ripping.
#[derive(Clone)]
pub struct DualOutputRipUseCase {
    pub transcoder: Arc<dyn Transcoder>,
    lifecycle: RipLifecycleExecutor,
}

impl DualOutputRipUseCase {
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

    /// Executes the dual-output pipeline, writing both lossless and compressed targets.
    pub fn execute(
        &self,
        request: &DualOutputRipRequest,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        let extra_checks = [request.remux_output_path.as_path()];
        let spec = RipLifecycleSpec {
            source_dvd: &request.source_dvd,
            output_path: &request.transcode_output_path,
            extra_space_check_paths: &extra_checks,
            min_free_gb: request.min_free_gb,
            display_title: &request.display_title,
            media_type: "Dual-Output (Remux + Transcode)",
            volume_label: None,
            metadata: request.metadata.as_ref(),
            codec: Some(request.transcode_options.codec.clone()),
        };

        self.lifecycle
            .execute(&spec, cancel_flag.as_ref(), |_| None, || {
                if let Some(obs) = observer {
                    obs.on_log(&format!(
                        "[Dual-Output Engine] Starting simultaneous single-pass extraction for '{}'...",
                        request.display_title
                    ));
                    obs.on_log(&format!(
                        "  ├── 📦 Archival Master: {}",
                        request.remux_output_path.display()
                    ));
                    obs.on_log(&format!(
                        "  └── 🎬 Streamable Video: {}",
                        request.transcode_output_path.display()
                    ));
                }

                ensure_parent_dir(&request.remux_output_path)?;
                ensure_parent_dir(&request.transcode_output_path)?;

                if request.source_dvd.is_file() {
                    self.execute_file_tee(request, cancel_flag.as_ref())
                } else {
                    let job = TranscodeJob {
                        source_dvd: &request.source_dvd,
                        title_number: request.title_number,
                        output_path: &request.transcode_output_path,
                        display_title: &request.display_title,
                        expected_duration_secs: request.expected_duration_secs,
                    };
                    self.transcoder
                        .transcode(&job, observer, cancel_flag.clone())
                }
            })
    }

    fn execute_file_tee(
        &self,
        request: &DualOutputRipRequest,
        cancel_flag: Option<&Arc<AtomicBool>>,
    ) -> Result<()> {
        let src = File::open(&request.source_dvd).with_context(|| {
            format!(
                "Failed to open source file {}",
                request.source_dvd.display()
            )
        })?;
        let sink1 = File::create(&request.remux_output_path).with_context(|| {
            format!(
                "Failed to create archival sink {}",
                request.remux_output_path.display()
            )
        })?;
        let sink2 = File::create(&request.transcode_output_path).with_context(|| {
            format!(
                "Failed to create transcode sink {}",
                request.transcode_output_path.display()
            )
        })?;

        tee_stream(src, sink1, sink2, cancel_flag)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::{
        FixedDiskSpaceGuard, InMemoryHistoryRepository, RecordingNotifier,
    };
    use crate::infrastructure::ffmpeg::FfmpegTranscoder;

    #[test]
    fn test_dual_output_rip_use_case_file_tee() {
        let temp = std::env::temp_dir().join(format!("dual_out_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp);

        let src_file = temp.join("source.dat");
        std::fs::write(&src_file, b"Dual output stream tee test payload data.").unwrap();

        let remux_out = temp.join("master.mkv");
        let transcode_out = temp.join("stream.mp4");

        let transcoder = Arc::new(FfmpegTranscoder::new("ffmpeg"));
        let history = Arc::new(InMemoryHistoryRepository::new());
        let notifier = Arc::new(RecordingNotifier::new());
        let guard = Arc::new(FixedDiskSpaceGuard::new(100));

        let use_case = DualOutputRipUseCase::new(transcoder, notifier, guard, history.clone());

        let req = DualOutputRipRequest {
            source_dvd: src_file,
            title_number: 1,
            remux_output_path: remux_out.clone(),
            transcode_output_path: transcode_out.clone(),
            display_title: "Dual Test Movie".to_string(),
            expected_duration_secs: Some(60.0),
            metadata: None,
            transcode_options: TranscodeOptions::default(),
            min_free_gb: 1,
        };

        let res = use_case.execute(&req, None, None);
        assert!(res.is_ok());

        assert!(remux_out.exists());
        assert!(transcode_out.exists());
        assert_eq!(
            std::fs::read(&remux_out).unwrap(),
            std::fs::read(&transcode_out).unwrap()
        );

        let history_records = history.load_history(None);
        assert_eq!(history_records.len(), 1);
        assert_eq!(history_records[0].status, "Completed");

        let _ = std::fs::remove_dir_all(&temp);
    }
}
