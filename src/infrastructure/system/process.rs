//! Shared subprocess execution, timeout supervision, argument sanitization, and PATH lookup helpers.

use anyhow::{Context, Result, anyhow};
use std::io::Read;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// Default maximum stdout/stderr capture size for [`run_command_with_timeout`] (4 MiB).
pub const DEFAULT_MAX_CMD_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

/// Captured exit status and size-bounded stdout/stderr output from [`run_command_with_timeout`].
#[derive(Debug, Clone)]
pub struct BoundedCommandOutput {
    /// Exit status returned by the child process.
    pub status: ExitStatus,
    /// Captured standard output bytes (truncated at `max_output_bytes`).
    pub stdout: Vec<u8>,
    /// Captured standard error bytes (truncated at `max_output_bytes`).
    pub stderr: Vec<u8>,
}

fn read_pipe_capped<R: Read>(mut reader: R, max_bytes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() < max_bytes {
                    let remaining = max_bytes - out.len();
                    let take = n.min(remaining);
                    out.extend_from_slice(&chunk[..take]);
                }
                // Continue draining the pipe even after cap so the child never blocks on a full pipe.
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    out
}

/// Runs `cmd` with `stdin(Stdio::null())`, bounded stdout/stderr capture, and a hard wall-clock
/// `timeout`. If the child does not exit before `timeout`, it is forcefully killed and reaped.
pub fn run_command_with_timeout(
    mut cmd: Command,
    timeout: Duration,
    max_output_bytes: usize,
) -> Result<BoundedCommandOutput> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().context("Failed to spawn subprocess")?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let stdout_handle = std::thread::spawn(move || {
        stdout
            .map(|s| read_pipe_capped(s, max_output_bytes))
            .unwrap_or_default()
    });
    let stderr_handle = std::thread::spawn(move || {
        stderr
            .map(|s| read_pipe_capped(s, max_output_bytes))
            .unwrap_or_default()
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_handle.join();
                    let _ = stderr_handle.join();
                    return Err(anyhow!(
                        "Subprocess timed out after {}s and was terminated",
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_handle.join();
                let _ = stderr_handle.join();
                return Err(anyhow!("Failed waiting on subprocess: {}", e));
            }
        }
    };

    let stdout_bytes = stdout_handle.join().unwrap_or_default();
    let stderr_bytes = stderr_handle.join().unwrap_or_default();

    Ok(BoundedCommandOutput {
        status,
        stdout: stdout_bytes,
        stderr: stderr_bytes,
    })
}

/// Configures a `Command` to run silently without popping up a console window on Windows.
pub fn configure_silent_command(cmd: &mut Command) -> &mut Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| (m.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Checks whether an executable command exists in the system `PATH`.
pub fn command_exists(cmd: &str) -> bool {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return false;
    }
    let direct = Path::new(trimmed);
    if direct.components().count() > 1 && is_executable_file(direct) {
        return true;
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for path in std::env::split_paths(&path_var) {
            if is_executable_file(&path.join(trimmed)) {
                return true;
            }
            #[cfg(windows)]
            {
                if let Ok(pathext) = std::env::var("PATHEXT") {
                    for ext in pathext.split(';') {
                        if !ext.is_empty() && path.join(format!("{}{}", trimmed, ext)).is_file() {
                            return true;
                        }
                    }
                } else if path.join(format!("{}.exe", trimmed)).is_file() {
                    return true;
                }
            }
        }
    }

    #[cfg(windows)]
    let probe = ("where", trimmed);
    #[cfg(not(windows))]
    let probe = ("which", trimmed);

    let mut command = Command::new(probe.0);
    configure_silent_command(&mut command);
    command.arg(probe.1);
    run_command_with_timeout(command, Duration::from_secs(5), 64 * 1024)
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Sanitizes a file path or input argument to prevent CLI option injection (e.g. paths starting with `-`).
#[must_use]
pub fn sanitize_cli_path_arg(path_str: &str) -> String {
    let trimmed = path_str.trim();
    if trimmed.starts_with('-') {
        format!("./{}", trimmed)
    } else {
        trimmed.to_string()
    }
}

/// Validates a local media/device path passed to FFmpeg or HandBrake, blocking control/NUL bytes
/// and dangerous FFmpeg network/protocol wrappers (`http:`, `concat:`, `pipe:`, `crypto:`, `subfile:`)
/// while permitting Windows drive prefixes (`D:\`, `\\.\D:`) and neutralizing leading `-` flags.
pub fn validate_local_media_input_path(path: &Path) -> Result<String> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("Media input path cannot be empty"));
    }
    if trimmed.chars().any(|c| c.is_control() || c == '\0') {
        return Err(anyhow!(
            "Media input path contains forbidden control or NUL characters"
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    const BLOCKED_PROTOCOLS: &[&str] = &[
        "http://", "https://", "ftp://", "pipe:", "concat:", "crypto:", "subfile:", "tcp://",
        "udp://", "rtmp://", "rtsp://", "file://", "data:",
    ];
    if BLOCKED_PROTOCOLS.iter().any(|p| lower.starts_with(p)) {
        return Err(anyhow!(
            "Media input path uses a disallowed FFmpeg protocol prefix"
        ));
    }
    Ok(sanitize_cli_path_arg(trimmed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_cli_path_arg_prefixes_leading_dash() {
        assert_eq!(sanitize_cli_path_arg("-evil.mkv"), "./-evil.mkv");
        assert_eq!(sanitize_cli_path_arg("  --flag  "), "./--flag");
        assert_eq!(sanitize_cli_path_arg("normal.mkv"), "normal.mkv");
    }

    #[test]
    fn test_validate_local_media_input_path_blocks_protocols_and_control_chars() {
        assert_eq!(
            validate_local_media_input_path(Path::new("D:\\VIDEO_TS")).unwrap(),
            "D:\\VIDEO_TS"
        );
        assert_eq!(
            validate_local_media_input_path(Path::new("-leading.iso")).unwrap(),
            "./-leading.iso"
        );
        assert!(validate_local_media_input_path(Path::new("http://169.254.169.254/")).is_err());
        assert!(validate_local_media_input_path(Path::new("concat:a.vob|b.vob")).is_err());
        assert!(validate_local_media_input_path(Path::new("pipe:0")).is_err());
        assert!(validate_local_media_input_path(Path::new("movie\n.mkv")).is_err());
    }

    #[test]
    fn test_command_exists_empty_and_nonexistent() {
        assert!(!command_exists(""));
        assert!(!command_exists("   "));
        assert!(!command_exists(
            "definitely_nonexistent_executable_dvd_ripper_9999"
        ));
    }

    #[test]
    fn test_read_pipe_capped_truncates_output() {
        let payload = vec![b'A'; 10_000];
        let captured = read_pipe_capped(&payload[..], 128);
        assert_eq!(captured.len(), 128);
        assert!(captured.iter().all(|&b| b == b'A'));
    }

    #[test]
    fn test_run_command_with_timeout_kills_hung_process() {
        #[cfg(windows)]
        let mut cmd = {
            let mut c = Command::new("cmd");
            configure_silent_command(&mut c);
            c.args(["/C", "ping -n 6 127.0.0.1 >nul"]);
            c
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut c = Command::new("sleep");
            c.arg("5");
            c
        };
        let _ = &mut cmd;
        let err = run_command_with_timeout(cmd, Duration::from_millis(120), 1024).unwrap_err();
        assert!(err.to_string().contains("timed out"));
    }
}
