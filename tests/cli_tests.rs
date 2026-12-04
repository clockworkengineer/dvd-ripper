use std::process::{Command, Output};

const MAIN_BIN: &str = env!("CARGO_BIN_EXE_dvd-ripper");
const INSTALLER_BIN: &str = env!("CARGO_BIN_EXE_dvd-ripper-installer");

fn run_bin(bin: &str, args: &[&str]) -> Output {
    Command::new(bin)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("Failed to execute '{}': {}", bin, e))
}

fn assert_cli_fails_gracefully(args: &[&str]) {
    let output = run_bin(MAIN_BIN, args);
    assert!(
        !output.status.success(),
        "Expected failure for args {:?}",
        args
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        combined.contains("does not exist") || combined.contains("Error"),
        "Unexpected error output for {:?}: {}",
        args,
        combined
    );
}

#[test]
fn test_cli_help_flag() {
    let output = run_bin(MAIN_BIN, &["--help"]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    for expected in [
        "Usage:",
        "--cli",
        "--daemon",
        "--transcode",
        "--mkv",
        "--iso",
        "--tv",
    ] {
        assert!(
            stdout.contains(expected),
            "Missing '{}' in --help",
            expected
        );
    }
}

#[test]
fn test_cli_version_flag() {
    let output = run_bin(MAIN_BIN, &["--version"]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("dvd-ripper"));
    assert!(stdout.contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn test_installer_help_flag() {
    let output = run_bin(INSTALLER_BIN, &["--help"]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    for expected in [
        "Cross-Platform Installer for DVD Ripper",
        "--user",
        "--system",
        "--service",
        "--uninstall",
    ] {
        assert!(
            stdout.contains(expected),
            "Missing '{}' in installer --help",
            expected
        );
    }
}

#[test]
fn test_installer_version_flag() {
    let output = run_bin(INSTALLER_BIN, &["--version"]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("dvd-ripper-installer"));
    assert!(stdout.contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn test_cli_nonexistent_drive_modes_fail_gracefully() {
    for args in [
        &["--cli", "Z:\\DefinitelyNonExistentDrive\\NoDisc"][..],
        &["--cli", "--iso", "Z:\\NonExistentDrive"][..],
        &["--cli", "--tv", "--auto-boxset", "Z:\\NonExistentDrive"][..],
        &["--cli", "--check-protection", "Z:\\NonExistentDrive"][..],
        &["--cli", "--benchmark", "Z:\\NonExistentDrive"][..],
    ] {
        assert_cli_fails_gracefully(args);
    }
}
