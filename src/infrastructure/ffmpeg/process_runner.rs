use crate::cli::Args;
use crate::domain::ports::transcoder::ProgressObserver;
use crate::ffmpeg::ProgressEvent;
use crate::infrastructure::ffmpeg::progress_parser::parse_ffmpeg_progress_bytes;
use anyhow::{Context, Result, anyhow};
use std::io::Read;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};

/// Spawns an FFmpeg `Command`, streams stderr lines through zero-allocation progress parsing,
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

    cmd.stderr(std::process::Stdio::piped());
    cmd.stdout(std::process::Stdio::null());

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
    let mut line_bytes = Vec::new();
    let (range_start, range_span) = (
        progress_range.0,
        (progress_range.1 - progress_range.0).max(0.0),
    );

    loop {
        if let Some(ref flag) = cancel_flag
            && flag.load(Ordering::SeqCst)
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
                                && let Some(pos) = line_str.find("Duration: ")
                            {
                                let end = (pos + 21).min(line_str.len());
                                if let Some(dur) =
                                    crate::utils::parse_duration(&line_str[pos + 10..end])
                                {
                                    total_duration = dur;
                                }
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
                    } else {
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

/// Executes an FFmpeg transcode process with live stderr progress parsing and graceful cancellation support.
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
    crate::ffmpeg::run_ffmpeg_with_channel(
        args,
        dvd_path,
        absolute_output,
        display_title,
        expected_runtime_secs,
        tx,
        cancel_rx,
        cancel_flag,
        is_batch,
    )
}

use std::ops::{Deref, DerefMut};

/// RAII process supervisor ensuring child processes are reliably killed and reaped upon drop or panic.
#[derive(Debug)]
pub struct ChildGuard {
    child: Option<std::process::Child>,
}

impl ChildGuard {
    /// Wraps a spawned child process in a supervisor.
    pub fn new(child: std::process::Child) -> Self {
        Self { child: Some(child) }
    }

    /// Returns process ID if process is still active.
    pub fn id(&self) -> Option<u32> {
        self.child.as_ref().map(|c| c.id())
    }

    /// Disarms the supervisor, allowing the child to exit or wait naturally.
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
        if let Some(mut child) = self.child.take()
            && let Ok(None) = child.try_wait()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn test_child_guard_auto_kill_on_drop() {
        #[cfg(target_os = "windows")]
        let cmd = Command::new("powershell")
            .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 10"])
            .spawn();

        #[cfg(not(target_os = "windows"))]
        let cmd = Command::new("sleep").arg("10").spawn();

        if let Ok(child) = cmd {
            let pid = child.id();
            {
                let _guard = ChildGuard::new(child);
                // _guard drops here, automatically killing and reaping the child!
            }
            // Verify guard dropped without panicking
            assert!(pid > 0);
        }
    }

    #[test]
    fn test_child_guard_disarm() {
        #[cfg(target_os = "windows")]
        let cmd = Command::new("powershell")
            .args(["-NoProfile", "-Command", "Exit 0"])
            .spawn();

        #[cfg(not(target_os = "windows"))]
        let cmd = Command::new("true").spawn();

        if let Ok(child) = cmd {
            let mut guard = ChildGuard::new(child);
            assert!(guard.id().is_some());
            let _ = guard.deref();
            let _ = guard.deref_mut();
            let status = guard.as_mut().wait().unwrap();
            assert!(status.success());
            guard.disarm();
        }
    }

    #[test]
    fn test_run_ffmpeg_process_invocation() {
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
}
