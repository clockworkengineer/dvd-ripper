//! FFmpeg child process supervision, zero-allocation stderr streaming, and rip outcome evaluation.

use crate::cli::Args;
use crate::domain::entities::job::ProgressEvent;
use crate::domain::ports::transcoder::ProgressObserver;
use crate::infrastructure::ffmpeg::builder::FfmpegCommandBuilder;
use crate::infrastructure::ffmpeg::prober::{detect_best_title_info, probe_single_title_duration};
use crate::infrastructure::ffmpeg::progress_parser::{
    extract_kv_field, extract_kv_field_bytes, parse_duration, parse_ffmpeg_progress_bytes,
};
use anyhow::{Context, Result, anyhow};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};

/// Evaluates whether an FFmpeg rip execution produced a verified output despite trailing disc EOF notices.
#[derive(Debug, PartialEq)]
pub enum RipOutcome {
    /// FFmpeg exited cleanly with a verified output file.
    Success,
    /// FFmpeg exited non-zero near end-of-disc, but the output met size and duration checks.
    TrailingSectorNotice {
        /// Process exit code returned by FFmpeg, if available.
        exit_code: Option<i32>,
        /// Size of the produced output file in megabytes.
        output_size_mb: f64,
        /// Duration of media successfully processed in minutes.
        ripped_mins: f64,
    },
    /// Rip failed with an unrecoverable error described by the message.
    FatalError(String),
}

/// Typed context for evaluating whether an FFmpeg rip execution produced a verified, complete output.
#[derive(Debug, Clone)]
pub struct RipEvaluationContext<'a> {
    /// Whether the FFmpeg child process exited with status code `0`.
    pub exit_status_success: bool,
    /// Raw process exit code, if the process exited normally.
    pub exit_code: Option<i32>,
    /// Final size of the output file on disk in bytes.
    pub output_size: u64,
    /// Last encoded timestamp reported by FFmpeg progress output, in seconds.
    pub last_progress_secs: f64,
    /// Expected total duration of the title in seconds, if known.
    pub total_seconds: Option<f64>,
    /// Whether stderr contained a demuxer/read error indicator.
    pub demux_error: bool,
    /// Whether stderr indicated an empty output stream.
    pub empty_output: bool,
    /// Whether stderr indicated a CSS decryption error.
    pub css_error: bool,
    /// Resolved 1-based DVD title number that was ripped.
    pub resolved_title: u32,
    /// Destination path of the ripped output file.
    pub output_path: &'a Path,
    /// Tail buffer of recent error lines captured from FFmpeg stderr.
    pub last_error_lines: &'a [String],
    /// Whether this rip ran as part of a multi-title batch operation.
    pub is_batch: bool,
}

impl<'a> RipEvaluationContext<'a> {
    /// Evaluates rip telemetry and output file metrics into a structured [`RipOutcome`].
    pub fn evaluate(&self) -> RipOutcome {
        let min_valid_size = if self.is_batch {
            30_000_000
        } else {
            50_000_000
        };
        let is_premature_truncation = self
            .total_seconds
            .filter(|&total| total >= 300.0)
            .is_some_and(|total| {
                self.last_progress_secs > 0.0 && self.last_progress_secs < total * 0.85
            });
        let is_premature_demux_error =
            self.demux_error && (self.output_size < min_valid_size || is_premature_truncation);
        let is_fatal_error = self.output_size == 0
            || is_premature_demux_error
            || is_premature_truncation
            || self.empty_output
            || self.css_error;

        let has_completed_feature = self.output_size >= min_valid_size
            && !self.css_error
            && !self.empty_output
            && self.last_progress_secs >= 300.0
            && (self.total_seconds.is_none()
                || self.last_progress_secs >= self.total_seconds.unwrap_or(0.0) * 0.85);

        if self.exit_status_success && !is_fatal_error {
            RipOutcome::Success
        } else if has_completed_feature {
            RipOutcome::TrailingSectorNotice {
                exit_code: self.exit_code,
                output_size_mb: self.output_size as f64 / 1_000_000.0,
                ripped_mins: self.last_progress_secs / 60.0,
            }
        } else {
            let err_msg = if self.css_error {
                format!(
                    "FFmpeg cannot rip this encrypted DVD because CSS support is unavailable. Install libdvdcss and retry (output: {}).",
                    self.output_path.display()
                )
            } else if is_premature_demux_error || is_premature_truncation {
                let pct = self
                    .total_seconds
                    .filter(|&t| t > 0.0)
                    .map(|t| (self.last_progress_secs / t * 100.0).clamp(0.0, 100.0))
                    .unwrap_or(0.0);
                format!(
                    "DVD Title #{} stopped early at {:.1}% ({:.1} mins / {:.1} MB) due to copy-protection bad sectors or demux read error. On copy-protected discs, select Title #2 or check detection.",
                    self.resolved_title,
                    pct,
                    self.last_progress_secs / 60.0,
                    self.output_size as f64 / 1_000_000.0
                )
            } else if !self.exit_status_success {
                let detail = if !self.last_error_lines.is_empty() {
                    format!(": {}", self.last_error_lines.join(" | "))
                } else {
                    String::new()
                };
                format!(
                    "FFmpeg exited with non-zero status code: {:?}{}",
                    self.exit_code, detail
                )
            } else {
                format!(
                    "FFmpeg did not produce a valid rip at {} (output size: {} bytes; DVD demux error: {})",
                    self.output_path.display(),
                    self.output_size,
                    self.demux_error
                )
            };
            RipOutcome::FatalError(err_msg)
        }
    }
}

/// Spawns an FFmpeg `Command`, streams stderr through zero-allocation progress parsing,
/// handles cooperative cancellation with [`ChildGuard`], and cleans up partial outputs on error/cancel.
#[allow(clippy::too_many_arguments)]
pub fn stream_ffmpeg_command_with_progress(
    mut cmd: Command,
    ffmpeg_label: &str,
    output_path: &Path,
    expected_duration_secs: Option<f64>,
    progress_range: (f64, f64),
    speed_prefix: Option<&str>,
    observer: Option<&dyn ProgressObserver>,
    cancel_flag: Option<Arc<AtomicBool>>,
) -> Result<()> {
    if output_path.exists() {
        let _ = std::fs::remove_file(output_path);
    }

    cmd.stdin(Stdio::null());
    cmd.stderr(Stdio::piped());
    cmd.stdout(Stdio::null());

    let raw_child = cmd.spawn().with_context(|| {
        format!(
            "Failed to spawn FFmpeg process ('{}'). Is FFmpeg installed?",
            ffmpeg_label
        )
    })?;
    let mut child = ChildGuard::new(raw_child);

    let mut stderr = child
        .as_mut()
        .stderr
        .take()
        .ok_or_else(|| anyhow!("Failed to capture FFmpeg stderr"))?;

    let mut total_duration = expected_duration_secs.unwrap_or(0.0);
    let mut buf = [0u8; 1024];
    let mut line_bytes = Vec::with_capacity(512);
    let (range_start, range_span) = (
        progress_range.0,
        (progress_range.1 - progress_range.0).max(0.0),
    );

    loop {
        if cancel_flag
            .as_ref()
            .is_some_and(|f| f.load(Ordering::SeqCst))
        {
            let _ = child.as_mut().kill();
            let _ = child.as_mut().wait();
            if output_path.exists() {
                let _ = std::fs::remove_file(output_path);
            }
            return Err(anyhow!("FFmpeg transcode cancelled by user."));
        }

        match stderr.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                for &b in &buf[..n] {
                    if b == b'\r' || b == b'\n' {
                        if !line_bytes.is_empty() {
                            let line_str = String::from_utf8_lossy(&line_bytes);
                            if total_duration <= 0.0
                                && let Some(dur_str) = extract_kv_field(&line_str, "Duration: ")
                                && let Some(dur) = parse_duration(dur_str.trim_end_matches(','))
                            {
                                total_duration = dur;
                            }

                            if let Some(slice) = parse_ffmpeg_progress_bytes(&line_bytes) {
                                if total_duration > 0.0
                                    && let Some(time) = slice.time_secs
                                {
                                    let pct = (time / total_duration).clamp(0.0, 1.0);
                                    let mapped_pct = range_start + (pct * range_span);
                                    let fps_str = slice
                                        .fps
                                        .map(|f| format!("{:.1}", f))
                                        .unwrap_or_else(|| "N/A".to_string());
                                    let raw_speed = slice.speed.unwrap_or("1.0x");
                                    let speed_str = match speed_prefix {
                                        Some(prefix) => format!("{} {}", prefix, raw_speed),
                                        None => raw_speed.to_string(),
                                    };
                                    if let Some(obs) = observer {
                                        obs.on_progress(mapped_pct, &fps_str, &speed_str);
                                    }
                                }
                            } else if (line_str.starts_with('[')
                                || line_str.contains("error")
                                || line_str.contains("Error"))
                                && let Some(obs) = observer
                            {
                                obs.on_log(&line_str);
                            }
                            line_bytes.clear();
                        }
                    } else if line_bytes.len() < 64 * 1024 {
                        line_bytes.push(b);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }

    let status = child
        .as_mut()
        .wait()
        .context("Failed to wait on FFmpeg process")?;
    child.disarm();

    if !status.success() {
        if output_path.exists() {
            let _ = std::fs::remove_file(output_path);
        }
        return Err(anyhow!(
            "FFmpeg transcoding exited with non-zero code: {:?}",
            status.code()
        ));
    }

    Ok(())
}

fn emit_log(tx: Option<&Sender<ProgressEvent>>, msg: String) {
    if let Some(sender) = tx {
        let _ = sender.send(ProgressEvent::Log(msg));
    } else {
        println!("{}", msg);
        std::io::stdout().flush().ok();
    }
}

fn emit_rip_success(
    tx: Option<&Sender<ProgressEvent>>,
    _display_title: &str,
    absolute_output: &Path,
    is_batch: bool,
) {
    if let Some(sender) = tx {
        let _ = sender.send(ProgressEvent::Progress {
            percent: 100.0,
            fps: "N/A".to_string(),
            speed: "N/A".to_string(),
        });
        if is_batch {
            let _ = sender.send(ProgressEvent::Log(format!(
                "Successfully finished episode: {}",
                absolute_output.display()
            )));
        } else {
            let _ = sender.send(ProgressEvent::Success(absolute_output.to_path_buf()));
        }
    } else {
        println!(
            "\n\nSuccess! DVD ripped successfully to: {}",
            absolute_output.display()
        );
    }
}

/// Executes an FFmpeg transcode process with live stderr progress parsing, sector retries, and cancellation.
#[allow(clippy::too_many_arguments)]
pub fn run_ffmpeg_process(
    args: &Args,
    dvd_path: &Path,
    absolute_output: &Path,
    display_title: &str,
    expected_runtime_secs: Option<f64>,
    tx: Option<Sender<ProgressEvent>>,
    cancel_rx: Option<Receiver<()>>,
    cancel_flag: Option<Arc<AtomicBool>>,
    is_batch: bool,
) -> Result<()> {
    let max_retries = if dvd_path.exists() {
        args.sector_retries.min(10)
    } else {
        0
    };
    let mut attempt: u32 = 0;

    loop {
        let mut attempt_args = args.clone();
        if attempt > 0 {
            attempt_args.ignore_errors = true;
            emit_log(
                tx.as_ref(),
                format!(
                    "Retrying rip (attempt {}/{}) with error-tolerant demux flags enabled after bad sector / demux interruption...",
                    attempt, max_retries
                ),
            );
            std::thread::sleep(std::time::Duration::from_millis(600));
        }

        let (resolved_title, probed_duration) = if attempt_args.title == 0 {
            let msg = if let Some(target) = expected_runtime_secs {
                format!(
                    "Auto-detecting DVD title matching movie running time ({:.0} mins)...",
                    target / 60.0
                )
            } else {
                "Auto-detecting title with longest duration on DVD...".to_string()
            };
            emit_log(tx.as_ref(), msg);

            let (detected, duration_opt) =
                detect_best_title_info(&attempt_args.ffmpeg, dvd_path, expected_runtime_secs);
            let reason = if expected_runtime_secs.is_some() {
                "matched running time"
            } else {
                "longest duration"
            };
            emit_log(
                tx.as_ref(),
                format!("Auto-selected Title #{} ({})", detected, reason),
            );
            (detected, duration_opt)
        } else if attempt_args.start_chapter.is_some()
            || attempt_args.end_chapter.is_some()
            || expected_runtime_secs.is_some_and(|d| d > 0.0)
        {
            (attempt_args.title, expected_runtime_secs)
        } else {
            let dur =
                probe_single_title_duration(&attempt_args.ffmpeg, dvd_path, attempt_args.title);
            (attempt_args.title, dur)
        };

        if let Some(ref sender) = tx {
            let _ = sender.send(ProgressEvent::Progress {
                percent: 0.0,
                fps: "N/A".to_string(),
                speed: "N/A".to_string(),
            });
        }

        let mut cmd =
            FfmpegCommandBuilder::new(&attempt_args, dvd_path, absolute_output, resolved_title)
                .with_expected_duration_secs(probed_duration.or(expected_runtime_secs))
                .build();

        let mode_desc = if attempt_args.transcode {
            "Transcoding to high-quality H.264 video & AAC audio..."
        } else {
            "Performing fast, lossless stream copy (remuxing)..."
        };
        emit_log(tx.as_ref(), mode_desc.to_string());
        emit_log(
            tx.as_ref(),
            format!(
                "Running command: {} {:?}",
                attempt_args.ffmpeg,
                cmd.get_args().collect::<Vec<_>>()
            ),
        );
        emit_log(tx.as_ref(), format!("Ripping Film: {}", display_title));

        if absolute_output.exists() {
            std::fs::remove_file(absolute_output).with_context(|| {
                format!(
                    "Failed to remove existing output file {}",
                    absolute_output.display()
                )
            })?;
        }

        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::null());
        cmd.stderr(Stdio::piped());

        let raw_child = cmd
            .spawn()
            .context("Failed to spawn FFmpeg process. Is it installed and in your PATH?")?;
        let mut child = ChildGuard::new(raw_child);
        let mut stderr = child
            .as_mut()
            .stderr
            .take()
            .ok_or_else(|| anyhow!("Failed to capture FFmpeg stderr"))?;

        let mut total_seconds: Option<f64> = probed_duration.or(expected_runtime_secs);
        let mut demux_error = false;
        let mut empty_output = false;
        let mut css_error = false;
        let mut last_progress_secs: f64 = 0.0;
        let mut last_error_lines: VecDeque<String> = VecDeque::with_capacity(10);
        let mut buf = [0u8; 1024];
        let mut line_bytes = Vec::with_capacity(512);

        let is_cancelled_now = || {
            cancel_flag
                .as_ref()
                .is_some_and(|f| f.load(Ordering::SeqCst))
                || cancel_rx.as_ref().is_some_and(|rx| rx.try_recv().is_ok())
        };

        loop {
            if is_cancelled_now() {
                let _ = child.as_mut().kill();
                let _ = child.as_mut().wait();
                if absolute_output.exists() {
                    let _ = std::fs::remove_file(absolute_output);
                }
                let msg = "Ripping process cancelled by user.".to_string();
                if let Some(ref sender) = tx {
                    let _ = sender.send(ProgressEvent::Error(msg.clone()));
                }
                return Err(anyhow!(msg));
            }

            let n = match stderr.read(&mut buf) {
                Ok(0) | Err(_) => {
                    if let Ok(Some(_)) = child.as_mut().try_wait() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    continue;
                }
                Ok(n) => n,
            };

            for &b in &buf[..n] {
                if b == b'\r' || b == b'\n' {
                    if line_bytes.is_empty() {
                        continue;
                    }
                    let byte_metrics = parse_ffmpeg_progress_bytes(&line_bytes).and_then(|slice| {
                        slice.time_secs.map(|secs| {
                            let speed_str = slice.speed.unwrap_or("N/A").to_string();
                            let fps_str = extract_kv_field_bytes(&line_bytes, b"fps=")
                                .unwrap_or("N/A")
                                .to_string();
                            (secs, fps_str, speed_str)
                        })
                    });

                    let line = String::from_utf8_lossy(&line_bytes).to_string();
                    line_bytes.clear();

                    if let Some(ref sender) = tx {
                        let _ = sender.send(ProgressEvent::Log(line.clone()));
                    }

                    if line.contains("Error")
                        || line.contains("error")
                        || line.contains("failed")
                        || line.contains("Invalid")
                        || line.contains("invalid")
                    {
                        if last_error_lines.len() >= 5 {
                            last_error_lines.pop_front();
                        }
                        last_error_lines.push_back(line.clone());
                    }

                    if line.contains("Error during demuxing") {
                        demux_error = true;
                    }
                    if line.contains("Output file is empty") {
                        empty_output = true;
                    }
                    if line.contains("Encrypted DVD support unavailable")
                        || line.contains("No css library available")
                    {
                        css_error = true;
                    }

                    if let Some(duration_str) = extract_kv_field(&line, "Duration: ")
                        && let Some(secs) = parse_duration(duration_str.trim_end_matches(','))
                        && secs > 0.0
                    {
                        let is_chapter_slice = attempt_args.start_chapter.is_some()
                            || attempt_args.end_chapter.is_some();
                        if total_seconds.is_none()
                            || total_seconds.unwrap_or(0.0) <= 0.0
                            || (!is_chapter_slice
                                && secs >= 60.0
                                && (total_seconds.unwrap_or(0.0) - secs).abs() > 60.0)
                        {
                            total_seconds = Some(secs);
                        }
                    }

                    let parsed_progress = byte_metrics.or_else(|| {
                        extract_kv_field(&line, "time=").and_then(|time_str| {
                            parse_duration(time_str.trim_start_matches('-')).map(|secs| {
                                (
                                    secs,
                                    extract_kv_field(&line, "fps=").unwrap_or("N/A").to_string(),
                                    extract_kv_field(&line, "speed=")
                                        .unwrap_or("N/A")
                                        .to_string(),
                                )
                            })
                        })
                    });

                    if let Some((secs, fps, speed)) = parsed_progress {
                        last_progress_secs = secs;
                        if let Some(total) = total_seconds
                            && secs >= total
                        {
                            total_seconds = Some(secs + 30.0);
                        }
                        let percent = total_seconds
                            .filter(|&t| t > 0.0)
                            .map(|t| (secs / t * 100.0).clamp(0.0, 99.5))
                            .unwrap_or(0.0);

                        if let Some(ref sender) = tx {
                            let _ = sender.send(ProgressEvent::Progress {
                                percent,
                                fps,
                                speed,
                            });
                        } else {
                            let width = 20;
                            let filled = ((percent / 100.0) * width as f64).round() as usize;
                            println!(
                                "[Daemon Progress] [{}{}] {:.1}% | FPS: {} | Speed: {} | {}",
                                "█".repeat(filled),
                                "░".repeat(width - filled),
                                percent,
                                fps,
                                speed,
                                display_title
                            );
                            std::io::stdout().flush().ok();
                        }
                    }
                } else if line_bytes.len() < 64 * 1024 {
                    line_bytes.push(b);
                }
            }
        }

        if is_cancelled_now() {
            let _ = child.as_mut().kill();
            let _ = child.as_mut().wait();
            if absolute_output.exists() {
                let _ = std::fs::remove_file(absolute_output);
            }
            return Err(crate::domain::entities::error::DvdError::Cancelled.into());
        }

        let status = child
            .as_mut()
            .wait()
            .context("Failed to wait on FFmpeg process")?;
        child.disarm();

        let output_size = std::fs::metadata(absolute_output)
            .map(|m| m.len())
            .unwrap_or(0);
        let err_lines_vec: Vec<String> = last_error_lines.into_iter().collect();
        let outcome = RipEvaluationContext {
            exit_status_success: status.success(),
            exit_code: status.code(),
            output_size,
            last_progress_secs,
            total_seconds,
            demux_error,
            empty_output,
            css_error,
            resolved_title,
            output_path: absolute_output,
            last_error_lines: &err_lines_vec,
            is_batch,
        }
        .evaluate();

        match outcome {
            RipOutcome::Success => {
                emit_rip_success(tx.as_ref(), display_title, absolute_output, is_batch);
                return Ok(());
            }
            RipOutcome::TrailingSectorNotice {
                exit_code,
                output_size_mb,
                ripped_mins,
            } => {
                emit_log(
                    tx.as_ref(),
                    format!(
                        "Notice: Optical drive encountered trailing bad sectors / EOF notice at end of disc ({:?}), but feature was successfully ripped ({:.1} MB, {:.0} mins).",
                        exit_code, output_size_mb, ripped_mins
                    ),
                );
                emit_rip_success(tx.as_ref(), display_title, absolute_output, is_batch);
                return Ok(());
            }
            RipOutcome::FatalError(err_msg) => {
                let is_retryable = !css_error
                    && (demux_error || err_msg.contains("stopped early"))
                    && attempt < max_retries;
                if is_retryable {
                    attempt += 1;
                    continue;
                }
                if let Some(ref sender) = tx {
                    let _ = sender.send(ProgressEvent::Error(err_msg.clone()));
                } else {
                    eprintln!("\n{}", err_msg);
                }
                return Err(anyhow!(err_msg));
            }
        }
    }
}

/// RAII process supervisor ensuring child processes are reliably killed and reaped upon drop or panic.
#[derive(Debug)]
pub struct ChildGuard {
    child: Option<std::process::Child>,
}

impl ChildGuard {
    /// Wraps a spawned child process so it is killed and reaped on drop unless disarmed.
    pub fn new(child: std::process::Child) -> Self {
        Self { child: Some(child) }
    }

    /// Returns the OS process ID of the guarded child, or `None` if already disarmed.
    pub fn id(&self) -> Option<u32> {
        self.child.as_ref().map(|c| c.id())
    }

    /// Disarms the guard after the child has already exited and been waited on.
    pub fn disarm(mut self) {
        self.child.take();
    }
}

impl Deref for ChildGuard {
    type Target = std::process::Child;

    fn deref(&self) -> &Self::Target {
        self.child.as_ref().expect("child active until disarm/drop")
    }
}

impl DerefMut for ChildGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.child.as_mut().expect("child active until disarm/drop")
    }
}

impl AsMut<std::process::Child> for ChildGuard {
    fn as_mut(&mut self) -> &mut std::process::Child {
        self.child.as_mut().expect("child active until disarm/drop")
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            match child.try_wait() {
                Ok(Some(_)) => {} // Already exited
                Ok(None) | Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rip_evaluation_context_outcomes() {
        let out = Path::new("movie.mkv");
        let ok_ctx = RipEvaluationContext {
            exit_status_success: true,
            exit_code: Some(0),
            output_size: 4_000_000_000,
            last_progress_secs: 7200.0,
            total_seconds: Some(7200.0),
            demux_error: false,
            empty_output: false,
            css_error: false,
            resolved_title: 1,
            output_path: out,
            last_error_lines: &[],
            is_batch: false,
        };
        assert_eq!(ok_ctx.evaluate(), RipOutcome::Success);

        let mut trailing = ok_ctx.clone();
        trailing.exit_status_success = false;
        trailing.exit_code = Some(1);
        trailing.demux_error = true;
        assert!(matches!(
            trailing.evaluate(),
            RipOutcome::TrailingSectorNotice { .. }
        ));

        let mut truncated = ok_ctx.clone();
        truncated.last_progress_secs = 3600.0;
        assert!(matches!(truncated.evaluate(), RipOutcome::FatalError(_)));
    }

    #[test]
    fn test_child_guard_disarm_and_run_ffmpeg_failure() {
        #[cfg(target_os = "windows")]
        let cmd = Command::new("powershell")
            .args(["-NoProfile", "-Command", "Exit 0"])
            .spawn();
        #[cfg(not(target_os = "windows"))]
        let cmd = Command::new("true").spawn();

        if let Ok(child) = cmd {
            let mut guard = ChildGuard::new(child);
            assert!(guard.id().is_some());
            assert!(guard.as_mut().wait().unwrap().success());
            guard.disarm();
        }

        let args = Args::default();
        let res = run_ffmpeg_process(
            &args,
            Path::new("Z:\\DefinitelyNonExistent"),
            Path::new("out.mp4"),
            "Test Process",
            None,
            None,
            None,
            None,
            false,
        );
        assert!(res.is_err());
    }

    #[test]
    fn test_rip_evaluation_context_all_failure_and_batch_branches() {
        let out = Path::new("movie.mkv");
        let base = RipEvaluationContext {
            exit_status_success: true,
            exit_code: Some(0),
            output_size: 40_000_000, // 40 MB: valid for batch (>=30MB), small for movie (<50MB)
            last_progress_secs: 1800.0,
            total_seconds: Some(1800.0),
            demux_error: false,
            empty_output: false,
            css_error: false,
            resolved_title: 3,
            output_path: out,
            last_error_lines: &[],
            is_batch: false,
        };

        // 1. CSS encryption error takes precedence
        let css = RipEvaluationContext {
            css_error: true,
            ..base.clone()
        };
        match css.evaluate() {
            RipOutcome::FatalError(msg) => assert!(msg.contains("libdvdcss")),
            other => panic!("Expected CSS FatalError, got {:?}", other),
        }

        // 2. Batch threshold (30 MB) allows TrailingSectorNotice at 40 MB; non-batch (50 MB) rejects it
        let mut batch_trailing = base.clone();
        batch_trailing.exit_status_success = false;
        batch_trailing.exit_code = Some(1);
        batch_trailing.is_batch = true;
        assert!(matches!(
            batch_trailing.evaluate(),
            RipOutcome::TrailingSectorNotice {
                exit_code: Some(1),
                ..
            }
        ));

        let mut movie_small = batch_trailing.clone();
        movie_small.is_batch = false;
        let errs = vec!["IO read error".to_string()];
        movie_small.last_error_lines = &errs;
        match movie_small.evaluate() {
            RipOutcome::FatalError(msg) => {
                assert!(msg.contains("non-zero status code"));
                assert!(msg.contains("IO read error"));
            }
            other => panic!("Expected non-zero FatalError, got {:?}", other),
        }

        // 3. Premature demux error on small file reports early stop message
        let mut demux_early = base.clone();
        demux_early.demux_error = true;
        match demux_early.evaluate() {
            RipOutcome::FatalError(msg) => assert!(msg.contains("stopped early")),
            other => panic!("Expected premature demux FatalError, got {:?}", other),
        }

        // 4. Zero-byte output with exit_status_success=true triggers fallback FatalError
        let zero_out = RipEvaluationContext {
            output_size: 0,
            ..base.clone()
        };
        match zero_out.evaluate() {
            RipOutcome::FatalError(msg) => {
                assert!(msg.contains("did not produce a valid rip"));
            }
            other => panic!("Expected zero-size FatalError, got {:?}", other),
        }

        // 5. Empty output flag triggers FatalError even if output_size > 0
        let empty = RipEvaluationContext {
            empty_output: true,
            ..base
        };
        assert!(matches!(empty.evaluate(), RipOutcome::FatalError(_)));
    }

    #[test]
    fn test_stream_ffmpeg_command_with_progress_success_failure_and_cancel() {
        use crate::domain::ports::testing::TestTempDir;
        use std::sync::Mutex;

        struct RecordingObs {
            progress: Mutex<Vec<(f64, String, String)>>,
            logs: Mutex<Vec<String>>,
        }
        impl ProgressObserver for RecordingObs {
            fn on_progress(&self, percent: f64, fps: &str, speed: &str) {
                self.progress
                    .lock()
                    .unwrap()
                    .push((percent, fps.to_string(), speed.to_string()));
            }
            fn on_log(&self, line: &str) {
                self.logs.lock().unwrap().push(line.to_string());
            }
        }

        let dir = TestTempDir::new("stream_ffmpeg_prog");
        #[cfg(target_os = "windows")]
        let (ok_script, fail_script) = {
            let ok = dir.file("ok_ffmpeg.bat");
            std::fs::write(
                &ok,
                "@echo   Duration: 00:01:40.00, start: 0.0 1>&2\r\n@echo [info] encoding started 1>&2\r\n@echo frame= 100 fps= 50.0 time=00:00:50.00 speed=2.0x 1>&2\r\n@exit /b 0\r\n",
            )
            .unwrap();
            let fail = dir.file("fail_ffmpeg.bat");
            std::fs::write(&fail, "@echo Error: bad codec 1>&2\r\n@exit /b 1\r\n").unwrap();
            (ok, fail)
        };
        #[cfg(not(target_os = "windows"))]
        let (ok_script, fail_script) = {
            use std::os::unix::fs::PermissionsExt;
            let ok = dir.file("ok_ffmpeg.sh");
            std::fs::write(
                &ok,
                "#!/bin/sh\necho '  Duration: 00:01:40.00, start: 0.0' >&2\necho '[info] encoding started' >&2\necho 'frame= 100 fps= 50.0 time=00:00:50.00 speed=2.0x' >&2\nexit 0\n",
            )
            .unwrap();
            std::fs::set_permissions(&ok, std::fs::Permissions::from_mode(0o755)).unwrap();
            let fail = dir.file("fail_ffmpeg.sh");
            std::fs::write(&fail, "#!/bin/sh\necho 'Error: bad codec' >&2\nexit 1\n").unwrap();
            std::fs::set_permissions(&fail, std::fs::Permissions::from_mode(0o755)).unwrap();
            (ok, fail)
        };

        // 1. Success path maps 50% of 100s into progress_range (50.0, 100.0) -> 75.0%
        let out_file = dir.file("out.mkv");
        std::fs::write(&out_file, b"stale partial").unwrap();
        let obs = RecordingObs {
            progress: Mutex::new(Vec::new()),
            logs: Mutex::new(Vec::new()),
        };
        let res = stream_ffmpeg_command_with_progress(
            Command::new(&ok_script),
            "stub-ffmpeg",
            &out_file,
            None,
            (50.0, 100.0),
            Some("[Stage 2]"),
            Some(&obs),
            None,
        );
        assert!(res.is_ok());
        assert!(!out_file.exists()); // stale file removed before spawn
        let prog = obs.progress.lock().unwrap();
        assert_eq!(prog.len(), 1);
        assert!((prog[0].0 - 75.0).abs() < 0.01);
        assert_eq!(prog[0].1, "50.0");
        assert_eq!(prog[0].2, "[Stage 2] 2.0x");
        assert!(
            obs.logs
                .lock()
                .unwrap()
                .iter()
                .any(|l| l.contains("[info]"))
        );

        // 2. Non-zero exit removes partial file and returns Err
        let err = stream_ffmpeg_command_with_progress(
            Command::new(&fail_script),
            "stub-ffmpeg",
            &out_file,
            Some(100.0),
            (0.0, 100.0),
            None,
            Some(&obs),
            None,
        )
        .unwrap_err();
        assert!(err.to_string().contains("non-zero code"));

        // 3. Pre-set cancel_flag cancels promptly
        let cancel = Arc::new(AtomicBool::new(true));
        let cancel_err = stream_ffmpeg_command_with_progress(
            Command::new(&ok_script),
            "stub-ffmpeg",
            &out_file,
            Some(100.0),
            (0.0, 100.0),
            None,
            None,
            Some(cancel),
        )
        .unwrap_err();
        assert!(cancel_err.to_string().contains("cancelled"));
    }
}
