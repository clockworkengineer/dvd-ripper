//! FFmpeg command building, probing, process supervision, and progress parsing adapters.

pub mod builder;
pub mod disc_formats;
pub mod ivtc_detector;
pub mod pipeline;
pub mod prober;
pub mod process_runner;
pub mod progress_parser;
pub mod thumbnail;
pub mod transcoder;

pub use builder::{
    FfmpegCommandBuilder, apply_hwaccel_encoder, apply_standard_transcode_encoding,
    build_ffmpeg_command, is_transcode_enabled,
};
pub use disc_formats::{
    build_audio_cd_track_command, build_bluray_ffmpeg_command, build_multi_disc_concat_list,
    generate_m3u8_playlist, merge_multi_disc_files,
};
pub use ivtc_detector::{IvtcDetector, parse_idet_output};
pub use pipeline::{
    AudioFilterContributor, ChapterAngleContributor, FfmpegArgContributor, FfmpegArgPipeline,
    TranscodePipelineContext, VideoFilterContributor,
};
pub use prober::{
    QualityProbeResult, detect_best_title_info, detect_crop_dimensions, detect_tv_episodes,
    generate_preview_clip, generate_title_thumbnail, probe_dvd_titles, probe_single_title_duration,
    probe_title_stream_details,
};
pub use process_runner::{ChildGuard, RipEvaluationContext, RipOutcome, run_ffmpeg_process};
pub use progress_parser::{
    FfmpegProgressMetrics, extract_kv_field, parse_duration, parse_ffmpeg_progress_line,
};
pub use thumbnail::FfmpegMediaProber;
pub use transcoder::FfmpegTranscoder;
