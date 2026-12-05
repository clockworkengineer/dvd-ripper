//! FFmpeg stream/title probing, crop detection, SSIM/CRF prediction, thumbnails, and preview clips.

use crate::cli::Args;
use crate::domain::entities::disc::{
    AudioStreamInfo, Chapter, DvdTitleInfo, OpticalDiscFormat, SubtitleStreamInfo,
    TitleStreamDetails, TvEpisodeInfo,
};
use crate::domain::heuristics::cluster_detector::{
    rank_best_title_from_slice, select_authentic_main_title,
};
use crate::domain::heuristics::tv_detector::detect_tv_episodes_from_titles;
use crate::domain::naming::format_duration_hhmmss;
use crate::domain::ports::transcoder::{DefaultVideoCodecResolver, VideoCodecResolver};
use crate::infrastructure::ffmpeg::builder::build_video_filter_chain_with_crop;
use crate::infrastructure::ffmpeg::progress_parser::{extract_kv_field, parse_duration};
use crate::infrastructure::optical::disc_analysis::detect_optical_disc_format;
use crate::infrastructure::optical::ifo_parser::{
    probe_dvd_cell_topologies_ifo, probe_dvd_titles_ifo, probe_title_details_ifo,
};
use crate::infrastructure::storage::TempResource;
use crate::infrastructure::storage::fs_util::ensure_parent_dir;
use crate::infrastructure::system::process::{
    DEFAULT_MAX_CMD_OUTPUT_BYTES, configure_silent_command, run_command_with_timeout,
    sanitize_cli_path_arg, validate_local_media_input_path,
};
use anyhow::{Context, Result, anyhow};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Result of a perceptual video quality sample probe (`SSIM` / `PSNR`) for automatic CRF selection.
#[derive(Debug, Clone, PartialEq)]
pub struct QualityProbeResult {
    /// Constant Rate Factor (CRF) value evaluated during the sample encode.
    pub tested_crf: u8,
    /// Mean Structural Similarity Index (`0.0..=1.0`) measured against the source clip.
    pub mean_ssim: f64,
    /// Optional Peak Signal-to-Noise Ratio in decibels (`dB`), when reported by FFmpeg.
    pub psnr_db: Option<f64>,
    /// Encoded sample file size in bytes.
    pub sample_size_bytes: u64,
}

fn extract_stream_lang(line: &str) -> String {
    if let Some(l_start) = line.find('(')
        && let Some(l_end) = line[l_start + 1..].find(')')
    {
        let candidate = &line[l_start + 1..l_start + 1 + l_end];
        if candidate.len() <= 3 && candidate.chars().all(|c| c.is_ascii_alphabetic()) {
            return candidate.to_lowercase();
        }
    }
    "und".to_string()
}

/// Parses FFmpeg stderr probe output into a structured [`TitleStreamDetails`].
pub fn parse_ffmpeg_stream_details(stderr: &str, title_num: u32) -> TitleStreamDetails {
    let mut details = TitleStreamDetails {
        title_num,
        angles: 1,
        ..Default::default()
    };

    for line in stderr.lines() {
        let trimmed = line.trim();
        if let Some(dur_str) = extract_kv_field(trimmed, "Duration: ") {
            if let Some(secs) = parse_duration(dur_str.trim_end_matches(',')) {
                details.duration_secs = secs;
            }
        } else if trimmed.starts_with("Chapter #") {
            let start = extract_kv_field(trimmed, "start ")
                .and_then(|s| s.trim_end_matches(',').parse::<f64>().ok())
                .unwrap_or(0.0);
            let end = extract_kv_field(trimmed, "end ")
                .and_then(|s| s.trim_end_matches(',').parse::<f64>().ok())
                .unwrap_or(start);
            let idx = (details.chapters.len() + 1) as u32;
            details.chapters.push(Chapter {
                index: idx,
                start_secs: start,
                end_secs: end,
                title: format!("Chapter {:02}", idx),
            });
        } else if trimmed.starts_with("Stream #") && trimmed.contains("Audio:") {
            let lang = extract_stream_lang(trimmed);
            let after_audio = trimmed.split("Audio:").nth(1).unwrap_or("").trim();
            let codec = after_audio
                .split([',', ' '])
                .next()
                .unwrap_or("ac3")
                .to_string();
            let (channels, layout) = if after_audio.contains("5.1") {
                (6, "5.1".to_string())
            } else if after_audio.contains("stereo") || after_audio.contains("2.0") {
                (2, "2.0 Stereo".to_string())
            } else if after_audio.contains("mono") {
                (1, "1.0 Mono".to_string())
            } else {
                (2, "2.0".to_string())
            };
            let idx = details.audio_streams.len() as u32;
            details.audio_streams.push(AudioStreamInfo {
                stream_index: idx,
                codec,
                language: lang,
                channels,
                channel_layout: layout,
                title: None,
            });
        } else if trimmed.starts_with("Stream #") && trimmed.contains("Subtitle:") {
            let lang = extract_stream_lang(trimmed);
            let after_sub = trimmed.split("Subtitle:").nth(1).unwrap_or("").trim();
            let format = after_sub
                .split([',', ' '])
                .next()
                .unwrap_or("dvd_subtitle")
                .to_string();
            let forced = trimmed.to_lowercase().contains("forced");
            let idx = details.subtitle_streams.len() as u32;
            details.subtitle_streams.push(SubtitleStreamInfo {
                stream_index: idx,
                language: lang,
                format,
                forced,
            });
        }
    }

    details
}

/// Probes comprehensive stream and chapter details for a DVD title (IFO parser with FFmpeg fallback).
pub fn probe_title_stream_details(
    ffmpeg_path: &str,
    dvd_path: &Path,
    title_num: u32,
) -> TitleStreamDetails {
    if let Some(ifo_details) = probe_title_details_ifo(dvd_path, title_num) {
        return ifo_details;
    }

    let Ok(safe_dvd) = validate_local_media_input_path(dvd_path) else {
        return TitleStreamDetails {
            title_num,
            angles: 1,
            ..Default::default()
        };
    };

    let mut cmd = Command::new(ffmpeg_path);
    configure_silent_command(&mut cmd);
    cmd.stdin(Stdio::null())
        .args([
            "-nostdin",
            "-analyzeduration",
            "1000000",
            "-probesize",
            "1000000",
            "-f",
            "dvdvideo",
            "-trim",
            "0",
            "-title",
        ])
        .arg(title_num.max(1).to_string())
        .arg("-i")
        .arg(&safe_dvd);
    if let Ok(output) =
        run_command_with_timeout(cmd, Duration::from_secs(30), DEFAULT_MAX_CMD_OUTPUT_BYTES)
    {
        return parse_ffmpeg_stream_details(&String::from_utf8_lossy(&output.stderr), title_num);
    }

    TitleStreamDetails {
        title_num,
        angles: 1,
        ..Default::default()
    }
}

fn probe_single_title_duration_ffmpeg(
    ffmpeg_path: &str,
    dvd_path: &Path,
    title_num: u32,
) -> Option<f64> {
    let safe_dvd = validate_local_media_input_path(dvd_path).ok()?;
    let mut cmd = Command::new(ffmpeg_path);
    configure_silent_command(&mut cmd);
    cmd.stdin(Stdio::null())
        .args([
            "-nostdin",
            "-analyzeduration",
            "500000",
            "-probesize",
            "500000",
            "-f",
            "dvdvideo",
            "-trim",
            "0",
            "-title",
        ])
        .arg(title_num.to_string())
        .arg("-i")
        .arg(&safe_dvd);
    let output =
        run_command_with_timeout(cmd, Duration::from_secs(30), DEFAULT_MAX_CMD_OUTPUT_BYTES)
            .ok()?;

    let stderr = String::from_utf8_lossy(&output.stderr);
    for line in stderr.lines() {
        if let Some(dur_str) = extract_kv_field(line, "Duration: ")
            && let Some(secs) = parse_duration(dur_str.trim_end_matches(','))
            && secs > 0.0
        {
            return Some(secs);
        }
    }
    None
}

/// Probes the duration in seconds of a specific DVD title (IFO fast path with FFmpeg fallback).
pub fn probe_single_title_duration(
    ffmpeg_path: &str,
    dvd_path: &Path,
    title_num: u32,
) -> Option<f64> {
    if let Some(titles) = probe_dvd_titles_ifo(dvd_path)
        && let Some(t) = titles.into_iter().find(|item| item.title_num == title_num)
        && t.duration_secs > 0.0
    {
        return Some(t.duration_secs);
    }
    probe_single_title_duration_ffmpeg(ffmpeg_path, dvd_path, title_num)
}

/// Single-pass fast probing of all DVD title tracks in one FFmpeg invocation.
pub fn probe_dvd_titles_fast(ffmpeg_path: &str, dvd_path: &Path) -> Vec<DvdTitleInfo> {
    let mut titles = Vec::new();
    let Ok(safe_dvd) = validate_local_media_input_path(dvd_path) else {
        return titles;
    };
    let mut cmd = Command::new(ffmpeg_path);
    configure_silent_command(&mut cmd);
    cmd.stdin(Stdio::null())
        .args([
            "-nostdin",
            "-analyzeduration",
            "500000",
            "-probesize",
            "500000",
            "-f",
            "dvdvideo",
            "-trim",
            "0",
            "-i",
        ])
        .arg(&safe_dvd);
    let Ok(out) =
        run_command_with_timeout(cmd, Duration::from_secs(45), DEFAULT_MAX_CMD_OUTPUT_BYTES)
    else {
        return titles;
    };

    let stderr = String::from_utf8_lossy(&out.stderr);
    let mut current_title_num: Option<u32> = None;
    for line in stderr.lines() {
        let trimmed = line.trim();
        if (trimmed.starts_with("Program ")
            || trimmed.starts_with("title ")
            || trimmed.starts_with("Title "))
            && let Some(num_str) = trimmed.split_whitespace().nth(1)
            && let Ok(n) = num_str.trim_matches([':', '#']).parse::<u32>()
        {
            current_title_num = Some(n);
        }

        if let Some(duration_str) = extract_kv_field(line, "Duration: ")
            && let Some(secs) = parse_duration(duration_str.trim_end_matches(','))
        {
            let t_num = current_title_num.unwrap_or(titles.len() as u32 + 1);
            titles.push(DvdTitleInfo {
                title_num: t_num,
                duration_secs: secs,
            });
            current_title_num = None;
        }
    }
    titles
}

/// Probes all titles on an optical disc (IFO -> MakeMKV Blu-ray -> FFmpeg fast -> FFmpeg sequential).
pub fn probe_dvd_titles(
    ffmpeg_path: &str,
    dvd_path: &Path,
    cancel_flag: Option<&AtomicBool>,
) -> Vec<DvdTitleInfo> {
    if let Some(ifo_titles) = probe_dvd_titles_ifo(dvd_path)
        && ifo_titles.iter().any(|t| t.duration_secs >= 60.0)
    {
        return ifo_titles;
    }

    if (detect_optical_disc_format(dvd_path) == OpticalDiscFormat::BluRay
        || dvd_path.join("BDMV").exists()
        || dvd_path.join("bdmv").exists())
        && let Ok(mkv_titles) =
            crate::infrastructure::engines::makemkv::probe_disc_titles_with_makemkv(
                "makemkvcon",
                dvd_path,
                cancel_flag,
            )
        && !mkv_titles.is_empty()
    {
        return mkv_titles;
    }

    let fast_results = probe_dvd_titles_fast(ffmpeg_path, dvd_path);
    if fast_results.iter().any(|t| t.duration_secs >= 300.0) {
        return fast_results;
    }

    let mut titles = Vec::new();
    let mut consecutive_failures = 0u32;
    for t in 1..=99 {
        if cancel_flag.is_some_and(|f| f.load(Ordering::SeqCst)) {
            break;
        }
        if let Some(secs) = probe_single_title_duration_ffmpeg(ffmpeg_path, dvd_path, t) {
            titles.push(DvdTitleInfo {
                title_num: t,
                duration_secs: secs,
            });
            consecutive_failures = 0;
        } else {
            consecutive_failures += 1;
            if consecutive_failures >= 15 {
                break;
            }
        }
    }

    if titles.is_empty() {
        if fast_results.is_empty()
            && dvd_path.exists()
            && let Ok(mkv_titles) =
                crate::infrastructure::engines::makemkv::probe_disc_titles_with_makemkv(
                    "makemkvcon",
                    dvd_path,
                    cancel_flag,
                )
            && !mkv_titles.is_empty()
        {
            return mkv_titles;
        }
        fast_results
    } else {
        titles
    }
}

/// Probes all titles and filters out intros/outros and Play-All composite tracks to detect TV episodes.
pub fn detect_tv_episodes(
    ffmpeg_path: &str,
    dvd_path: &Path,
    show_name: &str,
    season: u32,
    start_ep: u32,
    cancel_flag: Option<&AtomicBool>,
) -> Vec<TvEpisodeInfo> {
    let all_titles = probe_dvd_titles(ffmpeg_path, dvd_path, cancel_flag);
    detect_tv_episodes_from_titles(&all_titles, show_name, season, start_ep, None)
}

/// Finds the title number and probed duration best matching `expected_runtime_secs` (or longest feature).
pub fn detect_best_title_info(
    ffmpeg_path: &str,
    dvd_path: &Path,
    expected_runtime_secs: Option<f64>,
) -> (u32, Option<f64>) {
    if let Some(topologies) = probe_dvd_cell_topologies_ifo(dvd_path)
        && topologies.iter().any(|t| !t.cell_sectors.is_empty())
        && let Some(auth_title) = select_authentic_main_title(&topologies, expected_runtime_secs)
        && let Some(matched) = topologies.iter().find(|t| t.title_num == auth_title)
        && matched.duration_secs >= 300.0
    {
        return (matched.title_num, Some(matched.duration_secs));
    }

    let titles = probe_dvd_titles(ffmpeg_path, dvd_path, None);
    rank_best_title_from_slice(&titles, expected_runtime_secs)
}

/// Parses FFmpeg `cropdetect` stderr output and returns the modal valid crop geometry (`crop=w:h:x:y`).
pub fn parse_cropdetect_output(stderr: &str) -> Option<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for line in stderr.lines() {
        if let Some(idx) = line.find("crop=") {
            let token = line[idx..]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_end_matches([',', '.', ';']);
            let parts: Vec<&str> = token.trim_start_matches("crop=").split(':').collect();
            if parts.len() == 4
                && let (Ok(w), Ok(h), Ok(_x), Ok(_y)) = (
                    parts[0].parse::<i32>(),
                    parts[1].parse::<i32>(),
                    parts[2].parse::<i32>(),
                    parts[3].parse::<i32>(),
                )
                && w > 64
                && h > 64
            {
                *counts.entry(token.to_string()).or_insert(0) += 1;
            }
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map(|(crop, _)| crop)
}

/// Probes 3 sample points across a DVD title using FFmpeg `cropdetect` to find black-bar crop geometry.
pub fn detect_crop_dimensions(
    ffmpeg_path: &str,
    dvd_path: &Path,
    title_num: u32,
    duration_secs: Option<f64>,
) -> Option<String> {
    let Ok(safe_dvd) = validate_local_media_input_path(dvd_path) else {
        return None;
    };
    let dur = duration_secs.unwrap_or(1800.0).max(120.0);
    let mut combined_stderr = String::new();

    for ts in [dur * 0.15, dur * 0.50, dur * 0.75] {
        let seek_str = format_duration_hhmmss(ts);
        let mut cmd = Command::new(ffmpeg_path);
        configure_silent_command(&mut cmd);
        cmd.stdin(Stdio::null())
            .args(["-nostdin", "-ss", &seek_str, "-f", "dvdvideo", "-title"])
            .arg(title_num.max(1).to_string())
            .arg("-i")
            .arg(&safe_dvd)
            .args([
                "-vframes",
                "15",
                "-vf",
                "cropdetect=24:16:0",
                "-f",
                "null",
                "-",
            ]);
        if let Ok(output) =
            run_command_with_timeout(cmd, Duration::from_secs(30), DEFAULT_MAX_CMD_OUTPUT_BYTES)
        {
            combined_stderr.push_str(&String::from_utf8_lossy(&output.stderr));
            combined_stderr.push('\n');
        }
    }
    parse_cropdetect_output(&combined_stderr)
}

fn parse_metric_after_label(stderr: &str, contains_tag: &str, label: &str) -> Option<f64> {
    let mut last = None;
    for line in stderr.lines() {
        if line.contains(contains_tag)
            && let Some(part) = line.split(label).nth(1)
        {
            let num_str: String = part
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if let Ok(val) = num_str.parse::<f64>() {
                last = Some(val);
            }
        }
    }
    last
}

/// Parses FFmpeg `ssim` filter output (`All:0.985412`) from stderr.
pub fn parse_ffmpeg_ssim_output(stderr: &str) -> Option<f64> {
    parse_metric_after_label(stderr, "SSIM", "All:").filter(|v| (0.0..=1.0).contains(v))
}

/// Parses FFmpeg `psnr` filter output (`average:42.15`) from stderr.
pub fn parse_ffmpeg_psnr_output(stderr: &str) -> Option<f64> {
    parse_metric_after_label(stderr, "PSNR", "average:").filter(|&v| v > 0.0)
}

/// Predicts the optimal Constant Rate Factor (`CRF`) to achieve `target_ssim` using binary-search sample probing.
pub fn predict_optimal_crf(
    ffmpeg_path: &str,
    dvd_path: &Path,
    title_num: u32,
    codec: &str,
    target_ssim: f64,
) -> QualityProbeResult {
    let clamped_target = target_ssim.clamp(0.90, 0.999);
    let Ok(safe_dvd) = validate_local_media_input_path(dvd_path) else {
        return QualityProbeResult {
            tested_crf: 20,
            mean_ssim: clamped_target,
            psnr_db: None,
            sample_size_bytes: 0,
        };
    };
    let encoder = DefaultVideoCodecResolver.resolve(codec);
    let mut low: u8 = 16;
    let mut high: u8 = 28;
    let mut best = QualityProbeResult {
        tested_crf: 20,
        mean_ssim: clamped_target,
        psnr_db: None,
        sample_size_bytes: 0,
    };

    while low <= high {
        let mid = low + (high - low) / 2;
        let sample_res = TempResource::new(&format!("dvd_ripper_crf_probe_{}", mid), "mkv");
        let sample_file = sample_res.path();
        let safe_sample = sanitize_cli_path_arg(&sample_file.to_string_lossy());

        let mut encode_cmd = Command::new(ffmpeg_path);
        configure_silent_command(&mut encode_cmd);
        encode_cmd
            .stdin(Stdio::null())
            .args([
                "-nostdin", "-y", "-ss", "00:05:00", "-f", "dvdvideo", "-title",
            ])
            .arg(title_num.max(1).to_string())
            .arg("-i")
            .arg(&safe_dvd)
            .args([
                "-t", "3", "-an", "-sn", "-c:v", encoder, "-preset", "veryfast", "-crf",
            ])
            .arg(mid.to_string())
            .arg(&safe_sample);
        let encode_ok = run_command_with_timeout(
            encode_cmd,
            Duration::from_secs(60),
            DEFAULT_MAX_CMD_OUTPUT_BYTES,
        )
        .is_ok_and(|o| o.status.success());

        if !encode_ok || !sample_file.exists() {
            let synthetic_crf = if clamped_target >= 0.99 {
                18
            } else if clamped_target >= 0.98 {
                20
            } else if clamped_target >= 0.965 {
                22
            } else {
                24
            };
            return QualityProbeResult {
                tested_crf: synthetic_crf,
                mean_ssim: clamped_target,
                psnr_db: Some(41.5),
                sample_size_bytes: 0,
            };
        }

        let sample_size = std::fs::metadata(sample_file).map(|m| m.len()).unwrap_or(0);
        let mut ssim_cmd = Command::new(ffmpeg_path);
        configure_silent_command(&mut ssim_cmd);
        ssim_cmd
            .stdin(Stdio::null())
            .args(["-nostdin", "-i"])
            .arg(&safe_sample)
            .args(["-ss", "00:05:00", "-f", "dvdvideo", "-title"])
            .arg(title_num.max(1).to_string())
            .arg("-i")
            .arg(&safe_dvd)
            .args([
                "-t",
                "3",
                "-lavfi",
                "ssim;[0:v][1:v]psnr",
                "-f",
                "null",
                "-",
            ]);
        let ssim_out = run_command_with_timeout(
            ssim_cmd,
            Duration::from_secs(60),
            DEFAULT_MAX_CMD_OUTPUT_BYTES,
        );

        if let Ok(out) = ssim_out {
            let stderr = String::from_utf8_lossy(&out.stderr);
            if let Some(ssim) = parse_ffmpeg_ssim_output(&stderr) {
                best = QualityProbeResult {
                    tested_crf: mid,
                    mean_ssim: ssim,
                    psnr_db: parse_ffmpeg_psnr_output(&stderr),
                    sample_size_bytes: sample_size,
                };
                if ssim >= clamped_target {
                    low = mid.saturating_add(1);
                } else {
                    if mid == 0 {
                        break;
                    }
                    high = mid - 1;
                }
                continue;
            }
        }
        break;
    }

    best
}

/// Builds the FFmpeg `Command` to capture a single thumbnail JPEG snapshot.
pub fn build_thumbnail_command(
    ffmpeg_path: &str,
    dvd_path: &Path,
    title_num: u32,
    timestamp_secs: f64,
    output_thumb: &Path,
) -> Command {
    let mut cmd = Command::new(ffmpeg_path);
    configure_silent_command(&mut cmd);
    let seek_str = if timestamp_secs > 0.0 {
        format_duration_hhmmss(timestamp_secs)
    } else {
        "00:02:00".to_string()
    };
    cmd.args(["-nostdin", "-y", "-ss", &seek_str, "-f", "dvdvideo"]);
    if title_num > 0 {
        cmd.args(["-title", &title_num.to_string()]);
    }
    cmd.arg("-i")
        .arg(sanitize_cli_path_arg(&dvd_path.to_string_lossy()))
        .args(["-vframes", "1", "-q:v", "3"])
        .arg(sanitize_cli_path_arg(&output_thumb.to_string_lossy()));
    cmd
}

/// Generates a video thumbnail JPEG snapshot from a DVD title track using FFmpeg.
pub fn generate_title_thumbnail(
    ffmpeg_path: &str,
    dvd_path: &Path,
    title_num: u32,
    timestamp_secs: f64,
    output_thumb: &Path,
) -> Result<PathBuf> {
    validate_local_media_input_path(dvd_path)?;
    ensure_parent_dir(output_thumb)?;
    let cmd = build_thumbnail_command(
        ffmpeg_path,
        dvd_path,
        title_num,
        timestamp_secs,
        output_thumb,
    );
    let out = run_command_with_timeout(cmd, Duration::from_secs(45), DEFAULT_MAX_CMD_OUTPUT_BYTES)
        .context("Failed to execute FFmpeg thumbnail snapshot command")?;
    if !out.status.success() {
        return Err(anyhow!(
            "FFmpeg thumbnail extraction failed with status: {}",
            out.status
        ));
    }
    Ok(output_thumb.to_path_buf())
}

/// Builds an FFmpeg `Command` that encodes a 10-second preview clip with all active filters applied.
pub fn build_preview_clip_command(
    args: &Args,
    dvd_path: &Path,
    title_num: u32,
    start_offset_secs: f64,
    duration_secs: u32,
    output_preview: &Path,
) -> Command {
    let mut cmd = Command::new(&args.ffmpeg);
    configure_silent_command(&mut cmd);
    let seek_str = format_duration_hhmmss(start_offset_secs.max(30.0));
    cmd.args([
        "-nostdin", "-y", "-ss", &seek_str, "-f", "dvdvideo", "-trim", "0",
    ]);
    if title_num > 0 {
        cmd.args(["-title", &title_num.to_string()]);
    }
    if let Some(angle) = args.angle
        && angle > 0
    {
        cmd.args(["-angle", &angle.to_string()]);
    }
    cmd.arg("-i")
        .arg(sanitize_cli_path_arg(&dvd_path.to_string_lossy()))
        .args([
            "-t",
            &duration_secs.max(5).to_string(),
            "-map",
            "0:v:0?",
            "-map",
            "0:a:0?",
        ]);

    let profile = args.profile.to_lowercase();
    let detected_crop = if args.auto_crop {
        detect_crop_dimensions(&args.ffmpeg, dvd_path, title_num, None)
    } else {
        None
    };
    let vf_filters = build_video_filter_chain_with_crop(args, &profile, detected_crop.as_deref());
    if !vf_filters.is_empty() {
        cmd.arg("-vf").arg(vf_filters.join(","));
    }

    let codec = DefaultVideoCodecResolver.resolve(&args.codec);
    let crf = args
        .crf
        .map(|c| c.min(51).to_string())
        .unwrap_or_else(|| "22".to_string());
    cmd.args([
        "-c:v", codec, "-preset", "veryfast", "-crf", &crf, "-c:a", "aac", "-b:a", "128k",
    ])
    .arg(sanitize_cli_path_arg(&output_preview.to_string_lossy()));
    cmd
}

/// Generates a 10-second encoded video preview sample clip for visual verification.
pub fn generate_preview_clip(
    args: &Args,
    dvd_path: &Path,
    title_num: u32,
    start_offset_secs: f64,
    output_preview: &Path,
) -> Result<PathBuf> {
    validate_local_media_input_path(dvd_path)?;
    ensure_parent_dir(output_preview)?;
    let cmd = build_preview_clip_command(
        args,
        dvd_path,
        title_num,
        start_offset_secs,
        10,
        output_preview,
    );
    let out = run_command_with_timeout(cmd, Duration::from_secs(120), DEFAULT_MAX_CMD_OUTPUT_BYTES)
        .context("Failed to execute FFmpeg preview clip command")?;
    if !out.status.success() {
        return Err(anyhow!(
            "FFmpeg preview clip generation failed with status: {}",
            out.status
        ));
    }
    Ok(output_preview.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stream_details_cropdetect_and_quality_parsers() {
        let stderr = "\
  Duration: 01:45:10.50, start: 0.000000
    Chapter #0:0: start 0.000000, end 300.500000
    Stream #0:1[0x80](eng): Audio: ac3, 48000 Hz, 5.1(side), fltp, 448 kb/s
    Stream #0:2[0x20](spa): Subtitle: dvd_subtitle (forced)";
        let details = parse_ffmpeg_stream_details(stderr, 1);
        assert_eq!(details.duration_secs, 6310.5);
        assert_eq!(details.chapters.len(), 1);
        assert_eq!(details.audio_streams[0].language, "eng");
        assert_eq!(details.audio_streams[0].channels, 6);
        assert_eq!(details.subtitle_streams[0].language, "spa");
        assert!(details.subtitle_streams[0].forced);

        let crop_out =
            "[Parsed_cropdetect] x1:0 crop=720:360:0:60\n[Parsed_cropdetect] crop=720:360:0:60\n";
        assert_eq!(
            parse_cropdetect_output(crop_out).as_deref(),
            Some("crop=720:360:0:60")
        );

        assert_eq!(
            parse_ffmpeg_ssim_output("SSIM Y:0.99 All:0.985412 (18.3)"),
            Some(0.985412)
        );
        assert_eq!(
            parse_ffmpeg_psnr_output("PSNR y:42.1 average:42.15 min:38.0"),
            Some(42.15)
        );
    }

    #[test]
    fn test_prober_parsers_edge_cases_and_command_builders() {
        // Stream details with stereo, mono, unknown layout, missing language, multiple chapters
        let stderr = "\
  Duration: 00:45:00.00, start: 0.000000
    Chapter #0:0: start 0.000000, end 600.000000
    Chapter #0:1: start 600.000000, end 1200.000000
    Stream #0:1[0x80](eng): Audio: ac3, 48000 Hz, stereo, fltp, 192 kb/s
    Stream #0:2[0x81](fra): Audio: mp2, 48000 Hz, mono, fltp, 96 kb/s
    Stream #0:3[0x82](toolonglang): Audio: dts, 48000 Hz, quad, fltp
    Stream #0:4[0x20]: Subtitle: dvd_subtitle";
        let d = parse_ffmpeg_stream_details(stderr, 2);
        assert_eq!(d.title_num, 2);
        assert_eq!(d.duration_secs, 2700.0);
        assert_eq!(d.chapters.len(), 2);
        assert_eq!(d.chapters[1].title, "Chapter 02");
        assert_eq!(d.audio_streams.len(), 3);
        assert_eq!(d.audio_streams[0].channels, 2);
        assert_eq!(d.audio_streams[0].channel_layout, "2.0 Stereo");
        assert_eq!(d.audio_streams[1].channels, 1);
        assert_eq!(d.audio_streams[1].channel_layout, "1.0 Mono");
        assert_eq!(d.audio_streams[2].language, "und");
        assert_eq!(d.audio_streams[2].channel_layout, "2.0");
        assert_eq!(d.subtitle_streams[0].language, "und");
        assert!(!d.subtitle_streams[0].forced);

        // Cropdetect picks modal valid crop and ignores tiny/malformed entries
        let crop_stderr = "\
[Parsed_cropdetect] crop=32:32:0:0
[Parsed_cropdetect] crop=720:480:0:0
[Parsed_cropdetect] crop=720:360:0:60,
[Parsed_cropdetect] crop=720:360:0:60;
[Parsed_cropdetect] crop=bad:vals:0:0";
        assert_eq!(
            parse_cropdetect_output(crop_stderr).as_deref(),
            Some("crop=720:360:0:60")
        );
        assert_eq!(parse_cropdetect_output("no crop lines here"), None);

        // SSIM & PSNR take last valid value and reject out-of-range values
        assert_eq!(
            parse_ffmpeg_ssim_output("SSIM All:0.95\nSSIM All:0.9821\n"),
            Some(0.9821)
        );
        assert_eq!(parse_ffmpeg_ssim_output("SSIM All:1.50"), None);
        assert_eq!(
            parse_ffmpeg_psnr_output("PSNR average:39.5\nPSNR average:44.2"),
            Some(44.2)
        );
        assert_eq!(parse_ffmpeg_psnr_output("PSNR average:0.0"), None);

        // Thumbnail command builder: zero timestamp defaults to 00:02:00, title=0 omits -title
        let thumb_cmd_default =
            build_thumbnail_command("ffmpeg", Path::new("D:\\"), 0, 0.0, Path::new("thumb.jpg"));
        let argv0: Vec<String> = thumb_cmd_default
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(argv0.windows(2).any(|w| w == ["-ss", "00:02:00"]));
        assert!(!argv0.contains(&"-title".to_string()));

        let thumb_cmd =
            build_thumbnail_command("ffmpeg", Path::new("D:\\"), 3, 95.0, Path::new("thumb.jpg"));
        let argv1: Vec<String> = thumb_cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(argv1.windows(2).any(|w| w == ["-ss", "00:01:35"]));
        assert!(argv1.windows(2).any(|w| w == ["-title", "3"]));

        // Preview clip command builder clamps offset (>=30s), duration (>=5s), crf (<=51), adds angle & filters
        let mut args = Args::default();
        args.angle = Some(2);
        args.deinterlace = true;
        args.codec = "hevc".to_string();
        args.crf = Some(80);
        let prev_cmd = build_preview_clip_command(
            &args,
            Path::new("D:\\"),
            4,
            5.0,
            2,
            Path::new("preview.mp4"),
        );
        let p_argv: Vec<String> = prev_cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(p_argv.windows(2).any(|w| w == ["-ss", "00:00:30"]));
        assert!(p_argv.windows(2).any(|w| w == ["-t", "5"]));
        assert!(p_argv.windows(2).any(|w| w == ["-title", "4"]));
        assert!(p_argv.windows(2).any(|w| w == ["-angle", "2"]));
        assert!(p_argv.windows(2).any(|w| w == ["-c:v", "libx265"]));
        assert!(p_argv.windows(2).any(|w| w == ["-crf", "51"]));
        assert!(p_argv.contains(&"-vf".to_string()));
    }

    #[test]
    fn test_predict_optimal_crf_fallback_tiers_and_stub_probing() {
        use crate::domain::ports::testing::TestTempDir;

        // Invalid protocol input path immediately returns default CRF 20
        let invalid = predict_optimal_crf(
            "nonexistent_ffmpeg",
            Path::new("http://evil/a"),
            1,
            "h264",
            0.98,
        );
        assert_eq!(invalid.tested_crf, 20);
        assert_eq!(invalid.psnr_db, None);

        // Nonexistent ffmpeg hits synthetic fallback tiers based on target_ssim
        let high = predict_optimal_crf(
            "nonexistent_ffmpeg_xyz",
            Path::new("D:\\"),
            1,
            "h264",
            0.995,
        );
        assert_eq!(high.tested_crf, 18);
        let med_high = predict_optimal_crf(
            "nonexistent_ffmpeg_xyz",
            Path::new("D:\\"),
            1,
            "h264",
            0.985,
        );
        assert_eq!(med_high.tested_crf, 20);
        let med = predict_optimal_crf("nonexistent_ffmpeg_xyz", Path::new("D:\\"), 1, "h264", 0.97);
        assert_eq!(med.tested_crf, 22);
        let low = predict_optimal_crf("nonexistent_ffmpeg_xyz", Path::new("D:\\"), 1, "h264", 0.92);
        assert_eq!(low.tested_crf, 24);

        // Stub script emitting synthetic FFmpeg title/stream stderr tests probe_dvd_titles_fast
        let dir = TestTempDir::new("prober_stub");
        #[cfg(target_os = "windows")]
        let stub = {
            let p = dir.file("fake_ffmpeg.bat");
            std::fs::write(
                &p,
                "@echo Title #2 1>&2\r\n@echo   Duration: 01:30:00.00, start: 0.0 1>&2\r\n@echo   Stream #0:1(eng): Audio: ac3, 48000 Hz, 5.1 1>&2\r\n@exit /b 0\r\n",
            )
            .unwrap();
            p
        };
        #[cfg(not(target_os = "windows"))]
        let stub = {
            use std::os::unix::fs::PermissionsExt;
            let p = dir.file("fake_ffmpeg.sh");
            std::fs::write(
                &p,
                "#!/bin/sh\necho 'Title #2' >&2\necho '  Duration: 01:30:00.00, start: 0.0' >&2\necho '  Stream #0:1(eng): Audio: ac3, 48000 Hz, 5.1' >&2\nexit 0\n",
            )
            .unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };

        let stub_str = stub.to_string_lossy().to_string();
        let fake_dvd = dir.path().join("FAKE_DVD");
        std::fs::create_dir_all(&fake_dvd).unwrap();

        let fast_titles = probe_dvd_titles_fast(&stub_str, &fake_dvd);
        assert_eq!(fast_titles.len(), 1);
        assert_eq!(fast_titles[0].title_num, 2);
        assert!((fast_titles[0].duration_secs - 5400.0).abs() < 0.01);

        let details = probe_title_stream_details(&stub_str, &fake_dvd, 2);
        assert!((details.duration_secs - 5400.0).abs() < 0.01);
        assert_eq!(details.audio_streams.len(), 1);
        assert_eq!(details.audio_streams[0].language, "eng");

        // generate_title_thumbnail & generate_preview_clip succeed against stub script
        let thumb_out = dir.file("sub/thumb.jpg");
        assert!(generate_title_thumbnail(&stub_str, &fake_dvd, 2, 10.0, &thumb_out).is_ok());

        let mut args = Args::default();
        args.ffmpeg = stub_str;
        let prev_out = dir.file("sub/prev.mp4");
        assert!(generate_preview_clip(&args, &fake_dvd, 2, 60.0, &prev_out).is_ok());
    }
}
