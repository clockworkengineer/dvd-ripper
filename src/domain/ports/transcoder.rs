//! Domain ports and options for media transcoding, progress observation, and codec resolution.

use anyhow::Result;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Immutable job specification for transcoding a title track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TranscodeJob<'a> {
    /// Optical disc root path, device path, or `.iso` image path.
    pub source_dvd: &'a Path,
    /// 1-based title number on the disc.
    pub title_number: u32,
    /// Destination file path for the transcoded or remuxed media file.
    pub output_path: &'a Path,
    /// Human-readable movie or episode title shown in logs and progress streams.
    pub display_title: &'a str,
    /// Optional known title duration in seconds used to calculate percentage progress.
    pub expected_duration_secs: Option<f64>,
}

impl<'a> TranscodeJob<'a> {
    /// Creates a new [`TranscodeJob`] with the given source, title, output path, display title, and optional expected duration.
    #[must_use]
    pub const fn new(
        source_dvd: &'a Path,
        title_number: u32,
        output_path: &'a Path,
        display_title: &'a str,
        expected_duration_secs: Option<f64>,
    ) -> Self {
        Self {
            source_dvd,
            title_number,
            output_path,
            display_title,
            expected_duration_secs,
        }
    }
}

/// Observer interface for decoupled transcode progress notifications.
pub trait ProgressObserver: Send + Sync {
    /// Receives live encoding progress percentage (`0.0..=100.0`), frames-per-second, and speed ratio.
    fn on_progress(&self, percent: f64, fps: &str, speed: &str);
    /// Receives a diagnostic or status log line emitted by the ripping engine.
    fn on_log(&self, line: &str);
    /// Invoked when a title track begins ripping.
    fn on_title_start(&self, _title_num: u32) {}
    /// Invoked when a title track finishes writing to `output_path`.
    fn on_title_complete(&self, _title_num: u32, _output_path: &Path) {}
}

/// Zero-output [`ProgressObserver`] suitable for silent library/headless invocations.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopProgressObserver;

impl ProgressObserver for NoopProgressObserver {
    fn on_progress(&self, _percent: f64, _fps: &str, _speed: &str) {}
    fn on_log(&self, _line: &str) {}
}

/// Closure-backed [`ProgressObserver`] adapter for lightweight progress callbacks.
pub struct FnProgressObserver<F>
where
    F: Fn(f64, &str, &str) + Send + Sync,
{
    on_progress_fn: F,
}

impl<F> FnProgressObserver<F>
where
    F: Fn(f64, &str, &str) + Send + Sync,
{
    /// Creates a new closure-backed [`ProgressObserver`].
    #[must_use]
    pub fn new(on_progress_fn: F) -> Self {
        Self { on_progress_fn }
    }
}

impl<F> ProgressObserver for FnProgressObserver<F>
where
    F: Fn(f64, &str, &str) + Send + Sync,
{
    fn on_progress(&self, percent: f64, fps: &str, speed: &str) {
        (self.on_progress_fn)(percent, fps, speed);
    }

    fn on_log(&self, _line: &str) {}
}

/// Declares engine capabilities and supported features (LSP).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineCapabilities {
    /// Short static identifier naming the underlying transcoding engine (for example, `"ffmpeg"`).
    pub engine_name: &'static str,
    /// Whether the engine supports transcoding explicit `(start_chapter, end_chapter)` ranges.
    pub supports_chapter_ranges: bool,
    /// Whether the engine emits incremental live progress callbacks during execution.
    pub supports_live_progress: bool,
    /// Whether the engine supports GPU hardware-accelerated video encoding.
    pub supports_hardware_accel: bool,
    /// Whether the engine supports lossless stream remuxing without re-encoding.
    pub supports_lossless_passthrough: bool,
}

impl EngineCapabilities {
    /// Creates an [`EngineCapabilities`] descriptor with the specified feature support flags.
    pub const fn new(
        engine_name: &'static str,
        supports_chapter_ranges: bool,
        supports_live_progress: bool,
        supports_hardware_accel: bool,
        supports_lossless_passthrough: bool,
    ) -> Self {
        Self {
            engine_name,
            supports_chapter_ranges,
            supports_live_progress,
            supports_hardware_accel,
            supports_lossless_passthrough,
        }
    }
}

impl Default for EngineCapabilities {
    fn default() -> Self {
        Self {
            engine_name: "generic",
            supports_chapter_ranges: true,
            supports_live_progress: true,
            supports_hardware_accel: false,
            supports_lossless_passthrough: true,
        }
    }
}

/// Abstraction for media transcoding and stream copying engines.
pub trait Transcoder: Send + Sync {
    /// Declares the engine capabilities and supported features (LSP).
    fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities::default()
    }

    /// Transcodes an optical disc title track according to the specified job parameters.
    ///
    /// # Parameters
    /// - `job`: Specification of input source disc, title number, and destination output path.
    /// - `observer`: Optional progress and log stream callback handler.
    /// - `cancel_flag`: Optional cooperative cancellation token.
    ///
    /// # Errors
    /// Returns an error if transcoding fails, process terminates abnormally, or job is cancelled.
    ///
    /// # Panics
    /// Never panics under normal operation.
    fn transcode(
        &self,
        job: &TranscodeJob,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<()>;

    /// Transcodes a specific `(start_chapter, end_chapter)` range within a title track.
    ///
    /// If chapter ranges are requested but not supported by the underlying engine, returns
    /// [`crate::domain::entities::DvdError::UnsupportedCapability`] (LSP contract guarantee).
    fn transcode_chapter_range(
        &self,
        job: &TranscodeJob,
        chapter_range: Option<(u32, u32)>,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        if let Some((start, end)) = chapter_range
            && !self.capabilities().supports_chapter_ranges
        {
            return Err(anyhow::anyhow!(
                crate::domain::entities::DvdError::UnsupportedCapability(format!(
                    "Transcoder engine '{}' does not support chapter range extraction ({}-{})",
                    self.capabilities().engine_name,
                    start,
                    end
                ))
            ));
        }
        self.transcode(job, observer, cancel_flag)
    }
}

/// Open/Closed Principle (OCP/SOLID): Trait contract for video codec strategy resolvers.
pub trait VideoCodecResolver: Send + Sync {
    /// Resolves a user-facing codec name (such as `"h264"`, `"hevc"`, or `"av1"`) to a concrete encoder name.
    fn resolve(&self, codec: &str) -> &'static str;
}

/// Default video codec resolver implementing software encoders (H.264, HEVC, AV1).
///
/// # Examples
///
/// ```
/// use dvd_ripper::domain::ports::transcoder::{DefaultVideoCodecResolver, VideoCodecResolver};
///
/// let resolver = DefaultVideoCodecResolver;
/// assert_eq!(resolver.resolve("hevc"), "libx265");
/// assert_eq!(resolver.resolve("av1"), "libsvtav1");
/// assert_eq!(resolver.resolve("h264"), "libx264");
/// ```
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultVideoCodecResolver;

impl VideoCodecResolver for DefaultVideoCodecResolver {
    fn resolve(&self, codec: &str) -> &'static str {
        match codec.to_lowercase().as_str() {
            "hevc" | "h265" => "libx265",
            "av1" => "libsvtav1",
            _ => "libx264",
        }
    }
}

/// Typed, focused options configuring video, audio, and subtitle transcoding parameters.
///
/// # Examples
///
/// ```
/// use dvd_ripper::domain::ports::TranscodeOptions;
///
/// let options = TranscodeOptions {
///     codec: "hevc".to_string(),
///     preset: "medium".to_string(),
///     ..Default::default()
/// };
/// assert_eq!(options.codec, "hevc");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TranscodeOptions {
    /// Whether to re-encode video streams (`true`) or perform lossless stream passthrough (`false`).
    pub transcode: bool,
    /// Whether to output a Matroska (`.mkv`) container instead of `.mp4`.
    pub mkv: bool,
    /// Target video codec identifier (for example, `"h264"`, `"hevc"`, or `"av1"`).
    pub codec: String,
    /// Quality profile preset name (for example, `"high"`, `"balanced"`, or `"archive"`).
    pub profile: String,
    /// Encoder speed/efficiency preset (for example, `"fast"`, `"medium"`, or `"slow"`).
    pub preset: String,
    /// Hardware acceleration backend selector (for example, `"auto"`, `"nvenc"`, `"qsv"`, or `"none"`).
    pub hwaccel: String,
    /// Whether to automatically fall back to software encoding if hardware acceleration fails.
    pub hwaccel_fallback: bool,
    /// Whether to apply deinterlacing filters to interlaced optical video sources.
    pub deinterlace: bool,
    /// Optional explicit deinterlacing filter algorithm (for example, `"yadif"` or `"bwdif"`).
    pub deinterlace_algo: Option<String>,
    /// Whether to apply temporal/spatial video denoising filters.
    pub denoise: bool,
    /// Whether to include all available audio tracks in the output container.
    pub all_audio: bool,
    /// Whether to apply loudness normalization to audio tracks.
    pub normalize_audio: bool,
    /// Optional loudness normalization target in integrated LUFS (for example, `-16`).
    pub norm_target: Option<i32>,
    /// Whether to retain both original-language and primary-language audio tracks.
    pub dual_audio: bool,
    /// Optional explicit 0-based audio track index to select.
    pub audio_track: Option<u32>,
    /// Optional preferred ISO-639 audio language code (for example, `"eng"`).
    pub audio_lang: Option<String>,
    /// Optional automatic audio track preference rule (for example, `"surround"` or `"stereo"`).
    pub auto_audio_pref: Option<String>,
    /// Optional custom metadata title applied to the primary audio stream.
    pub audio_title: Option<String>,
    /// Optional channel downmix layout (for example, `"stereo"` or `"mono"`).
    pub audio_downmix: Option<String>,
    /// Whether to extract or mux subtitle streams.
    pub subtitles: bool,
    /// Optional preferred ISO-639 subtitle language code.
    pub sub_lang: Option<String>,
    /// Optional subtitle output format (for example, `"srt"`, `"vobsub"`, or `"mov_text"`).
    pub sub_format: Option<String>,
    /// Whether to select only forced subtitle streams.
    pub sub_forced_only: bool,
    /// Whether to mark the selected subtitle track as the default stream.
    pub sub_default: bool,
    /// Whether to burn subtitles directly into the encoded video frames.
    pub sub_burnin: bool,
    /// Optional HDR-to-SDR tone-mapping operator name.
    pub tonemap: Option<String>,
    /// Whether to tolerate corrupt disc sectors and decoding errors during ripping.
    pub ignore_errors: bool,
    /// Optional inclusive 1-based starting chapter number for partial title extraction.
    #[serde(default)]
    pub start_chapter: Option<u32>,
    /// Optional inclusive 1-based ending chapter number for partial title extraction.
    #[serde(default)]
    pub end_chapter: Option<u32>,
    /// Whether to split the output into separate files per chapter.
    #[serde(default)]
    pub split_chapters: bool,
    /// Optional 1-based camera angle index for multi-angle discs.
    #[serde(default)]
    pub angle: Option<u32>,
    /// Whether to automatically detect and crop letterbox/pillarbox black bars.
    #[serde(default)]
    pub auto_crop: bool,
    /// Whether to apply inverse telecine (IVTC) cadence restoration for 29.97fps NTSC film sources.
    #[serde(default)]
    pub detelecine: bool,
    /// Optional explicit Constant Rate Factor (CRF) override value.
    #[serde(default)]
    pub crf: Option<u8>,
    /// Optional target output file size in megabytes for two-pass bitrate calculation.
    #[serde(default)]
    pub target_size_mb: Option<u32>,
}

impl Default for TranscodeOptions {
    fn default() -> Self {
        use crate::domain::defaults::{
            DEFAULT_CODEC, DEFAULT_HWACCEL, DEFAULT_PRESET, DEFAULT_PROFILE,
        };
        Self {
            transcode: true,
            mkv: false,
            codec: DEFAULT_CODEC.to_string(),
            profile: DEFAULT_PROFILE.to_string(),
            preset: DEFAULT_PRESET.to_string(),
            hwaccel: DEFAULT_HWACCEL.to_string(),
            hwaccel_fallback: false,
            deinterlace: false,
            deinterlace_algo: None,
            denoise: false,
            all_audio: false,
            normalize_audio: false,
            norm_target: None,
            dual_audio: false,
            audio_track: None,
            audio_lang: None,
            auto_audio_pref: None,
            audio_title: None,
            audio_downmix: None,
            subtitles: false,
            sub_lang: None,
            sub_format: None,
            sub_forced_only: false,
            sub_default: false,
            sub_burnin: false,
            tonemap: None,
            ignore_errors: false,
            start_chapter: None,
            end_chapter: None,
            split_chapters: false,
            angle: None,
            auto_crop: false,
            detelecine: false,
            crf: None,
            target_size_mb: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_video_codec_resolver() {
        let resolver = DefaultVideoCodecResolver;
        assert_eq!(resolver.resolve("hevc"), "libx265");
        assert_eq!(resolver.resolve("h265"), "libx265");
        assert_eq!(resolver.resolve("HEVC"), "libx265");
        assert_eq!(resolver.resolve("H265"), "libx265");
        assert_eq!(resolver.resolve("av1"), "libsvtav1");
        assert_eq!(resolver.resolve("AV1"), "libsvtav1");
        assert_eq!(resolver.resolve("h264"), "libx264");
        assert_eq!(resolver.resolve("unknown"), "libx264");
        assert_eq!(resolver.resolve("copy"), "libx264");

        let cloned = resolver;
        assert_eq!(format!("{:?}", resolver), format!("{:?}", cloned));
    }

    #[test]
    fn test_transcode_job_and_options() {
        let path = Path::new("test.mp4");
        let src = Path::new("D:\\");
        let job = TranscodeJob {
            source_dvd: src,
            title_number: 1,
            output_path: path,
            display_title: "Test Title",
            expected_duration_secs: Some(3600.0),
        };
        assert_eq!(job.title_number, 1);
        assert_eq!(job.display_title, "Test Title");
        assert_eq!(job.expected_duration_secs, Some(3600.0));

        let opts = TranscodeOptions::default();
        let cloned_opts = opts.clone();
        assert_eq!(opts, cloned_opts);

        let json = serde_json::to_string(&opts).unwrap();
        let de: TranscodeOptions = serde_json::from_str(&json).unwrap();
        assert_eq!(opts, de);
    }

    #[test]
    fn test_observers_capabilities_and_default_chapter_range_contract() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let job = TranscodeJob::new(
            Path::new("D:\\"),
            2,
            Path::new("out.mkv"),
            "Aliens",
            Some(8220.0),
        );
        assert_eq!(job.title_number, 2);
        assert_eq!(job.display_title, "Aliens");

        // NoopProgressObserver exercises all default and required trait methods cleanly
        let noop = NoopProgressObserver;
        noop.on_progress(50.0, "60.0", "2.0x");
        noop.on_log("hello");
        noop.on_title_start(2);
        noop.on_title_complete(2, Path::new("out.mkv"));

        // FnProgressObserver invokes closure on progress and ignores log
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);
        let fn_obs = FnProgressObserver::new(move |pct, fps, speed| {
            assert!((pct - 42.5).abs() < 1e-6);
            assert_eq!(fps, "30.0");
            assert_eq!(speed, "1.5x");
            calls_ref.fetch_add(1, Ordering::SeqCst);
        });
        fn_obs.on_progress(42.5, "30.0", "1.5x");
        fn_obs.on_log("ignored");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // EngineCapabilities defaults & constructor
        let def_caps = EngineCapabilities::default();
        assert_eq!(def_caps.engine_name, "generic");
        assert!(def_caps.supports_chapter_ranges);
        assert!(def_caps.supports_lossless_passthrough);

        let custom_caps = EngineCapabilities::new("custom", false, true, true, false);
        assert!(!custom_caps.supports_chapter_ranges);
        assert!(custom_caps.supports_hardware_accel);

        // Default trait impl for Transcoder::transcode_chapter_range
        struct DummyTranscoder {
            caps: Option<EngineCapabilities>,
            ran: AtomicUsize,
        }
        impl Transcoder for DummyTranscoder {
            fn capabilities(&self) -> EngineCapabilities {
                self.caps.unwrap_or_default()
            }
            fn transcode(
                &self,
                _job: &TranscodeJob,
                _observer: Option<&dyn ProgressObserver>,
                _cancel_flag: Option<Arc<AtomicBool>>,
            ) -> Result<()> {
                self.ran.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        }

        let supported = DummyTranscoder {
            caps: None,
            ran: AtomicUsize::new(0),
        };
        assert!(
            supported
                .transcode_chapter_range(&job, Some((1, 5)), None, None)
                .is_ok()
        );
        assert_eq!(supported.ran.load(Ordering::SeqCst), 1);

        let unsupported = DummyTranscoder {
            caps: Some(custom_caps),
            ran: AtomicUsize::new(0),
        };
        // No chapter range requested -> delegates cleanly
        assert!(
            unsupported
                .transcode_chapter_range(&job, None, None, None)
                .is_ok()
        );
        assert_eq!(unsupported.ran.load(Ordering::SeqCst), 1);

        // Chapter range requested -> returns UnsupportedCapability without running transcode
        let err = unsupported
            .transcode_chapter_range(&job, Some((2, 4)), None, None)
            .unwrap_err();
        assert!(err.to_string().contains("does not support chapter range"));
        assert_eq!(unsupported.ran.load(Ordering::SeqCst), 1);
    }
}
