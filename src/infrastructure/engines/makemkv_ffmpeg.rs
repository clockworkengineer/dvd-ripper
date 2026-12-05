//! MakeMKV + FFmpeg Two-Stage Pipeline Transcoder adapter (`MakeMkvFfmpegTranscoder`).
//!
//! Orchestrates a two-stage ripping and compression pipeline:
//! 1. Stage 1 (MakeMKV): Executes `makemkvcon` in robot mode to handle copy protection
//!    (CSS, ARccOS, structural obfuscation) and physical read retries, outputting a temporary
//!    raw lossless `.mkv` bitstream.
//! 2. Stage 2 (FFmpeg): Takes the decrypted intermediate `.mkv` as standard file input and
//!    transcodes it into the final destination container (`.mp4` or `.mkv`) using user-configured
//!    codecs (H.264, HEVC, AV1), CRF quality targets, hardware acceleration, audio downmixing,
//!    and subtitle pass-through.
//! 3. RAII Cleanup: Automatically deletes the multi-gigabyte intermediate temporary file
//!    upon completion, failure, or user cancellation.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, anyhow};

use crate::domain::ports::transcoder::{
    ProgressObserver, TranscodeJob, TranscodeOptions, Transcoder,
};
use crate::infrastructure::engines::MakeMkvTranscoder;
use crate::infrastructure::engines::process::build_intermediate_ffmpeg_command;
use crate::infrastructure::ffmpeg::process_runner::stream_ffmpeg_command_with_progress;
use crate::infrastructure::storage::{TempResource, ensure_parent_dir};

/// Two-stage pipeline transcoder: MakeMKV optical decryption -> FFmpeg compression pass.
pub struct MakeMkvFfmpegTranscoder {
    /// Underlying MakeMKV transcoder used for Stage 1 optical decryption.
    pub makemkv: MakeMkvTranscoder,
    /// Path or executable name of the `ffmpeg` binary used for Stage 2 compression.
    pub ffmpeg_path: String,
    /// Transcode options applied during Stage 2 FFmpeg encoding.
    pub options: TranscodeOptions,
}

impl MakeMkvFfmpegTranscoder {
    /// Constructs a new `MakeMkvFfmpegTranscoder` with configured executable paths and options.
    pub fn new(
        makemkv_path: impl Into<String>,
        ffmpeg_path: impl Into<String>,
        options: TranscodeOptions,
    ) -> Self {
        Self {
            makemkv: MakeMkvTranscoder::new(makemkv_path),
            ffmpeg_path: ffmpeg_path.into(),
            options,
        }
    }

    /// Constructs a `MakeMkvFfmpegTranscoder` reusing an existing `MakeMkvTranscoder` instance.
    pub fn with_makemkv(
        makemkv: MakeMkvTranscoder,
        ffmpeg_path: impl Into<String>,
        options: TranscodeOptions,
    ) -> Self {
        Self {
            makemkv,
            ffmpeg_path: ffmpeg_path.into(),
            options,
        }
    }

    /// Builds the FFmpeg Command configured to transcode the decrypted intermediate MKV file.
    pub fn build_ffmpeg_command(&self, input_file: &Path, output_path: &Path) -> Command {
        build_intermediate_ffmpeg_command(
            &self.ffmpeg_path,
            input_file,
            output_path,
            &self.options,
            false,
        )
    }

    /// Executes Stage 2 FFmpeg transcode with real-time progress parsing and cancellation support.
    fn run_ffmpeg_stage2(
        &self,
        input_file: &Path,
        output_path: &Path,
        expected_duration_secs: Option<f64>,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        let cmd = self.build_ffmpeg_command(input_file, output_path);
        stream_ffmpeg_command_with_progress(
            cmd,
            &self.ffmpeg_path,
            output_path,
            expected_duration_secs,
            (50.0, 100.0),
            Some("[Stage 2/2: FFmpeg Compress]"),
            observer,
            cancel_flag,
        )
    }
}

impl Transcoder for MakeMkvFfmpegTranscoder {
    fn capabilities(&self) -> crate::domain::ports::EngineCapabilities {
        crate::domain::ports::EngineCapabilities::new("makemkv+ffmpeg", false, true, true, false)
    }

    fn transcode(
        &self,
        job: &TranscodeJob,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        let out_dir = job.output_path.parent().unwrap_or_else(|| Path::new("."));
        ensure_parent_dir(job.output_path)?;

        // Intermediate lossless MKV in destination folder for volume locality
        let temp_res = TempResource::in_directory(out_dir, "makemkv_intermediate", "mkv");
        let temp_mkv: PathBuf = temp_res.path().to_path_buf();

        if let Some(obs) = observer {
            obs.on_log(&format!(
                "[MakeMKV+FFmpeg Pipeline] Stage 1/2: Decrypting optical disc with MakeMKV to intermediate '{}'...",
                temp_mkv.display()
            ));
        }

        // --- STAGE 1: MakeMKV Optical Decryption & Lossless Rip ---
        let stage1_job = TranscodeJob {
            source_dvd: job.source_dvd,
            title_number: job.title_number,
            output_path: &temp_mkv,
            display_title: job.display_title,
            expected_duration_secs: job.expected_duration_secs,
        };

        struct Stage1Observer<'a> {
            inner: Option<&'a dyn ProgressObserver>,
        }
        impl<'a> ProgressObserver for Stage1Observer<'a> {
            fn on_progress(&self, percent: f64, fps: &str, speed: &str) {
                if let Some(obs) = self.inner {
                    // Map 0..100% of Stage 1 to 0..50% overall
                    let scaled = (percent * 0.5).clamp(0.0, 50.0);
                    let phase = format!("[Stage 1/2: MakeMKV Rip] {}", speed);
                    obs.on_progress(scaled, fps, &phase);
                }
            }
            fn on_log(&self, line: &str) {
                if let Some(obs) = self.inner {
                    obs.on_log(line);
                }
            }
        }

        let stage1_obs = Stage1Observer { inner: observer };
        self.makemkv
            .transcode(&stage1_job, Some(&stage1_obs), cancel_flag.clone())?;

        if !temp_mkv.exists() {
            return Err(anyhow!(
                "MakeMKV finished without producing expected intermediate file '{}'",
                temp_mkv.display()
            ));
        }

        if let Some(ref flag) = cancel_flag
            && flag.load(Ordering::SeqCst)
        {
            return Err(anyhow!("Ripping cancelled by user before Stage 2."));
        }

        if let Some(obs) = observer {
            obs.on_log(&format!(
                "[MakeMKV+FFmpeg Pipeline] Stage 2/2: Compressing intermediate file with FFmpeg to '{}'...",
                job.output_path.display()
            ));
        }

        // --- STAGE 2: FFmpeg Transcoding / Compression Pass ---
        self.run_ffmpeg_stage2(
            &temp_mkv,
            job.output_path,
            job.expected_duration_secs,
            observer,
            cancel_flag,
        )?;

        if let Some(obs) = observer {
            obs.on_progress(100.0, "N/A", "Complete");
            obs.on_log("[MakeMKV+FFmpeg Pipeline] Rip and transcode completed successfully.");
        }

        // `temp_res` drops here, automatically unlinking `temp_mkv`
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_makemkv_ffmpeg_command_building() {
        let options = TranscodeOptions {
            codec: "hevc".to_string(),
            preset: "fast".to_string(),
            crf: Some(22),
            deinterlace: true,
            normalize_audio: true,
            subtitles: true,
            ..Default::default()
        };
        let pipeline = MakeMkvFfmpegTranscoder::new("makemkvcon", "ffmpeg", options);
        let in_file = Path::new("intermediate.mkv");
        let out_file = Path::new("final_movie.mkv");

        let cmd = pipeline.build_ffmpeg_command(in_file, out_file);
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();

        assert!(args.contains(&"-i".to_string()));
        assert!(args.contains(&"intermediate.mkv".to_string()));
        assert!(args.contains(&"-c:v".to_string()));
        assert!(args.contains(&"libx265".to_string()));
        assert!(args.contains(&"-crf".to_string()));
        assert!(args.contains(&"22".to_string()));
        assert!(args.contains(&"-preset".to_string()));
        assert!(args.contains(&"fast".to_string()));
        assert!(args.contains(&"-vf".to_string()));
        assert!(args.contains(&"yadif".to_string()));
        assert!(args.contains(&"-af".to_string()));
        assert!(args.contains(&"loudnorm=I=-16:TP=-1.5:LRA=11".to_string()));
        assert!(args.contains(&"-map_chapters".to_string()));
        assert!(args.contains(&"final_movie.mkv".to_string()));
    }

    #[test]
    fn test_makemkv_ffmpeg_stream_copy_command() {
        let options = TranscodeOptions {
            codec: "copy".to_string(),
            transcode: false,
            ..Default::default()
        };
        let pipeline = MakeMkvFfmpegTranscoder::new("makemkvcon", "ffmpeg", options);
        let in_file = Path::new("intermediate.mkv");
        let out_file = Path::new("final_movie.mp4");

        let cmd = pipeline.build_ffmpeg_command(in_file, out_file);
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();

        assert!(args.contains(&"-c:v".to_string()));
        assert!(args.contains(&"copy".to_string()));
        assert!(args.contains(&"-c:a".to_string()));
    }

    #[test]
    fn test_makemkv_ffmpeg_capabilities_with_makemkv_and_pipeline_stages() {
        use crate::domain::ports::testing::TestTempDir;
        use std::sync::Mutex;

        struct CaptureObserver {
            progress: Mutex<Vec<(f64, String)>>,
            logs: Mutex<Vec<String>>,
        }
        impl ProgressObserver for CaptureObserver {
            fn on_progress(&self, percent: f64, _fps: &str, speed: &str) {
                self.progress
                    .lock()
                    .unwrap()
                    .push((percent, speed.to_string()));
            }
            fn on_log(&self, line: &str) {
                self.logs.lock().unwrap().push(line.to_string());
            }
        }

        let inner = MakeMkvTranscoder::new("nonexistent_makemkv_xyz");
        let pipe = MakeMkvFfmpegTranscoder::with_makemkv(
            inner,
            "nonexistent_ffmpeg_xyz",
            TranscodeOptions::default(),
        );
        let caps = pipe.capabilities();
        assert_eq!(caps.engine_name, "makemkv+ffmpeg");
        assert!(!caps.supports_chapter_ranges);
        assert!(caps.supports_live_progress);
        assert!(caps.supports_hardware_accel);
        assert!(!caps.supports_lossless_passthrough);

        let dir = TestTempDir::new("makemkv_ffmpeg_stages");
        let out_file = dir.file("sub/final.mp4");
        let job = TranscodeJob::new(Path::new("D:\\"), 1, &out_file, "Test Movie", Some(100.0));

        // Stage 1 failure propagates error cleanly
        let obs = CaptureObserver {
            progress: Mutex::new(Vec::new()),
            logs: Mutex::new(Vec::new()),
        };
        assert!(pipe.transcode(&job, Some(&obs), None).is_err());
        assert!(
            obs.logs
                .lock()
                .unwrap()
                .iter()
                .any(|l| l.contains("Stage 1/2"))
        );

        // Two-stage stub test: fake makemkvcon writes an .mkv in its output dir arg,
        // fake ffmpeg emits progress & exits 0 -> full pipeline succeeds and cleans up temp file!
        #[cfg(target_os = "windows")]
        let (fake_mk, fake_ff) = {
            // Capture the final CLI argument (the MakeMKV staging directory) regardless of flag splitting
            let mk = dir.file("fake_makemkv.bat");
            std::fs::write(
                &mk,
                "@echo off\r\nset \"LAST_ARG=\"\r\nfor %%A in (%*) do set \"LAST_ARG=%%~A\"\r\necho PRGV:32768,32768,65536\r\necho dummy_mkv_bytes > \"%LAST_ARG%\\title00.mkv\"\r\nexit /b 0\r\n",
            )
            .unwrap();
            let ff = dir.file("fake_ffmpeg.bat");
            std::fs::write(
                &ff,
                "@echo frame= 50 fps= 25.0 time=00:00:50.00 speed=2.0x 1>&2\r\n@exit /b 0\r\n",
            )
            .unwrap();
            (mk, ff)
        };
        #[cfg(not(target_os = "windows"))]
        let (fake_mk, fake_ff) = {
            use std::os::unix::fs::PermissionsExt;
            let mk = dir.file("fake_makemkv.sh");
            std::fs::write(
                &mk,
                "#!/bin/sh\necho 'PRGV:32768,32768,65536'\nfor last; do true; done\nmkdir -p \"$last\"\necho dummy > \"$last/title00.mkv\"\nexit 0\n",
            )
            .unwrap();
            std::fs::set_permissions(&mk, std::fs::Permissions::from_mode(0o755)).unwrap();
            let ff = dir.file("fake_ffmpeg.sh");
            std::fs::write(
                &ff,
                "#!/bin/sh\necho 'frame= 50 fps= 25.0 time=00:00:50.00 speed=2.0x' >&2\nexit 0\n",
            )
            .unwrap();
            std::fs::set_permissions(&ff, std::fs::Permissions::from_mode(0o755)).unwrap();
            (mk, ff)
        };

        let full_pipe = MakeMkvFfmpegTranscoder::new(
            fake_mk.to_string_lossy().to_string(),
            fake_ff.to_string_lossy().to_string(),
            TranscodeOptions::default(),
        );
        let obs2 = CaptureObserver {
            progress: Mutex::new(Vec::new()),
            logs: Mutex::new(Vec::new()),
        };
        full_pipe.transcode(&job, Some(&obs2), None).unwrap();
        let progs = obs2.progress.lock().unwrap();
        assert!(
            progs
                .iter()
                .any(|(_, s)| s.contains("[Stage 1/2: MakeMKV Rip]"))
        );
        assert!(
            progs
                .iter()
                .any(|(_, s)| s.contains("[Stage 2/2: FFmpeg Compress]"))
        );
        assert!(
            progs
                .iter()
                .any(|(p, s)| (*p - 100.0).abs() < 0.01 && s == "Complete")
        );
    }
}
