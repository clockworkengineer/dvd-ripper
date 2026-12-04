//! Multi-disc stitching, Blu-ray (`BDMV`) command builders, Audio CD FLAC command builders,
//! and UTF-8 `.m3u8` extended playlist generators.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow};

use crate::cli::Args;

/// Builds an FFmpeg `concat` demuxer manifest string for stitching multi-disc movie parts.
///
/// Strips newline/control characters and escapes single quotes to prevent concat directive injection.
pub fn build_multi_disc_concat_list(part_files: &[PathBuf]) -> String {
    let mut manifest = String::new();
    for path in part_files {
        let raw = path.to_string_lossy();
        let sanitized: String = raw
            .chars()
            .filter(|c| !matches!(c, '\r' | '\n' | '\0'))
            .collect();
        let escaped = sanitized.replace('\'', "'\\''");
        manifest.push_str(&format!("file '{}'\n", escaped));
    }
    manifest
}

/// Losslessly merges multi-disc movie files (e.g., Disc 1 + Disc 2 extended editions) using FFmpeg `-f concat`.
pub fn merge_multi_disc_files(
    ffmpeg_path: &str,
    part_files: &[PathBuf],
    output_path: &Path,
) -> Result<PathBuf> {
    if part_files.len() < 2 {
        return Err(anyhow!(
            "At least 2 disc part files are required for multi-disc merging."
        ));
    }
    for part in part_files {
        if !part.exists() {
            return Err(anyhow!(
                "Multi-disc part file does not exist: {}",
                part.display()
            ));
        }
    }
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let list_temp = crate::infrastructure::storage::TempResource::new("dvd_ripper_concat", "txt");
    let manifest = build_multi_disc_concat_list(part_files);
    {
        use std::io::Write;
        let mut f = list_temp.create_exclusive()?;
        f.write_all(manifest.as_bytes())?;
    }

    let mut cmd = Command::new(ffmpeg_path);
    crate::infrastructure::system::configure_silent_command(&mut cmd);
    let status = cmd
        .stdin(std::process::Stdio::null())
        .arg("-nostdin")
        .arg("-y")
        .arg("-f")
        .arg("concat")
        .arg("-safe")
        .arg("0")
        .arg("-i")
        .arg(list_temp.path())
        .arg("-c")
        .arg("copy")
        .arg(output_path)
        .status();

    drop(list_temp);

    let exit = status.context("Failed to spawn FFmpeg concat process")?;
    if !exit.success() {
        return Err(anyhow!(
            "FFmpeg multi-disc concat failed with status: {}",
            exit
        ));
    }

    Ok(output_path.to_path_buf())
}

/// Builds an FFmpeg Command for ripping a Blu-ray (`BDMV`) playlist via the `bluray:` protocol.
pub fn build_bluray_ffmpeg_command(
    args: &Args,
    disc_path: &Path,
    playlist_id: u32,
    output_path: &Path,
) -> Command {
    let mut cmd = Command::new(&args.ffmpeg);
    crate::infrastructure::system::configure_silent_command(&mut cmd);
    cmd.arg("-nostdin");
    cmd.arg("-stats");
    cmd.arg("-playlist").arg(playlist_id.to_string());
    if let Some(angle) = args.angle
        && angle > 0
    {
        cmd.arg("-angle").arg(angle.to_string());
    }
    cmd.arg("-i")
        .arg(format!("bluray:{}", disc_path.to_string_lossy()));
    cmd.arg("-map").arg("0:v:0?");
    if args.all_audio {
        cmd.arg("-map").arg("0:a?");
    } else {
        cmd.arg("-map").arg("0:a:0?");
    }
    if args.subtitles {
        cmd.arg("-map").arg("0:s?");
    }
    if args.chapters {
        cmd.arg("-map_chapters").arg("0");
    }

    let trans_opts: crate::domain::ports::TranscodeOptions = args.into();
    crate::infrastructure::ffmpeg::builder::apply_standard_transcode_encoding(
        &mut cmd,
        &trans_opts,
        true,
    );
    cmd.arg("-y");
    cmd.arg(output_path);
    cmd
}

/// Builds an FFmpeg Command to rip an Audio CD track (`.cda` / `.wav` / `libcdio`) to lossless FLAC with Vorbis tags.
pub fn build_audio_cd_track_command(
    ffmpeg_path: &str,
    source_track: &Path,
    track_num: u32,
    album_title: &str,
    track_title: &str,
    output_flac: &Path,
) -> Command {
    let mut cmd = Command::new(ffmpeg_path);
    crate::infrastructure::system::configure_silent_command(&mut cmd);
    cmd.arg("-nostdin");
    cmd.arg("-y");
    cmd.arg("-i").arg(source_track);
    cmd.arg("-vn");
    cmd.arg("-c:a").arg("flac");
    cmd.arg("-compression_level").arg("8");
    cmd.arg("-metadata").arg(format!("track={}", track_num));
    if !album_title.trim().is_empty() {
        cmd.arg("-metadata")
            .arg(format!("album={}", album_title.trim()));
    }
    if !track_title.trim().is_empty() {
        cmd.arg("-metadata")
            .arg(format!("title={}", track_title.trim()));
    }
    cmd.arg(output_flac);
    cmd
}

/// Generates a UTF-8 `.m3u8` extended playlist for ripped Audio CD or Concert Chapter tracks.
pub fn generate_m3u8_playlist(tracks: &[(String, f64, PathBuf)]) -> String {
    let mut out = String::from("#EXTM3U\n");
    for (title, duration_secs, path) in tracks {
        let secs = duration_secs.max(0.0).round() as i64;
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.rsplit(['/', '\\']).next().unwrap_or(s))
            .unwrap_or("track.flac");
        out.push_str(&format!("#EXTINF:{},{}\n{}\n", secs, title, file_name));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd_args(cmd: &Command) -> Vec<String> {
        cmd.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn test_build_multi_disc_concat_list_escapes_single_quotes() {
        let parts = vec![
            PathBuf::from("/rips/LOTR_Disc1.mkv"),
            PathBuf::from("/rips/King's_Return_Disc2.mkv"),
        ];
        let manifest = build_multi_disc_concat_list(&parts);
        assert_eq!(
            manifest,
            "file '/rips/LOTR_Disc1.mkv'\nfile '/rips/King'\\''s_Return_Disc2.mkv'\n"
        );
    }

    #[test]
    fn test_merge_multi_disc_files_validation_errors() {
        let one = vec![PathBuf::from("part1.mkv")];
        let err_count =
            merge_multi_disc_files("ffmpeg", &one, Path::new("merged.mkv")).unwrap_err();
        assert!(err_count.to_string().contains("At least 2"));

        let missing = vec![
            PathBuf::from("Z:\\NoSuchDir\\part1.mkv"),
            PathBuf::from("Z:\\NoSuchDir\\part2.mkv"),
        ];
        let err_missing =
            merge_multi_disc_files("ffmpeg", &missing, Path::new("merged.mkv")).unwrap_err();
        assert!(err_missing.to_string().contains("does not exist"));
    }

    #[test]
    fn test_build_bluray_ffmpeg_command_flags() {
        let args = Args {
            ffmpeg: "custom_ffmpeg".to_string(),
            angle: Some(2),
            all_audio: true,
            subtitles: true,
            chapters: true,
            profile: "archival".to_string(),
            transcode: false,
            ..Default::default()
        };
        let cmd = build_bluray_ffmpeg_command(
            &args,
            Path::new("E:\\"),
            42,
            Path::new("C:\\Out\\movie.mkv"),
        );
        assert_eq!(cmd.get_program(), "custom_ffmpeg");
        let argv = cmd_args(&cmd);
        assert!(argv.windows(2).any(|w| w == ["-playlist", "42"]));
        assert!(argv.windows(2).any(|w| w == ["-angle", "2"]));
        assert!(argv.iter().any(|a| a == "bluray:E:\\"));
        assert!(argv.windows(2).any(|w| w == ["-map", "0:a?"]));
        assert!(argv.windows(2).any(|w| w == ["-map", "0:s?"]));
        assert!(argv.windows(2).any(|w| w == ["-map_chapters", "0"]));
        assert!(argv.windows(2).any(|w| w == ["-c", "copy"]));

        // Non-archival software transcode emits video & audio encoder flags
        let transcode_args = Args {
            transcode: true,
            codec: "hevc".to_string(),
            profile: "balanced".to_string(),
            hwaccel: "none".to_string(),
            ..Default::default()
        };
        let cmd_enc = build_bluray_ffmpeg_command(
            &transcode_args,
            Path::new("E:\\"),
            1,
            Path::new("C:\\Out\\movie.mp4"),
        );
        let enc_argv = cmd_args(&cmd_enc);
        assert!(enc_argv.windows(2).any(|w| w == ["-map", "0:a:0?"]));
        assert!(enc_argv.windows(2).any(|w| w == ["-c:v", "libx265"]));
    }

    #[test]
    fn test_build_audio_cd_track_command_and_m3u8_playlist() {
        let cmd = build_audio_cd_track_command(
            "ffmpeg",
            Path::new("D:\\Track01.cda"),
            1,
            "  Dark Side  ",
            "   ",
            Path::new("C:\\Music\\01.flac"),
        );
        let argv = cmd_args(&cmd);
        assert!(argv.iter().any(|a| a == "-vn"));
        assert!(argv.windows(2).any(|w| w == ["-c:a", "flac"]));
        assert!(argv.windows(2).any(|w| w == ["-metadata", "track=1"]));
        assert!(
            argv.windows(2)
                .any(|w| w == ["-metadata", "album=Dark Side"])
        );
        // Blank track title is omitted
        assert!(!argv.iter().any(|a| a.starts_with("title=")));

        let playlist = generate_m3u8_playlist(&[
            (
                "Speak to Me".to_string(),
                67.6,
                PathBuf::from("C:\\Music\\01.flac"),
            ),
            ("Invalid".to_string(), -5.0, PathBuf::from("02.flac")),
        ]);
        assert!(playlist.starts_with("#EXTM3U\n"));
        assert!(playlist.contains("#EXTINF:68,Speak to Me\n01.flac\n"));
        assert!(playlist.contains("#EXTINF:0,Invalid\n02.flac\n"));
    }
}
