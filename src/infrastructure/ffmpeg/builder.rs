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

    #[test]
    fn test_builder_pure_helpers_and_hwaccel_mappings() {
        assert_eq!(resolve_subtitle_codec(None), "dvdsub");
        assert_eq!(resolve_subtitle_codec(Some("srt")), "subrip");
        assert_eq!(resolve_subtitle_codec(Some("SUBRIP")), "subrip");
        assert_eq!(resolve_subtitle_codec(Some("dvdsub")), "dvdsub");

        let mut args = Args::default();
        assert!(!is_mkv_output(&args, Path::new("movie.mp4")));
        assert!(is_mkv_output(&args, Path::new("movie.MKV")));
        args.mkv = true;
        assert!(is_mkv_output(&args, Path::new("movie.mp4")));
        args.mkv = false;
        args.profile = "archival".to_string();
        assert!(is_mkv_output(&args, Path::new("movie.mp4")));

        assert_eq!(
            parse_ranked_audio_languages(" eng, FRA , , jpn "),
            vec!["eng", "fra", "jpn"]
        );

        // Bitrate bounds & non-finite fallback
        assert_eq!(calculate_target_video_bitrate_kbps(1, 7200.0, 192), 300);
        assert_eq!(
            calculate_target_video_bitrate_kbps(100_000, 60.0, 128),
            15_000
        );
        let nan_kbps = calculate_target_video_bitrate_kbps(1500, f64::NAN, 128);
        assert_eq!(
            nan_kbps,
            calculate_target_video_bitrate_kbps(1500, 5400.0, 128)
        );

        // VAAPI vs non-VAAPI filter chains
        assert_eq!(
            format_hwaccel_vf_chain("vaapi", &[]).as_deref(),
            Some("format=nv12,hwupload")
        );
        assert_eq!(
            format_hwaccel_vf_chain("vaapi", &["yadif".to_string()]).as_deref(),
            Some("yadif,format=nv12,hwupload")
        );
        assert_eq!(format_hwaccel_vf_chain("nvenc", &[]), None);
        assert_eq!(
            format_hwaccel_vf_chain("nvenc", &["yadif".to_string()]).as_deref(),
            Some("yadif")
        );

        // Hardware encoder mappings across all backends and codecs
        for (hw, codec, expected_enc) in [
            ("nvenc", "h264", "h264_nvenc"),
            ("nvenc", "hevc", "hevc_nvenc"),
            ("nvenc", "av1", "av1_nvenc"),
            ("qsv", "h264", "h264_qsv"),
            ("qsv", "h265", "hevc_qsv"),
            ("qsv", "av1", "av1_qsv"),
            ("vaapi", "h264", "h264_vaapi"),
            ("vaapi", "hevc", "hevc_vaapi"),
            ("vaapi", "av1", "av1_vaapi"),
            ("v4l2m2m", "h264", "h264_v4l2m2m"),
        ] {
            let mut cmd = Command::new("ffmpeg");
            apply_hwaccel_encoder_for_codec(&mut cmd, hw, codec, "fast");
            let argv = collect_args(&cmd);
            assert!(
                argv.windows(2).any(|w| w == ["-c:v", expected_enc]),
                "Expected {} for {}/{}, got {:?}",
                expected_enc,
                hw,
                codec,
                argv
            );
        }

        let mut compat_cmd = Command::new("ffmpeg");
        apply_hwaccel_encoder(&mut compat_cmd, "nvenc", "p4");
        assert_eq!(
            collect_args(&compat_cmd),
            vec!["-c:v", "h264_nvenc", "-preset", "p4"]
        );

        let mut unknown_cmd = Command::new("ffmpeg");
        apply_hwaccel_encoder_for_codec(&mut unknown_cmd, "unknown_hw", "h264", "fast");
        assert!(collect_args(&unknown_cmd).is_empty());
    }

    #[test]
    fn test_audio_subtitle_and_video_filter_chain_options() {
        // Dual audio + loudnorm + downmix + audio_title sanitization
        let mut args = Args::default();
        args.audio_downmix = Some("dolbyprologic".to_string());
        args.dual_audio = true;
        args.normalize_audio = true;
        args.norm_target = Some(-23);
        args.audio_title = Some("Main\x00Track".to_string());
        let mut cmd = Command::new("ffmpeg");
        apply_audio_options(&mut cmd, &args);
        let argv = collect_args(&cmd);
        assert!(argv.iter().any(|a| a.contains("0.707*c2")));
        assert!(argv.windows(2).any(|w| w == ["-c:a:0", "aac"]));
        assert!(argv.windows(2).any(|w| w == ["-c:a:1", "copy"]));
        assert!(
            argv.windows(2)
                .any(|w| w == ["-filter:a:0", "loudnorm=I=-23:TP=-1.5:LRA=11"])
        );
        assert!(
            argv.windows(2)
                .any(|w| w == ["-metadata:s:a", "title=MainTrack"])
        );

        // Explicit audio_track, all_audio, audio_lang, auto_audio_pref, mono/headphone/stereo downmix
        for (mode, expected) in [
            ("mono", "pan=mono|c0=c0"),
            ("headphone", "pan=stereo|FL=0.4*c0"),
            ("stereo", "pan=stereo|c0=c0|c1=c1"),
        ] {
            let mut a = Args::default();
            a.audio_downmix = Some(mode.to_string());
            let mut c = Command::new("ffmpeg");
            apply_audio_options(&mut c, &a);
            assert!(collect_args(&c).iter().any(|s| s.contains(expected)));
        }

        let mut a_track = Args::default();
        a_track.audio_track = Some(2);
        let mut c_track = Command::new("ffmpeg");
        apply_audio_options(&mut c_track, &a_track);
        assert!(
            collect_args(&c_track)
                .windows(2)
                .any(|w| w == ["-map", "0:a:1"])
        );

        let mut a_all = Args::default();
        a_all.all_audio = true;
        let mut c_all = Command::new("ffmpeg");
        apply_audio_options(&mut c_all, &a_all);
        assert!(
            collect_args(&c_all)
                .windows(2)
                .any(|w| w == ["-map", "0:a"])
        );

        let mut a_lang = Args::default();
        a_lang.audio_lang = Some("eng".to_string());
        let mut c_lang = Command::new("ffmpeg");
        apply_audio_options(&mut c_lang, &a_lang);
        assert!(
            collect_args(&c_lang)
                .windows(2)
                .any(|w| w == ["-map", "0:a:m:language:eng"])
        );

        let mut a_pref = Args::default();
        a_pref.auto_audio_pref = Some("jpn,eng".to_string());
        let mut c_pref = Command::new("ffmpeg");
        apply_audio_options(&mut c_pref, &a_pref);
        let pref_args = collect_args(&c_pref);
        assert!(
            pref_args
                .windows(2)
                .any(|w| w == ["-map", "0:a:m:language:jpn?"])
        );
        assert!(
            pref_args
                .windows(2)
                .any(|w| w == ["-map", "0:a:m:language:eng?"])
        );

        // Subtitle options
        let mut s_disabled = Command::new("ffmpeg");
        apply_subtitle_options(&mut s_disabled, &Args::default());
        assert!(collect_args(&s_disabled).is_empty());

        let mut s_args = Args::default();
        s_args.subtitles = true;
        s_args.sub_forced_only = true;
        s_args.sub_default = true;
        s_args.sub_format = Some("srt".to_string());
        let mut s_cmd = Command::new("ffmpeg");
        apply_subtitle_options(&mut s_cmd, &s_args);
        let s_argv = collect_args(&s_cmd);
        assert!(
            s_argv
                .windows(2)
                .any(|w| w == ["-map", "0:s:m:disposition:forced?"])
        );
        assert!(s_argv.windows(2).any(|w| w == ["-c:s", "subrip"]));
        assert!(
            s_argv
                .windows(2)
                .any(|w| w == ["-disposition:s:0", "default"])
        );

        s_args.sub_lang = Some("spa".to_string());
        let mut s_lang_cmd = Command::new("ffmpeg");
        apply_subtitle_options(&mut s_lang_cmd, &s_args);
        assert!(
            collect_args(&s_lang_cmd)
                .windows(2)
                .any(|w| w == ["-map", "0:s:m:language:spa"])
        );

        // Video filter chain with crop + sub_burnin + deinterlace algorithms + tonemap
        let mut vf_args = Args::default();
        vf_args.deinterlace = true;
        vf_args.deinterlace_algo = Some("w3fdif".to_string());
        vf_args.denoise = true;
        vf_args.tonemap = Some("reinhard".to_string());
        vf_args.sub_burnin = true;
        let filters =
            build_video_filter_chain_with_crop(&vf_args, "mobile", Some("crop=704:360:8:60"));
        assert!(filters.contains(&"scale=-2:720".to_string()));
        assert!(filters.contains(&"w3fdif=filter=complex".to_string()));
        assert!(filters.contains(&"crop=704:360:8:60".to_string()));
        assert!(filters.iter().any(|f| f.contains("tonemap=reinhard")));
        assert!(filters.contains(&"subtitles=0:s=0".to_string()));
    }

    #[test]
    fn test_ffmpeg_command_builder_profiles_target_size_hwaccel_and_ffmetadata() {
        // 1. Archival profile produces stream copy + matroska format
        let mut archival = Args::default();
        archival.profile = "archival".to_string();
        archival.ignore_errors = true;
        archival.chapters = true;
        let cmd_arch =
            FfmpegCommandBuilder::new(&archival, Path::new("D:\\"), Path::new("out.mkv"), 1)
                .build();
        let argv_arch = collect_args(&cmd_arch);
        assert!(
            argv_arch
                .windows(2)
                .any(|w| w == ["-err_detect", "ignore_err"])
        );
        assert!(argv_arch.windows(2).any(|w| w == ["-map_chapters", "0"]));
        assert!(argv_arch.windows(2).any(|w| w == ["-c", "copy"]));
        assert!(argv_arch.windows(2).any(|w| w == ["-f", "matroska"]));

        // 2. Mobile profile
        let mut mobile = Args::default();
        mobile.transcode = true;
        mobile.profile = "mobile".to_string();
        let argv_mob = collect_args(
            &FfmpegCommandBuilder::new(&mobile, Path::new("D:\\"), Path::new("m.mp4"), 1).build(),
        );
        assert!(argv_mob.windows(2).any(|w| w == ["-c:v", "libx264"]));
        assert!(argv_mob.windows(2).any(|w| w == ["-crf", "24"]));
        assert!(argv_mob.windows(2).any(|w| w == ["-vf", "scale=-2:720"]));

        // 3. Plex profile
        let mut plex = Args::default();
        plex.transcode = true;
        plex.profile = "plex".to_string();
        plex.codec = "hevc".to_string();
        let argv_plex = collect_args(
            &FfmpegCommandBuilder::new(&plex, Path::new("D:\\"), Path::new("p.mkv"), 1).build(),
        );
        assert!(argv_plex.windows(2).any(|w| w == ["-c:v", "libx265"]));
        assert!(argv_plex.windows(2).any(|w| w == ["-crf", "20"]));
        assert!(argv_plex.windows(2).any(|w| w == ["-b:a", "192k"]));
        assert!(argv_plex.windows(2).any(|w| w == ["-f", "matroska"]));

        // 4. Standard profile with target_size_mb + expected_duration_secs
        let mut sized = Args::default();
        sized.transcode = true;
        sized.hwaccel = "none".to_string();
        sized.target_size_mb = Some(1400);
        let argv_sized = collect_args(
            &FfmpegCommandBuilder::new(&sized, Path::new("D:\\"), Path::new("s.mp4"), 2)
                .with_expected_duration_secs(Some(7200.0))
                .build(),
        );
        assert!(argv_sized.contains(&"-b:v".to_string()));
        assert!(argv_sized.contains(&"-maxrate".to_string()));
        assert!(argv_sized.contains(&"-bufsize".to_string()));

        // 5. Standard profile with VAAPI hwaccel + custom FfmpegArgPipeline
        struct ExtraStage;
        impl crate::infrastructure::ffmpeg::pipeline::FfmpegArgContributor for ExtraStage {
            fn contribute_audio_filters(
                &self,
                _ctx: &TranscodePipelineContext,
                filters: &mut Vec<String>,
            ) {
                filters.push("volume=1.5".to_string());
            }
            fn contribute_output_args(
                &self,
                _ctx: &TranscodePipelineContext,
                args: &mut Vec<String>,
            ) {
                args.push("-movflags".to_string());
                args.push("+faststart".to_string());
            }
        }
        let mut hw_args = Args::default();
        hw_args.transcode = true;
        hw_args.hwaccel = "vaapi".to_string();
        hw_args.codec = "hevc".to_string();
        let mut pipe = FfmpegArgPipeline::build_default();
        pipe.register(Box::new(ExtraStage));
        let argv_hw = collect_args(
            &FfmpegCommandBuilder::new(&hw_args, Path::new("D:\\"), Path::new("hw.mp4"), 1)
                .with_pipeline(pipe)
                .build(),
        );
        assert!(argv_hw.windows(2).any(|w| w == ["-c:v", "hevc_vaapi"]));
        assert!(
            argv_hw
                .windows(2)
                .any(|w| w == ["-vf", "format=nv12,hwupload"])
        );
        assert!(argv_hw.windows(2).any(|w| w == ["-af", "volume=1.5"]));
        assert!(argv_hw.windows(2).any(|w| w == ["-movflags", "+faststart"]));

        // 6. FFMETADATA chapter custom names, blank fallback, and full escaping
        let chapters = vec![
            Chapter {
                index: 1,
                start_secs: 0.0,
                end_secs: 120.5,
                title: "   ".to_string(),
            },
            Chapter {
                index: 2,
                start_secs: 120.5,
                end_secs: 240.0,
                title: "A;B#C\\D\nE".to_string(),
            },
        ];
        let custom = vec!["Intro".to_string()];
        let meta = generate_ffmetadata_chapters("Film #1", &chapters, Some(&custom));
        assert!(meta.contains("title=Film \\#1"));
        assert!(meta.contains("START=0\nEND=120500\ntitle=Intro"));
        assert!(meta.contains("title=A\\;B\\#C\\\\D E"));

        let meta_no_custom = generate_ffmetadata_chapters("", &chapters[..1], None);
        assert!(meta_no_custom.contains("title=Chapter\n"));
    }
}
