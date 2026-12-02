use crate::cli::Args;
use crate::domain::ports::transcoder::{
    DefaultVideoCodecResolver, TranscodeOptions, VideoCodecResolver,
};
use std::path::Path;
use std::process::Command;

/// Applies standard video/audio codec, preset, CRF, hwaccel, and audio loudness arguments
/// to an FFmpeg `Command` from canonical [`TranscodeOptions`].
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
        cmd.arg("-c").arg("copy");
        return;
    }

    if is_copy {
        cmd.arg("-c:v").arg("copy");
    } else {
        if options.hwaccel != "none" && !options.hwaccel.is_empty() {
            crate::ffmpeg::apply_hwaccel_encoder(cmd, &options.hwaccel, &options.preset);
        } else {
            let vcodec = DefaultVideoCodecResolver.resolve(&options.codec);
            cmd.arg("-c:v").arg(vcodec);
            cmd.arg("-preset").arg(&options.preset);
        }
        let crf = options.crf.map(|c| c.min(51)).unwrap_or(20);
        cmd.arg("-crf").arg(crf.to_string());
    }

    if options.codec.eq_ignore_ascii_case("copy") {
        cmd.arg("-c:a").arg("copy");
    } else if options.normalize_audio {
        cmd.arg("-af").arg("loudnorm=I=-16:TP=-1.5:LRA=11");
        cmd.arg("-c:a").arg("aac").arg("-b:a").arg("192k");
    } else {
        cmd.arg("-c:a").arg("aac").arg("-b:a").arg("192k");
    }
}

/// Builder pattern for assembling configured FFmpeg child process commands with pluggable codec strategies.
pub struct FfmpegCommandBuilder<'a> {
    args: &'a Args,
    dvd_path: &'a Path,
    output_path: &'a Path,
    title_num: u32,
    codec_resolver: &'a dyn VideoCodecResolver,
}

impl<'a> FfmpegCommandBuilder<'a> {
    pub fn new(args: &'a Args, dvd_path: &'a Path, output_path: &'a Path, title_num: u32) -> Self {
        Self {
            args,
            dvd_path,
            output_path,
            title_num,
            codec_resolver: &DefaultVideoCodecResolver,
        }
    }

    pub fn with_codec_resolver(mut self, resolver: &'a dyn VideoCodecResolver) -> Self {
        self.codec_resolver = resolver;
        self
    }

    pub fn build(self) -> Command {
        crate::ffmpeg::build_ffmpeg_command(
            self.args,
            self.dvd_path,
            self.output_path,
            self.title_num,
        )
    }
}

/// Builds an FFmpeg Command configured with parameters for the specified input title and target output.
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

    #[test]
    fn test_ffmpeg_command_builder_construction() {
        let args = Args::default();
        let builder = FfmpegCommandBuilder::new(&args, Path::new("D:\\"), Path::new("out.mp4"), 1)
            .with_codec_resolver(&CustomCodecResolver);

        let cmd = builder.build();
        let program = cmd.get_program();
        assert_eq!(program, "ffmpeg");

        let cmd2 = build_ffmpeg_command(&args, Path::new("D:\\"), Path::new("out.mp4"), 2);
        assert_eq!(cmd2.get_program(), "ffmpeg");
    }

    fn collect_args(cmd: &Command) -> Vec<String> {
        cmd.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn test_apply_standard_transcode_encoding_stream_copy_variants() {
        // Combined copy when profile = archival and use_combined_stream_copy = true
        let mut cmd = Command::new("ffmpeg");
        let opts = TranscodeOptions {
            profile: "archival".to_string(),
            transcode: false,
            ..Default::default()
        };
        apply_standard_transcode_encoding(&mut cmd, &opts, true);
        assert_eq!(collect_args(&cmd), vec!["-c", "copy"]);

        // Split copy when codec = "copy" and use_combined_stream_copy = false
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
    }

    #[test]
    fn test_apply_standard_transcode_encoding_software_crf_and_loudnorm() {
        let mut cmd = Command::new("ffmpeg");
        let opts = TranscodeOptions {
            codec: "hevc".to_string(),
            preset: "slow".to_string(),
            crf: Some(99), // should clamp to 51
            hwaccel: "none".to_string(),
            normalize_audio: true,
            transcode: true,
            ..Default::default()
        };
        apply_standard_transcode_encoding(&mut cmd, &opts, true);
        let argv = collect_args(&cmd);
        assert!(argv.windows(2).any(|w| w == ["-c:v", "libx265"]));
        assert!(argv.windows(2).any(|w| w == ["-preset", "slow"]));
        assert!(argv.windows(2).any(|w| w == ["-crf", "51"]));
        assert!(
            argv.windows(2)
                .any(|w| w == ["-af", "loudnorm=I=-16:TP=-1.5:LRA=11"])
        );
        assert!(argv.windows(2).any(|w| w == ["-c:a", "aac"]));
    }
}
