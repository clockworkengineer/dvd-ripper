//! Shared external binary discovery and availability probing for optical ripping engines.
//!
//! Eliminates duplicated PATH probing and OS standard installation directory lookups
//! across `HandBrakeTranscoder`, `MakeMkvTranscoder`, and other external CLI adapters.

use std::path::Path;
use std::process::Command;

/// Declarative specification for locating and probing an external CLI executable.
#[derive(Debug, Clone, Copy)]
pub struct ExternalBinarySpec<'a> {
    /// Default names/aliases that trigger PATH + standard install folder discovery (case-insensitive).
    pub default_aliases: &'a [&'a str],
    /// Relative subpaths under Windows `ProgramFiles` and `ProgramFiles(x86)`.
    pub windows_subpaths: &'a [&'a str],
    /// Absolute candidate paths on macOS.
    pub macos_paths: &'a [&'a str],
    /// Absolute candidate paths on Linux / other Unix systems.
    pub unix_paths: &'a [&'a str],
    /// Arguments passed when probing executable liveness (e.g. `["--version"]` or `["-r", "info"]`).
    pub probe_args: &'a [&'a str],
    /// Additional non-zero exit codes treated as a healthy binary response (e.g. MakeMKV returns `1` on bare `info`).
    pub accepted_exit_codes: &'a [i32],
}

impl<'a> ExternalBinarySpec<'a> {
    /// Probes whether the binary at `path` can be executed and exits with an accepted status code.
    pub fn check_binary(&self, path: &str) -> bool {
        let mut cmd = Command::new(path);
        crate::infrastructure::system::configure_silent_command(&mut cmd);
        cmd.args(self.probe_args);
        crate::infrastructure::system::run_command_with_timeout(
            cmd,
            std::time::Duration::from_secs(5),
            64 * 1024,
        )
        .map(|out| {
            out.status.success()
                || out
                    .status
                    .code()
                    .is_some_and(|code| self.accepted_exit_codes.contains(&code))
        })
        .unwrap_or(false)
    }

    /// Searches OS-standard installation directories for an existing executable file.
    pub fn find_installed(&self) -> Option<String> {
        let mut candidates = Vec::new();

        #[cfg(target_os = "windows")]
        {
            let mut roots = Vec::new();
            if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
                roots.push(pf86);
            }
            if let Ok(pf) = std::env::var("ProgramFiles") {
                roots.push(pf);
            }
            roots.push(r"C:\Program Files (x86)".to_string());
            roots.push(r"C:\Program Files".to_string());

            for root in roots {
                for sub in self.windows_subpaths {
                    candidates.push(format!(r"{}\{}", root, sub));
                }
            }
        }

        #[cfg(target_os = "macos")]
        {
            for p in self.macos_paths {
                candidates.push((*p).to_string());
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            for p in self.unix_paths {
                candidates.push((*p).to_string());
            }
        }

        candidates
            .into_iter()
            .find(|candidate| Path::new(candidate).is_file())
    }

    /// Resolves a user-configured binary path and reports whether it was already verified executable.
    fn resolve_with_verified(&self, configured_path: &str) -> (String, bool) {
        let trimmed = configured_path.trim();
        let is_default_alias = trimmed.is_empty()
            || self
                .default_aliases
                .iter()
                .any(|alias| trimmed.eq_ignore_ascii_case(alias));

        if is_default_alias {
            if !trimmed.is_empty() && self.check_binary(trimmed) {
                return (trimmed.to_string(), true);
            }
            if let Some(found) = self.find_installed() {
                return (found, false);
            }
            return (trimmed.to_string(), false);
        }

        let p = Path::new(trimmed);
        if p.is_file() {
            return (trimmed.to_string(), false);
        }
        if self.check_binary(trimmed) {
            return (trimmed.to_string(), true);
        }

        (trimmed.to_string(), false)
    }

    /// Resolves a user-configured binary path, auto-discovering standard install locations for default aliases.
    pub fn resolve_path(&self, configured_path: &str) -> String {
        self.resolve_with_verified(configured_path).0
    }

    /// Returns true if the resolved executable is installed and responds to the probe command.
    pub fn is_available(&self, configured_path: &str) -> bool {
        let (resolved, already_verified) = self.resolve_with_verified(configured_path);
        if already_verified {
            return true;
        }
        !resolved.is_empty() && self.check_binary(&resolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_external_binary_spec_nonexistent_returns_unavailable() {
        let spec = ExternalBinarySpec {
            default_aliases: &["definitely_nonexistent_cli_xyz"],
            windows_subpaths: &[r"NonExistentApp\tool.exe"],
            macos_paths: &["/Applications/NonExistentTool"],
            unix_paths: &["/usr/bin/definitely_nonexistent_cli_xyz"],
            probe_args: &["--version"],
            accepted_exit_codes: &[],
        };
        assert!(!spec.is_available("definitely_nonexistent_cli_xyz"));
        assert_eq!(
            spec.resolve_path("  custom_bin_xyz  "),
            "custom_bin_xyz".to_string()
        );
    }

    #[test]
    fn test_external_binary_spec_existing_file_and_exit_code_acceptance() {
        use crate::domain::ports::testing::TestTempDir;

        let dir = TestTempDir::new("bin_resolver");
        let fake_exe = dir.path().join("my_tool.exe");
        std::fs::write(&fake_exe, b"stub").unwrap();
        let fake_str = fake_exe.to_string_lossy().to_string();

        let spec = ExternalBinarySpec {
            default_aliases: &["definitely_nonexistent_cli_xyz"],
            windows_subpaths: &[r"NonExistentApp\tool.exe"],
            macos_paths: &["/Applications/NonExistentTool"],
            unix_paths: &["/usr/bin/definitely_nonexistent_cli_xyz"],
            probe_args: &["--version"],
            accepted_exit_codes: &[],
        };
        assert_eq!(spec.resolve_path(&format!("  {}  ", fake_str)), fake_str);
        assert_eq!(spec.resolve_path("   "), "");

        #[cfg(target_os = "windows")]
        {
            let accept_exit_1 = ExternalBinarySpec {
                default_aliases: &["cmd"],
                windows_subpaths: &[],
                macos_paths: &[],
                unix_paths: &[],
                probe_args: &["/C", "exit", "1"],
                accepted_exit_codes: &[1],
            };
            assert!(accept_exit_1.check_binary("cmd"));

            let reject_exit_1 = ExternalBinarySpec {
                accepted_exit_codes: &[],
                ..accept_exit_1
            };
            assert!(!reject_exit_1.check_binary("cmd"));
        }
    }
}
