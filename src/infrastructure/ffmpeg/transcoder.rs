//! FFmpeg-backed [`Transcoder`] implementation for DVD ripping and transcoding.

use crate::domain::ports::transcoder::{
    ProgressObserver, TranscodeJob, TranscodeOptions, Transcoder,
};
use anyhow::Result;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Concrete FFmpeg subprocess transcoder implementing the domain Transcoder port.
#[derive(Debug, Clone)]
pub struct FfmpegTranscoder {
    /// Path or executable name of the `ffmpeg` binary.
    pub ffmpeg_path: String,
    /// Encoding, filtering, and stream-selection options applied to transcode jobs.
    pub options: TranscodeOptions,
}

impl FfmpegTranscoder {
    /// Creates a new FfmpegTranscoder with default transcoding options.
    ///
    /// # Parameters
    /// - `ffmpeg_path`: Path or executable name for the FFmpeg binary.
    ///
    /// # Examples
    ///
    /// ```
    /// use dvd_ripper::infrastructure::ffmpeg::FfmpegTranscoder;
    ///
    /// let transcoder = FfmpegTranscoder::new("ffmpeg");
    /// assert_eq!(transcoder.ffmpeg_path, "ffmpeg");
    /// ```
    ///
    /// # Panics
    /// Never panics.
    pub fn new(ffmpeg_path: impl Into<String>) -> Self {
        Self {
            ffmpeg_path: ffmpeg_path.into(),
            options: TranscodeOptions::default(),
        }
    }

    /// Creates a new FfmpegTranscoder with typed [`TranscodeOptions`].
    ///
    /// # Examples
    ///
    /// ```
    /// use dvd_ripper::infrastructure::ffmpeg::FfmpegTranscoder;
    /// use dvd_ripper::domain::ports::TranscodeOptions;
    ///
    /// let options = TranscodeOptions {
    ///     codec: "hevc".to_string(),
    ///     ..Default::default()
    /// };
    /// let transcoder = FfmpegTranscoder::with_options("ffmpeg", options);
    /// assert_eq!(transcoder.options.codec, "hevc");
    /// ```
    ///
    /// # Panics
    /// Never panics.
    pub fn with_options(ffmpeg_path: impl Into<String>, options: TranscodeOptions) -> Self {
        Self {
            ffmpeg_path: ffmpeg_path.into(),
            options,
        }
    }

    /// Creates an FfmpegTranscoder with legacy CLI Args for backward compatibility.
    pub fn with_args(ffmpeg_path: impl Into<String>, args: crate::cli::Args) -> Self {
        Self {
            ffmpeg_path: ffmpeg_path.into(),
            options: (&args).into(),
        }
    }
}

impl Transcoder for FfmpegTranscoder {
    fn capabilities(&self) -> crate::domain::ports::EngineCapabilities {
        crate::domain::ports::EngineCapabilities::new("ffmpeg", true, true, true, true)
    }

    fn transcode(
        &self,
        job: &TranscodeJob,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        self.transcode_chapter_range(job, None, observer, cancel_flag)
    }

    fn transcode_chapter_range(
        &self,
        job: &TranscodeJob,
        chapter_range: Option<(u32, u32)>,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        let mut args = crate::cli::Args::from(&self.options);
        args.ffmpeg = self.ffmpeg_path.clone();
        if job.title_number > 0 {
            args.title = job.title_number;
        }
        if let Some((start_ch, end_ch)) = chapter_range {
            args.start_chapter = Some(start_ch);
            args.end_chapter = Some(end_ch);
        }

        let is_batch = chapter_range.is_some()
            || job
                .expected_duration_secs
                .is_some_and(|d| d > 0.0 && d <= 3900.0);

        if let Some(obs) = observer {
            obs.on_progress(0.0, "N/A", "N/A");
        }

        let source_dvd = job.source_dvd.to_path_buf();
        let output_path = job.output_path.to_path_buf();
        let display_title = job.display_title.to_string();
        let expected_duration_secs = job.expected_duration_secs;

        let run_once = |run_args: crate::cli::Args, cancel: Option<Arc<AtomicBool>>| {
            let src = source_dvd.clone();
            let out = output_path.clone();
            let title = display_title.clone();
            crate::infrastructure::pipeline::run_with_progress_bridge(
                observer,
                "FFmpeg transcoding",
                move |tx| {
                    crate::infrastructure::ffmpeg::process_runner::run_ffmpeg_process(
                        &run_args,
                        &src,
                        &out,
                        &title,
                        expected_duration_secs,
                        tx,
                        None,
                        cancel,
                        is_batch,
                    )
                },
            )
        };

        let hw_active = !args.hwaccel.eq_ignore_ascii_case("none")
            && !args.hwaccel.eq_ignore_ascii_case("copy")
            && !args.hwaccel.trim().is_empty();

        match run_once(args.clone(), cancel_flag.clone()) {
            Ok(()) => Ok(()),
            Err(err)
                if args.hwaccel_fallback
                    && hw_active
                    && !crate::domain::entities::DvdError::is_cancelled(
                        &err,
                        cancel_flag.as_ref(),
                    ) =>
            {
                let msg = format!(
                    "[HWAccel Fallback] Hardware encoder '{}' failed ({}); retrying with software encoding...",
                    args.hwaccel, err
                );
                if let Some(obs) = observer {
                    obs.on_log(&msg);
                } else {
                    eprintln!("{}", msg);
                }
                let mut sw_args = args;
                sw_args.hwaccel = "none".to_string();
                run_once(sw_args, cancel_flag)
            }
            Err(err) => Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ffmpeg_transcoder_constructors() {
        let transcoder_default = FfmpegTranscoder::new("ffmpeg_custom");
        assert_eq!(transcoder_default.ffmpeg_path, "ffmpeg_custom");
        assert_eq!(transcoder_default.options.codec, "h264");

        let custom_opts = TranscodeOptions {
            codec: "hevc".to_string(),
            preset: "fast".to_string(),
            ..Default::default()
        };
        let transcoder_custom = FfmpegTranscoder::with_options("ffmpeg", custom_opts);
        assert_eq!(transcoder_custom.options.codec, "hevc");
        assert_eq!(transcoder_custom.options.preset, "fast");

        let args = crate::cli::Args::default();
        let transcoder_args = FfmpegTranscoder::with_args("ffmpeg", args);
        assert_eq!(transcoder_args.ffmpeg_path, "ffmpeg");

        let cloned = transcoder_custom.clone();
        assert_eq!(format!("{:?}", transcoder_custom), format!("{:?}", cloned));
    }

    #[test]
    fn test_ffmpeg_transcoder_transcode_execution() {
        use crate::domain::ports::testing::RecordingProgressObserver;

        let transcoder = FfmpegTranscoder::new("ffmpeg");

        let job = TranscodeJob {
            source_dvd: std::path::Path::new("Z:\\DefinitelyNonExistentDVD"),
            title_number: 1,
            output_path: std::path::Path::new("test_out.mp4"),
            display_title: "Test Job",
            expected_duration_secs: Some(3600.0),
        };

        // 1. Without observer
        let res_no_obs = transcoder.transcode(&job, None, None);
        assert!(res_no_obs.is_err());

        // 2. With observer
        let obs = RecordingProgressObserver::new();
        let res_obs = transcoder.transcode(&job, Some(&obs), None);
        assert!(res_obs.is_err());
    }
}
