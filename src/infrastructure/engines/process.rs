//! Shared child-process line-streaming supervisor and Stage-2 FFmpeg command builder
//! for transcoding engine adapters (`HandBrakeCLI`, `MakeMKV`, `MakeMKV+FFmpeg`, `NativeIfo`).

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

/// Maximum bytes buffered for a single line from a supervised child process (64 KiB OOM cap).
const MAX_SUBPROCESS_LINE_BYTES: usize = 64 * 1024;

use anyhow::{Context, Result, anyhow};

use crate::domain::ports::transcoder::TranscodeOptions;
use crate::infrastructure::ffmpeg::ChildGuard;
use crate::infrastructure::ffmpeg::builder::apply_standard_transcode_encoding;
use crate::infrastructure::storage::has_extension_ci;
use crate::infrastructure::system::configure_silent_command;

/// Selects which child output pipe to stream line-by-line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputPipe {
    /// Stream lines from the child process's standard output (`stdout`).
    Stdout,
    /// Stream lines from the child process's standard error (`stderr`).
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
                stdout,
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
                stderr,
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

fn stream_reader_lines<R: Read + Send + 'static, F: FnMut(&str)>(
    mut reader: R,
    child: &mut ChildGuard,
    _label: &str,
    partial_output: Option<&Path>,
    cancel_flag: Option<&AtomicBool>,
    on_line: &mut F,
) -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let reader_handle = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut line = Vec::with_capacity(512);
        loop {
            match reader.read(&mut buf) {
                Ok(0) => {
                    if !line.is_empty() {
                        let _ = tx.send(String::from_utf8_lossy(&line).into_owned());
                    }
                    break;
                }
                Ok(n) => {
                    for &b in &buf[..n] {
                        if b == b'\n' || b == b'\r' {
                            if !line.is_empty() {
                                let text = String::from_utf8_lossy(&line).into_owned();
                                line.clear();
                                if tx.send(text).is_err() {
                                    return;
                                }
                            }
                        } else if line.len() < MAX_SUBPROCESS_LINE_BYTES {
                            line.push(b);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    });

    loop {
        if cancel_flag.is_some_and(|f| f.load(Ordering::SeqCst)) {
            let _ = child.as_mut().kill();
            let _ = child.as_mut().wait();
            if let Some(path) = partial_output
                && path.exists()
            {
                let _ = std::fs::remove_file(path);
            }
            let _ = reader_handle.join();
            return Err(crate::domain::entities::error::DvdError::Cancelled.into());
        }

        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(line) => on_line(&line),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let _ = reader_handle.join();
    Ok(())
}

/// Returns `true` if `lang` is a safe FFmpeg stream metadata language identifier (`[A-Za-z0-9_-]{1,16}`).
pub(crate) fn is_safe_ffmpeg_token(token: &str) -> bool {
    let trimmed = token.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 16
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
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
        .arg(crate::infrastructure::system::sanitize_cli_path_arg(
            &input_file.to_string_lossy(),
        ));

    // Primary video stream mapping
    cmd.arg("-map").arg("0:v:0?");

    // Audio stream mapping
    if options.all_audio {
        cmd.arg("-map").arg("0:a?");
    } else if let Some(idx) = options.audio_track {
        cmd.arg("-map").arg(format!("0:a:{}?", idx));
    } else if let Some(ref lang) = options.audio_lang
        && is_safe_ffmpeg_token(lang)
    {
        cmd.arg("-map")
            .arg(format!("0:a:m:language:{}?", lang.trim()));
    } else {
        cmd.arg("-map").arg("0:a:0?");
    }

    // Subtitle stream mapping (MKV containers preserve DVD/PGS subtitle streams natively)
    if options.subtitles && has_extension_ci(output_path, "mkv") {
        if let Some(ref lang) = options.sub_lang
            && is_safe_ffmpeg_token(lang)
        {
            cmd.arg("-map")
                .arg(format!("0:s:m:language:{}?", lang.trim()));
        } else {
            cmd.arg("-map").arg("0:s?");
        }
        if options.transcode || !use_combined_stream_copy {
            cmd.arg("-c:s").arg("copy");
        }
    }

    // Video filters (deinterlace, denoise) when transcoding — strictly allowlisted to prevent filtergraph injection
    if options.transcode {
        let mut vf_filters = Vec::new();
        if options.deinterlace {
            let algo = options.deinterlace_algo.as_deref().unwrap_or("yadif");
            let safe_filter = match algo.trim().to_ascii_lowercase().as_str() {
                "bwdif" => "bwdif",
                "w3fdif" => "w3fdif",
                _ => "yadif",
            };
            vf_filters.push(safe_filter.to_string());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_safe_ffmpeg_token() {
        assert!(is_safe_ffmpeg_token("eng"));
        assert!(is_safe_ffmpeg_token("pt-BR"));
        assert!(is_safe_ffmpeg_token("und_01"));
        assert!(!is_safe_ffmpeg_token(""));
        assert!(!is_safe_ffmpeg_token("eng;rm -rf /"));
        assert!(!is_safe_ffmpeg_token("eng:0"));
        assert!(!is_safe_ffmpeg_token(
            "a_token_way_longer_than_sixteen_chars"
        ));
    }

    #[test]
    fn test_build_intermediate_ffmpeg_command_sanitizes_filters_and_paths() {
        let mut opts = TranscodeOptions::default();
        opts.transcode = true;
        opts.deinterlace = true;
        // Inject an unsafe filter string — must fall back to allowlisted "yadif"
        opts.deinterlace_algo = Some("yadif,movie=/etc/passwd".to_string());
        opts.denoise = true;
        opts.audio_lang = Some("eng;bad".to_string());

        let cmd = build_intermediate_ffmpeg_command(
            "ffmpeg",
            Path::new("-leading_dash.mkv"),
            Path::new("out.mkv"),
            &opts,
            false,
        );
        let argv: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(argv.contains(&"./-leading_dash.mkv".to_string()));
        assert!(argv.windows(2).any(|w| w == ["-vf", "yadif,hqdn3d"]));
        assert!(!argv.iter().any(|a| a.contains("etc/passwd")));
        assert!(!argv.iter().any(|a| a.contains("eng;bad")));
    }

    #[test]
    fn test_run_supervised_process_lines_spawn_error() {
        let cmd = Command::new("definitely_nonexistent_binary_dvd_ripper_xyz");
        let res = run_supervised_process_lines(
            cmd,
            "TestTool",
            "definitely_nonexistent_binary_dvd_ripper_xyz",
            OutputPipe::Stdout,
            None,
            None,
            true,
            |_| {},
        );
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("Failed to spawn"));
    }
}
