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

/// Checks whether an executable command exists in the system `PATH`.
pub fn command_exists(cmd: &str) -> bool {
    if let Ok(path_var) = std::env::var("PATH") {
        for path in std::env::split_paths(&path_var) {
            if path.join(cmd).is_file() {
                return true;
            }
            #[cfg(windows)]
            {
                if let Ok(pathext) = std::env::var("PATHEXT") {
                    for ext in pathext.split(';') {
                        if path.join(format!("{}{}", cmd, ext)).is_file() {
                            return true;
                        }
                    }
                } else if path.join(format!("{}.exe", cmd)).is_file() {
                    return true;
                }
            }
        }
    }

    #[cfg(windows)]
    let probe = ("where", cmd);
    #[cfg(not(windows))]
    let probe = ("which", cmd);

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
