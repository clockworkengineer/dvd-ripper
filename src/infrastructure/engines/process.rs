//! Shared child-process line-streaming supervisor and Stage-2 FFmpeg command builder
//! for transcoding engine adapters (`HandBrakeCLI`, `MakeMKV`, `MakeMKV+FFmpeg`, `NativeIfo`).

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow};

use crate::domain::ports::transcoder::TranscodeOptions;
use crate::infrastructure::ffmpeg::ChildGuard;
use crate::infrastructure::ffmpeg::builder::apply_standard_transcode_encoding;
use crate::infrastructure::storage::has_extension_ci;
use crate::infrastructure::system::configure_silent_command;

/// Selects which child output pipe to stream line-by-line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputPipe {
    Stdout,
    Stderr,
}

/// Spawns `cmd` wrapped in a [`ChildGuard`], streams lines from `pipe` to `on_line`,
/// honors cooperative cancellation, cleans up `partial_output` on cancellation/failure,
/// and optionally checks for a zero exit status.
#[allow(clippy::too_many_arguments)]
pub fn run_supervised_process_lines<F>(
    mut cmd: Command,
    label: &str,
    binary_display: &str,
    pipe: OutputPipe,
    partial_output: Option<&Path>,
    cancel_flag: Option<&AtomicBool>,
    check_exit_status: bool,
    mut on_line: F,
) -> Result<()>
where
    F: FnMut(&str),
{
    cmd.stdin(Stdio::null());
    match pipe {
        OutputPipe::Stdout => {
            cmd.stdout(Stdio::piped());
            cmd.stderr(Stdio::null());
        }
        OutputPipe::Stderr => {
            cmd.stdout(Stdio::null());
            cmd.stderr(Stdio::piped());
        }
    }

    let raw_child = cmd.spawn().with_context(|| {
        format!(
            "Failed to spawn {} ('{}'). Ensure it is installed and in PATH.",
            label, binary_display
        )
    })?;
    let mut child = ChildGuard::new(raw_child);

    let reader_result: Result<()> = match pipe {
        OutputPipe::Stdout => {
            let stdout = child
                .as_mut()
                .stdout
                .take()
                .ok_or_else(|| anyhow!("Failed to capture {} stdout", label))?;
            stream_reader_lines(
                BufReader::new(stdout),
                &mut child,
                label,
                partial_output,
                cancel_flag,
                &mut on_line,
            )
        }
        OutputPipe::Stderr => {
            let stderr = child
                .as_mut()
                .stderr
                .take()
                .ok_or_else(|| anyhow!("Failed to capture {} stderr", label))?;
            stream_reader_lines(
                BufReader::new(stderr),
                &mut child,
                label,
                partial_output,
                cancel_flag,
                &mut on_line,
            )
        }
    };
    reader_result?;

    let status = child
        .as_mut()
        .wait()
        .with_context(|| format!("Failed to wait on {} process", label))?;
    child.disarm();

    if check_exit_status && !status.success() {
        if let Some(path) = partial_output
            && path.exists()
        {
            let _ = std::fs::remove_file(path);
        }
        return Err(anyhow!(
            "{} exited with non-zero status code: {:?}",
            label,
            status.code()
        ));
    }

    Ok(())
}

fn stream_reader_lines<R: std::io::Read, F: FnMut(&str)>(
    reader: BufReader<R>,
    child: &mut ChildGuard,
    label: &str,
    partial_output: Option<&Path>,
    cancel_flag: Option<&AtomicBool>,
    on_line: &mut F,
) -> Result<()> {
    for line_res in reader.lines() {
        if cancel_flag.is_some_and(|f| f.load(Ordering::SeqCst)) {
            let _ = child.as_mut().kill();
            let _ = child.as_mut().wait();
            if let Some(path) = partial_output
                && path.exists()
            {
                let _ = std::fs::remove_file(path);
            }
            return Err(anyhow!("{} operation cancelled by user.", label));
        }

        if let Ok(line) = line_res {
            on_line(&line);
        }
    }
    Ok(())
}

/// Builds a Stage-2 FFmpeg `Command` to mux or transcode an extracted/decrypted intermediate
/// media file (`.mkv` or `.vob`) into `output_path` using canonical [`TranscodeOptions`].
pub fn build_intermediate_ffmpeg_command(
    ffmpeg_path: &str,
    input_file: &Path,
    output_path: &Path,
    options: &TranscodeOptions,
    use_combined_stream_copy: bool,
) -> Command {
    let mut cmd = Command::new(ffmpeg_path);
    configure_silent_command(&mut cmd);
    cmd.stdin(Stdio::null())
        .arg("-nostdin")
        .arg("-y")
        .arg("-fflags")
        .arg("+genpts+igndts")
        .arg("-i")
        .arg(input_file);

    // Primary video stream mapping
    cmd.arg("-map").arg("0:v:0?");

    // Audio stream mapping
    if options.all_audio {
        cmd.arg("-map").arg("0:a?");
    } else if let Some(idx) = options.audio_track {
        cmd.arg("-map").arg(format!("0:a:{}?", idx));
    } else if let Some(ref lang) = options.audio_lang {
        cmd.arg("-map").arg(format!("0:a:m:language:{}?", lang));
    } else {
        cmd.arg("-map").arg("0:a:0?");
    }

    // Subtitle stream mapping (MKV containers preserve DVD/PGS subtitle streams natively)
    if options.subtitles && has_extension_ci(output_path, "mkv") {
        if let Some(ref lang) = options.sub_lang {
            cmd.arg("-map").arg(format!("0:s:m:language:{}?", lang));
        } else {
            cmd.arg("-map").arg("0:s?");
        }
        if options.transcode || !use_combined_stream_copy {
            cmd.arg("-c:s").arg("copy");
        }
    }

    // Video filters (deinterlace, denoise) when transcoding
    if options.transcode {
        let mut vf_filters = Vec::new();
        if options.deinterlace {
            let algo = options.deinterlace_algo.as_deref().unwrap_or("yadif");
            vf_filters.push(algo.to_string());
        }
        if options.denoise {
            vf_filters.push("hqdn3d".to_string());
        }
        if !vf_filters.is_empty() {
            cmd.arg("-vf").arg(vf_filters.join(","));
        }
    }

    // Canonical video & audio encoding options
    apply_standard_transcode_encoding(&mut cmd, options, use_combined_stream_copy);

    // Preserve chapter markers
    cmd.arg("-map_chapters").arg("0");

    cmd.arg(output_path);
    cmd
}
