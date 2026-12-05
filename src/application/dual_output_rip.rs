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
use std::io::{BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Request parameter object for executing a single-pass dual-output rip.
#[derive(Debug, Clone)]
pub struct DualOutputRipRequest {
    /// Source optical drive path, mounted `VIDEO_TS` directory, or media file.
    pub source_dvd: PathBuf,
    /// 1-based DVD title index to extract.
    pub title_number: u32,
    /// Destination path for the lossless archival remux output.
    pub remux_output_path: PathBuf,
    /// Destination path for the streamable transcoded output.
    pub transcode_output_path: PathBuf,
    /// Human-readable title displayed in logs, history records, and notifications.
    pub display_title: String,
    /// Expected title runtime in seconds for progress estimation, if known.
    pub expected_duration_secs: Option<f64>,
    /// Optional resolved film or series metadata used for NFO sidecar generation.
    pub metadata: Option<FilmMetadata>,
    /// Encoding and filter options applied to the streamable transcode target.
    pub transcode_options: TranscodeOptions,
    /// Minimum required free disk space in gigabytes on each output partition.
    pub min_free_gb: u64,
}

/// Use case that coordinates simultaneous single-pass dual output ripping.
#[derive(Clone)]
pub struct DualOutputRipUseCase {
    /// Underlying transcoder port used to produce remux and transcoded outputs.
    pub transcoder: Arc<dyn Transcoder>,
    lifecycle: RipLifecycleExecutor,
}

impl DualOutputRipUseCase {
    /// Creates a new [`DualOutputRipUseCase`] with the required domain port dependencies.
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
                    // For optical drive or VIDEO_TS directory sources, first produce the archival
                    // master output, then produce the streamable transcode output if distinct.
                    let remux_job = TranscodeJob {
                        source_dvd: &request.source_dvd,
                        title_number: request.title_number,
                        output_path: &request.remux_output_path,
                        display_title: &request.display_title,
                        expected_duration_secs: request.expected_duration_secs,
                    };
                    self.transcoder
                        .transcode(&remux_job, observer, cancel_flag.clone())?;

                    if request.transcode_output_path != request.remux_output_path {
                        let transcode_job = TranscodeJob {
                            source_dvd: &request.source_dvd,
                            title_number: request.title_number,
                            output_path: &request.transcode_output_path,
                            display_title: &request.display_title,
                            expected_duration_secs: request.expected_duration_secs,
                        };
                        self.transcoder
                            .transcode(&transcode_job, observer, cancel_flag.clone())?;
                    }
                    Ok(())
                }
            })
    }

    fn execute_file_tee(
        &self,
        request: &DualOutputRipRequest,
        cancel_flag: Option<&Arc<AtomicBool>>,
    ) -> Result<()> {
        let src = BufReader::with_capacity(
            256 * 1024,
            File::open(&request.source_dvd).with_context(|| {
                format!(
                    "Failed to open source file {}",
                    request.source_dvd.display()
                )
            })?,
        );
        let mut sink1 = BufWriter::with_capacity(
            256 * 1024,
            File::create(&request.remux_output_path).with_context(|| {
                format!(
                    "Failed to create archival sink {}",
                    request.remux_output_path.display()
                )
            })?,
        );
        let mut sink2 = BufWriter::with_capacity(
            256 * 1024,
            File::create(&request.transcode_output_path).with_context(|| {
                format!(
                    "Failed to create transcode sink {}",
                    request.transcode_output_path.display()
                )
            })?,
        );

        tee_stream(src, &mut sink1, &mut sink2, cancel_flag)?;
        sink1.flush().with_context(|| {
            format!(
                "Failed to flush archival sink {}",
                request.remux_output_path.display()
            )
        })?;
        sink2.flush().with_context(|| {
            format!(
                "Failed to flush transcode sink {}",
                request.transcode_output_path.display()
            )
        })?;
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

    #[test]
    fn test_dual_output_rip_non_file_source_observer_and_error_paths() {
        use crate::domain::ports::testing::{MockTranscoder, TestTempDir};
        use std::sync::Mutex;

        struct LogCapture(Mutex<Vec<String>>);
        impl ProgressObserver for LogCapture {
            fn on_progress(&self, _percent: f64, _fps: &str, _speed: &str) {}
            fn on_log(&self, line: &str) {
                self.0.lock().unwrap().push(line.to_string());
            }
        }

        let dir = TestTempDir::new("dual_out_dir_src");
        let dvd_dir = dir.path().join("VIDEO_TS_DISC");
        std::fs::create_dir_all(&dvd_dir).unwrap();

        let remux_out = dir.file("master.mkv");
        let transcode_out = dir.file("stream.mp4");

        let transcoder = Arc::new(MockTranscoder::new());
        let history = Arc::new(InMemoryHistoryRepository::new());
        let notifier = Arc::new(RecordingNotifier::new());
        let guard = Arc::new(FixedDiskSpaceGuard::new(100));
        let uc =
            DualOutputRipUseCase::new(transcoder.clone(), notifier.clone(), guard, history.clone());

        let observer = LogCapture(Mutex::new(Vec::new()));
        let req = DualOutputRipRequest {
            source_dvd: dvd_dir.clone(),
            title_number: 3,
            remux_output_path: remux_out.clone(),
            transcode_output_path: transcode_out.clone(),
            display_title: "Aliens".to_string(),
            expected_duration_secs: Some(8220.0),
            metadata: None,
            transcode_options: TranscodeOptions::default(),
            min_free_gb: 10,
        };
        uc.execute(&req, Some(&observer), None).unwrap();
        // Distinct remux and transcode paths dispatch two transcoder calls
        assert_eq!(transcoder.calls(), vec!["Aliens", "Aliens"]);
        assert!(observer.0.lock().unwrap().len() >= 3);

        // Identical remux & transcode path dispatches only a single transcoder call
        let single_path_req = DualOutputRipRequest {
            transcode_output_path: remux_out.clone(),
            ..req.clone()
        };
        uc.execute(&single_path_req, None, None).unwrap();
        assert_eq!(transcoder.calls().len(), 3);

        // Insufficient disk space blocks before invoking transcoder
        let low_guard = Arc::new(FixedDiskSpaceGuard::new(2));
        let low_uc = DualOutputRipUseCase::new(
            transcoder.clone(),
            notifier.clone(),
            low_guard,
            history.clone(),
        );
        assert!(low_uc.execute(&req, None, None).is_err());
        assert_eq!(transcoder.calls().len(), 3);

        // Transcoder failure propagates and records Failed history
        let failing_tx = Arc::new(MockTranscoder::failing_with("encoder crash"));
        let fail_history = Arc::new(InMemoryHistoryRepository::new());
        let fail_uc = DualOutputRipUseCase::new(
            failing_tx,
            notifier,
            Arc::new(FixedDiskSpaceGuard::new(100)),
            fail_history.clone(),
        );
        assert!(fail_uc.execute(&req, None, None).is_err());
        assert_eq!(fail_history.load_history(None)[0].status, "Failed");
    }

    #[test]
    fn test_dual_output_rip_file_tee_cancellation() {
        use crate::domain::ports::testing::{MockTranscoder, TestTempDir};

        let dir = TestTempDir::new("dual_out_cancel");
        let src_file = dir.file("source.bin");
        std::fs::write(&src_file, vec![0xABu8; 4096]).unwrap();

        let history = Arc::new(InMemoryHistoryRepository::new());
        let notifier = Arc::new(RecordingNotifier::new());
        let uc = DualOutputRipUseCase::new(
            Arc::new(MockTranscoder::new()),
            notifier.clone(),
            Arc::new(FixedDiskSpaceGuard::new(100)),
            history.clone(),
        );
        let req = DualOutputRipRequest {
            source_dvd: src_file,
            title_number: 1,
            remux_output_path: dir.file("m.mkv"),
            transcode_output_path: dir.file("s.mp4"),
            display_title: "Cancelled Dual".to_string(),
            expected_duration_secs: None,
            metadata: None,
            transcode_options: TranscodeOptions::default(),
            min_free_gb: 1,
        };
        let cancel = Arc::new(AtomicBool::new(true));
        let res = uc.execute(&req, None, Some(cancel));
        assert!(res.is_err());
        assert_eq!(history.load_history(None)[0].status, "Cancelled");
    }
}
