//! Shared subprocess execution and PATH lookup helpers.

use std::process::Command;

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

fn is_executable_file(path: &std::path::Path) -> bool {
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
    let direct = std::path::Path::new(trimmed);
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
    command
        .arg(probe.1)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Sanitizes a file path or input argument to prevent CLI option injection (e.g. paths starting with `-`).
pub fn sanitize_cli_path_arg(path_str: &str) -> String {
    let trimmed = path_str.trim();
    if trimmed.starts_with('-') {
        format!("./{}", trimmed)
    } else {
        trimmed.to_string()
    }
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
    fn test_command_exists_empty_and_nonexistent() {
        assert!(!command_exists(""));
        assert!(!command_exists("   "));
        assert!(!command_exists(
            "definitely_nonexistent_executable_dvd_ripper_9999"
        ));
    }
}
