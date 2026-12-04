//! Single source of truth for FFmpeg command construction, codec/hwaccel mapping, and filter assembly.

use crate::cli::Args;
use crate::domain::entities::disc::Chapter;
use crate::domain::entities::options::{
    AudioEncodingSpec, DiscSelectionSpec, VideoEncodingSpec, VideoFilterSpec,
};
use crate::domain::ports::transcoder::{
    DefaultVideoCodecResolver, TranscodeOptions, VideoCodecResolver,
};
use crate::infrastructure::ffmpeg::pipeline::{FfmpegArgPipeline, TranscodePipelineContext};
use crate::infrastructure::storage::has_extension_ci;
use crate::infrastructure::system::process::configure_silent_command;
use std::path::Path;
use std::process::Command;

/// Determines whether video/audio transcoding is enabled for the given CLI `Args`.
pub fn is_transcode_enabled(args: &Args) -> bool {
    crate::domain::entities::options::resolve_effective_transcode(
        args.transcode,
        &args.engine,
        &args.profile,
        &args.codec,
    )
}

/// Resolves target FFmpeg subtitle codec name from a user format string (`"subrip"`, `"srt"`, `"dvdsub"`).
pub fn resolve_subtitle_codec(sub_format: Option<&str>) -> &'static str {
    match sub_format.unwrap_or("dvdsub").to_ascii_lowercase().as_str() {
        "subrip" | "srt" => "subrip",
        _ => "dvdsub",
    }
}

/// Determines whether output target should use the Matroska MKV container format.
pub fn is_mkv_output(args: &Args, output_path: &Path) -> bool {
    args.mkv
        || args.profile.eq_ignore_ascii_case("archival")
        || has_extension_ci(output_path, "mkv")
}

/// Parses a comma-separated list of preferred ISO-639 audio languages.
pub fn parse_ranked_audio_languages(pref_str: &str) -> Vec<String> {
    pref_str
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Calculates target video bitrate (`kbps`) to fit `duration_secs` inside `target_size_mb`.
pub fn calculate_target_video_bitrate_kbps(
    target_size_mb: u32,
    duration_secs: f64,
    audio_bitrate_kbps: u32,
) -> u32 {
    let eff_dur = if duration_secs.is_finite() {
        duration_secs.max(60.0)
    } else {
        5400.0
    };
    let usable_kbits = (target_size_mb as f64) * 8192.0 * 0.985;
    let total_kbps = (usable_kbits / eff_dur).round() as i64;
    (total_kbps - (audio_bitrate_kbps as i64)).clamp(300, 15_000) as u32
}

/// Formats video filter chain for hardware acceleration modes (e.g. VAAPI `format=nv12,hwupload`).
pub fn format_hwaccel_vf_chain(hwaccel: &str, vf_filters: &[String]) -> Option<String> {
    match hwaccel.to_ascii_lowercase().as_str() {
        "vaapi" => {
            if vf_filters.is_empty() {
                Some("format=nv12,hwupload".to_string())
            } else {
                Some(format!("{},format=nv12,hwupload", vf_filters.join(",")))
            }
        }
        _ => (!vf_filters.is_empty()).then(|| vf_filters.join(",")),
    }
}

/// Applies hardware-accelerated video encoder arguments to `cmd`.
pub fn apply_hwaccel_encoder_for_codec(
    cmd: &mut Command,
    hwaccel: &str,
    codec: &str,
    preset: &str,
) {
    let c = codec.to_ascii_lowercase();
    match hwaccel.to_ascii_lowercase().as_str() {
        "nvenc" => {
            let enc = match c.as_str() {
                "hevc" | "h265" => "hevc_nvenc",
                "av1" => "av1_nvenc",
                _ => "h264_nvenc",
            };
            cmd.args(["-c:v", enc, "-preset", preset]);
        }
        "qsv" => {
            let enc = match c.as_str() {
                "hevc" | "h265" => "hevc_qsv",
                "av1" => "av1_qsv",
                _ => "h264_qsv",
            };
            cmd.args(["-c:v", enc, "-preset", preset]);
        }
        "vaapi" => {
            let enc = match c.as_str() {
                "hevc" | "h265" => "hevc_vaapi",
                "av1" => "av1_vaapi",
                _ => "h264_vaapi",
            };
            cmd.args(["-vaapi_device", "/dev/dri/renderD128", "-c:v", enc]);
        }
        "v4l2" | "v4l2m2m" => {
            cmd.args(["-c:v", "h264_v4l2m2m", "-b:v", "4M"]);
        }
        _ => {}
    }
}

/// Applies hardware-accelerated H.264 encoder flags (backward-compatible helper).
pub fn apply_hwaccel_encoder(cmd: &mut Command, hwaccel: &str, preset: &str) {
    apply_hwaccel_encoder_for_codec(cmd, hwaccel, "h264", preset);
}

/// Applies standard video/audio codec, preset, CRF, hwaccel, and loudness arguments from [`TranscodeOptions`].
pub fn apply_standard_transcode_encoding(
    cmd: &mut Command,
    options: &TranscodeOptions,
    use_combined_stream_copy: bool,
) {
    let is_copy = options.codec.eq_ignore_ascii_case("copy")
        || (use_combined_stream_copy
            && (options.profile.eq_ignore_ascii_case("archival") || !options.transcode))
        || (!options.transcode && options.profile.eq_ignore_ascii_case("archival"));

    if is_copy && use_combined_stream_copy {
        cmd.args(["-c", "copy"]);
        return;
    }

    if is_copy {
        cmd.args(["-c:v", "copy"]);
    } else {
        let hw = options.hwaccel.to_ascii_lowercase();
        if matches!(hw.as_str(), "nvenc" | "qsv" | "vaapi" | "v4l2" | "v4l2m2m") {
            apply_hwaccel_encoder_for_codec(cmd, &options.hwaccel, &options.codec, &options.preset);
        } else {
            let vcodec = DefaultVideoCodecResolver.resolve(&options.codec);
            cmd.args(["-c:v", vcodec, "-preset", &options.preset]);
        }
        let crf = options.crf.map(|c| c.min(51)).unwrap_or(20);
        cmd.args(["-crf", &crf.to_string()]);
    }

    if options.codec.eq_ignore_ascii_case("copy") {
        cmd.args(["-c:a", "copy"]);
    } else {
        if options.normalize_audio {
            let target = options.norm_target.unwrap_or(-16).clamp(-70, -5);
            cmd.args(["-af", &format!("loudnorm=I={}:TP=-1.5:LRA=11", target)]);
        }
        cmd.args(["-c:a", "aac", "-b:a", "192k"]);
    }
}

/// Constructs a video filter chain via [`FfmpegArgPipeline`] with optional pre-probed crop geometry.
pub fn build_video_filter_chain_with_crop(
    args: &Args,
    profile: &str,
    detected_crop: Option<&str>,
) -> Vec<String> {
    let mut video: VideoEncodingSpec = args.into();
    video.profile = profile.to_string();
    let ctx = TranscodePipelineContext {
        title_num: args.title,
        disc: args.into(),
        video,
        filters: args.into(),
        audio: args.into(),
        detected_crop: detected_crop.map(str::to_string),
    };
    let mut vf_filters = FfmpegArgPipeline::build_default().collect_video_filters(&ctx);
    if args.sub_burnin {
        vf_filters.push("subtitles=0:s=0".to_string());
    }
    vf_filters
}

/// Applies audio stream mapping, downmix, loudness normalization, and title metadata flags.
pub fn apply_audio_options(cmd: &mut Command, args: &Args) {
    let target_lufs = args.norm_target.unwrap_or(-16).clamp(-70, -5);
    let norm_filter = format!("loudnorm=I={}:TP=-1.5:LRA=11", target_lufs);

    if let Some(ref downmix_mode) = args.audio_downmix {
        let filter_str = match downmix_mode.to_ascii_lowercase().as_str() {
            "mono" => "pan=mono|c0=c0",
            "dolbyprologic" | "dolbylogic" | "dolphylogic" => {
                "pan=stereo|FL=0.5*c0+0.707*c2+0.5*c4|FR=0.5*c1+0.707*c2+0.5*c5"
            }
            "headphone" => "pan=stereo|FL=0.4*c0+0.4*c2+0.2*c4|FR=0.4*c1+0.4*c2+0.2*c5",
            _ => "pan=stereo|c0=c0|c1=c1",
        };
        cmd.args(["-af", filter_str]);
    }

    if args.dual_audio && args.audio_track.is_none() {
        cmd.args([
            "-map", "0:a:0?", "-c:a:0", "aac", "-b:a:0", "192k", "-ac:a:0", "2",
        ]);
        if args.normalize_audio {
            cmd.args(["-filter:a:0", &norm_filter]);
        }
        cmd.args([
            "-metadata:s:a:0",
            "title=Stereo AAC (Normalized)",
            "-map",
            "0:a:0?",
            "-c:a:1",
            "copy",
            "-metadata:s:a:1",
            "title=5.1 Surround Passthrough",
        ]);
    } else {
        if let Some(track_idx) = args.audio_track {
            let stream_idx = track_idx.saturating_sub(1);
            cmd.args(["-map", &format!("0:a:{}", stream_idx)]);
        } else if args.all_audio {
            cmd.args(["-map", "0:a"]);
        } else if let Some(ref lang) = args.audio_lang
            && crate::infrastructure::engines::process::is_safe_ffmpeg_token(lang)
        {
            cmd.args(["-map", &format!("0:a:m:language:{}", lang.trim())]);
        } else if let Some(ref pref) = args.auto_audio_pref {
            for lang in parse_ranked_audio_languages(pref) {
                if crate::infrastructure::engines::process::is_safe_ffmpeg_token(&lang) {
                    cmd.args(["-map", &format!("0:a:m:language:{}?", lang.trim())]);
                }
            }
        } else {
            cmd.args(["-map", "0:a?"]);
        }
        if args.normalize_audio {
            cmd.args(["-filter:a", &norm_filter]);
        }
    }

    if let Some(ref title) = args.audio_title {
        let safe_title: String = title.chars().filter(|c| !c.is_control()).collect();
        if !safe_title.is_empty() {
            cmd.args(["-metadata:s:a", &format!("title={}", safe_title)]);
        }
    }
}

/// Applies subtitle stream mapping and codec configuration.
pub fn apply_subtitle_options(cmd: &mut Command, args: &Args) {
    if !args.subtitles {
        return;
    }
    if let Some(ref lang) = args.sub_lang
        && crate::infrastructure::engines::process::is_safe_ffmpeg_token(lang)
    {
        cmd.args(["-map", &format!("0:s:m:language:{}", lang.trim())]);
    } else if args.sub_forced_only {
        cmd.args(["-map", "0:s:m:disposition:forced?"]);
    } else {
        cmd.args(["-map", "0:s?"]);
    }
    cmd.args(["-c:s", resolve_subtitle_codec(args.sub_format.as_deref())]);
    if args.sub_default && args.sub_lang.is_none() {
        cmd.args(["-disposition:s:0", "default"]);
    }
}

/// Generates an FFmpeg `;FFMETADATA1` chapter manifest with optional custom chapter names.
pub fn generate_ffmetadata_chapters(
    title_label: &str,
    chapters: &[Chapter],
    custom_names: Option<&[String]>,
) -> String {
    let escape_meta = |s: &str| -> String {
        s.replace('\\', "\\\\")
            .replace('=', "\\=")
            .replace(';', "\\;")
            .replace('#', "\\#")
            .replace(['\r', '\n'], " ")
    };

    let mut out = String::from(";FFMETADATA1\n");
    if !title_label.trim().is_empty() {
        out.push_str(&format!("title={}\n\n", escape_meta(title_label.trim())));
    }

    for (idx, ch) in chapters.iter().enumerate() {
        let start_ms = (ch.start_secs.max(0.0) * 1000.0).round() as u64;
        let end_ms = (ch.end_secs.max(ch.start_secs) * 1000.0).round() as u64;
        let ch_name = custom_names
            .and_then(|names| names.get(idx))
            .filter(|n| !n.trim().is_empty())
            .map(String::as_str)
            .unwrap_or_else(|| {
                if ch.title.trim().is_empty() {
                    "Chapter"
                } else {
                    ch.title.trim()
                }
            });

        out.push_str(&format!(
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={}\n\n",
            start_ms,
            end_ms,
            escape_meta(ch_name)
        ));
    }
    out
}

/// Builder for assembling configured FFmpeg child process commands with pluggable
/// [`VideoCodecResolver`] and [`FfmpegArgPipeline`].
pub struct FfmpegCommandBuilder<'a> {
    args: &'a Args,
    dvd_path: &'a Path,
    output_path: &'a Path,
    title_num: u32,
    codec_resolver: &'a dyn VideoCodecResolver,
    pipeline: Option<FfmpegArgPipeline>,
    expected_duration_secs: Option<f64>,
}

impl<'a> FfmpegCommandBuilder<'a> {
    /// Creates a new [`FfmpegCommandBuilder`] with default codec resolver and argument pipeline.
    #[must_use]
    pub fn new(args: &'a Args, dvd_path: &'a Path, output_path: &'a Path, title_num: u32) -> Self {
        Self {
            args,
            dvd_path,
            output_path,
            title_num,
            codec_resolver: &DefaultVideoCodecResolver,
            pipeline: None,
            expected_duration_secs: None,
        }
    }

    /// Injects a custom [`VideoCodecResolver`] for codec-name-to-encoder mapping.
    #[must_use]
    pub fn with_codec_resolver(mut self, resolver: &'a dyn VideoCodecResolver) -> Self {
        self.codec_resolver = resolver;
        self
    }

    /// Injects a custom [`FfmpegArgPipeline`] to extend pre-input, video filter, audio filter,
    /// and post-input output arguments.
    #[must_use]
    pub fn with_pipeline(mut self, pipeline: FfmpegArgPipeline) -> Self {
        self.pipeline = Some(pipeline);
        self
    }

    /// Supplies the probed or expected title duration in seconds (used when computing
    /// target video bitrate for `--target-size-mb`).
    #[must_use]
    pub fn with_expected_duration_secs(mut self, duration_secs: Option<f64>) -> Self {
        self.expected_duration_secs = duration_secs.filter(|&d| d.is_finite() && d > 0.0);
        self
    }

    /// Assembles the configured [`Command`].
    #[must_use]
    pub fn build(self) -> Command {
        let args = self.args;
        let mut cmd = Command::new(&args.ffmpeg);
        configure_silent_command(&mut cmd);
        cmd.args(["-nostdin", "-stats"]);

        if args.ignore_errors {
            cmd.args([
                "-fflags",
                "+genpts+discardcorrupt",
                "-err_detect",
                "ignore_err",
            ]);
        }

        cmd.args(["-f", "dvdvideo", "-trim", "0"]);
        if self.title_num > 0 {
            cmd.args(["-title", &self.title_num.to_string()]);
        }

        let pipeline = self
            .pipeline
            .unwrap_or_else(FfmpegArgPipeline::build_default);
        let mut ctx = TranscodePipelineContext {
            title_num: self.title_num,
            disc: DiscSelectionSpec::from(args),
            video: VideoEncodingSpec::from(args),
            filters: VideoFilterSpec::from(args),
            audio: AudioEncodingSpec::from(args),
            detected_crop: None,
        };
        for in_arg in pipeline.collect_input_args(&ctx) {
            cmd.arg(in_arg);
        }

        let safe_input =
            crate::infrastructure::system::sanitize_cli_path_arg(&self.dvd_path.to_string_lossy());
        cmd.arg("-i").arg(&safe_input).args(["-map", "0:v"]);
        if args.chapters {
            cmd.args(["-map_chapters", "0"]);
        }

        apply_audio_options(&mut cmd, args);
        let extra_af: Vec<String> = pipeline
            .collect_audio_filters(&ctx)
            .into_iter()
            .filter(|f| !(args.normalize_audio && f.starts_with("loudnorm=")))
            .collect();
        if !extra_af.is_empty() {
            cmd.args(["-af", &extra_af.join(",")]);
        }
        apply_subtitle_options(&mut cmd, args);

        let profile = args.profile.to_ascii_lowercase();
        let codec = args.codec.to_ascii_lowercase();
        let is_mkv = is_mkv_output(args, self.output_path);

        if profile == "archival" || codec == "copy" || !is_transcode_enabled(args) {
            cmd.args(["-c", "copy", "-f", if is_mkv { "matroska" } else { "dvd" }]);
        } else {
            let detected_crop = if args.auto_crop {
                crate::infrastructure::ffmpeg::prober::detect_crop_dimensions(
                    &args.ffmpeg,
                    self.dvd_path,
                    self.title_num,
                    None,
                )
            } else {
                None
            };
            ctx.detected_crop = detected_crop;
            ctx.video.profile = profile.clone();
            let mut vf_filters = pipeline.collect_video_filters(&ctx);
            if args.sub_burnin {
                vf_filters.push("subtitles=0:s=0".to_string());
            }
            let custom_crf = args.crf.map(|c| c.min(51).to_string());
            let hw = args.hwaccel.to_ascii_lowercase();

            if let Some(vf_chain) = format_hwaccel_vf_chain(
                if matches!(profile.as_str(), "mobile" | "plex") {
                    "none"
                } else {
                    &hw
                },
                &vf_filters,
            ) {
                cmd.args(["-vf", &vf_chain]);
            }

            let audio_bitrate = match profile.as_str() {
                "mobile" => {
                    cmd.args([
                        "-c:v",
                        "libx264",
                        "-preset",
                        &args.preset,
                        "-crf",
                        custom_crf.as_deref().unwrap_or("24"),
                    ]);
                    "128k"
                }
                "plex" => {
                    cmd.args([
                        "-c:v",
                        self.codec_resolver.resolve(&codec),
                        "-preset",
                        &args.preset,
                        "-crf",
                        custom_crf.as_deref().unwrap_or("20"),
                    ]);
                    "192k"
                }
                _ => {
                    if matches!(hw.as_str(), "v4l2" | "v4l2m2m" | "vaapi" | "nvenc" | "qsv") {
                        apply_hwaccel_encoder_for_codec(&mut cmd, &hw, &codec, &args.preset);
                    } else {
                        cmd.args([
                            "-c:v",
                            self.codec_resolver.resolve(&codec),
                            "-preset",
                            &args.preset,
                        ]);
                        if let Some(target_mb) = args.target_size_mb
                            && target_mb > 0
                        {
                            let dur_secs = self.expected_duration_secs.unwrap_or(5400.0);
                            let v_kbps =
                                calculate_target_video_bitrate_kbps(target_mb, dur_secs, 128);
                            cmd.args([
                                "-b:v",
                                &format!("{}k", v_kbps),
                                "-maxrate",
                                &format!("{}k", (v_kbps * 5) / 4),
                                "-bufsize",
                                &format!("{}k", v_kbps * 2),
                            ]);
                        } else {
                            cmd.args(["-crf", custom_crf.as_deref().unwrap_or("22")]);
                        }
                    }
                    "128k"
                }
            };

            cmd.args(["-c:a", "aac", "-b:a", audio_bitrate]);
            if is_mkv {
                cmd.args(["-f", "matroska"]);
            }
        }

        for out_arg in pipeline.collect_output_args(&ctx) {
            cmd.arg(out_arg);
        }

        cmd.arg("-y").arg(self.output_path);
        cmd
    }
}

/// Builds an FFmpeg `Command` configured with CLI `Args` for the specified input title and output.
pub fn build_ffmpeg_command(
    args: &Args,
    dvd_path: &Path,
    output_path: &Path,
    title_num: u32,
) -> Command {
    FfmpegCommandBuilder::new(args, dvd_path, output_path, title_num).build()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct CustomCodecResolver;
    impl VideoCodecResolver for CustomCodecResolver {
        fn resolve(&self, _codec: &str) -> &'static str {
            "custom_codec_v1"
        }
    }

    fn collect_args(cmd: &Command) -> Vec<String> {
        cmd.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn test_ffmpeg_command_builder_honors_custom_codec_resolver() {
        let mut args = Args::default();
        args.transcode = true;
        args.hwaccel = "none".to_string();
        let cmd = FfmpegCommandBuilder::new(&args, Path::new("D:\\"), Path::new("out.mp4"), 1)
            .with_codec_resolver(&CustomCodecResolver)
            .build();
        assert_eq!(cmd.get_program(), "ffmpeg");
        let argv = collect_args(&cmd);
        assert!(argv.windows(2).any(|w| w == ["-c:v", "custom_codec_v1"]));

        let cmd2 = build_ffmpeg_command(&args, Path::new("D:\\"), Path::new("out.mp4"), 2);
        assert_eq!(cmd2.get_program(), "ffmpeg");
    }

    #[test]
    fn test_apply_standard_transcode_encoding_stream_copy_and_loudnorm() {
        let mut cmd = Command::new("ffmpeg");
        let opts = TranscodeOptions {
            profile: "archival".to_string(),
            transcode: false,
            ..Default::default()
        };
        apply_standard_transcode_encoding(&mut cmd, &opts, true);
        assert_eq!(collect_args(&cmd), vec!["-c", "copy"]);

        let mut cmd_split = Command::new("ffmpeg");
        let opts_copy = TranscodeOptions {
            codec: "copy".to_string(),
            transcode: true,
            ..Default::default()
        };
        apply_standard_transcode_encoding(&mut cmd_split, &opts_copy, false);
        assert_eq!(
            collect_args(&cmd_split),
            vec!["-c:v", "copy", "-c:a", "copy"]
        );

        let mut cmd_sw = Command::new("ffmpeg");
        let opts_sw = TranscodeOptions {
            codec: "hevc".to_string(),
            preset: "slow".to_string(),
            crf: Some(99),
            hwaccel: "none".to_string(),
            normalize_audio: true,
            transcode: true,
            ..Default::default()
        };
        apply_standard_transcode_encoding(&mut cmd_sw, &opts_sw, true);
        let argv = collect_args(&cmd_sw);
        assert!(argv.windows(2).any(|w| w == ["-c:v", "libx265"]));
        assert!(argv.windows(2).any(|w| w == ["-preset", "slow"]));
        assert!(argv.windows(2).any(|w| w == ["-crf", "51"]));
        assert!(
            argv.windows(2)
                .any(|w| w == ["-af", "loudnorm=I=-16:TP=-1.5:LRA=11"])
        );
    }

    #[test]
    fn test_ffmetadata_and_bitrate_helpers() {
        let chapters = vec![Chapter {
            index: 1,
            start_secs: 0.0,
            end_secs: 300.0,
            title: "Opening=Scene".to_string(),
        }];
        let meta = generate_ffmetadata_chapters("Aliens", &chapters, None);
        assert!(meta.contains(";FFMETADATA1"));
        assert!(meta.contains("title=Opening\\=Scene"));
        assert!(calculate_target_video_bitrate_kbps(1500, 5400.0, 128) >= 300);
    }
}
