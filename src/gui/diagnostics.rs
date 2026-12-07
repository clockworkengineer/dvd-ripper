//! Typed UI status severity, active operation tracking, and plain-language error diagnostics.
//! Follows Jakob Nielsen's Heuristics #1 (Visibility of System Status) and
//! #9 (Help Users Recognize, Diagnose, and Recover from Errors).

/// Semantic severity of the current GUI status message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusSeverity {
    /// Application is idle with no notable status alert.
    #[default]
    Idle,
    /// Informational status update (e.g. disc detected, job queued).
    Info,
    /// An asynchronous scan, probe, benchmark, preview, or rip is running.
    Busy,
    /// Last operation completed successfully.
    Success,
    /// Non-fatal cautionary message (e.g. cancelled, missing optional file, auto-switched engine).
    Warning,
    /// Last operation failed and requires user attention or recovery.
    Error,
}

/// Identifies which asynchronous background operation is currently running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveOperation {
    /// Scanning optical drive hardware, disc format, and volume metadata.
    ScanningDrive,
    /// Querying online metadata providers (OMDb / IMDb / TMDB / TVMaze).
    SearchingMetadata,
    /// Probing disc titles and clustering TV series episodes.
    ScanningTvEpisodes,
    /// Running binary-search SSIM/PSNR quality probes for Auto-CRF.
    ProbingAutoCrf,
    /// Measuring 10-second sequential optical drive read throughput.
    RunningBenchmark,
    /// Encoding a 10-second preview sample clip with active filters.
    GeneratingPreview,
    /// Actively extracting, transcoding, or dumping optical disc media.
    Ripping,
}

impl ActiveOperation {
    /// Returns a concise human-readable label for the telemetry spinner and progress bar.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ScanningDrive => "Scanning optical drive...",
            Self::SearchingMetadata => "Searching title metadata...",
            Self::ScanningTvEpisodes => "Scanning disc for TV episodes...",
            Self::ProbingAutoCrf => "Probing optimal quality (Auto-CRF)...",
            Self::RunningBenchmark => "Running 10s drive read benchmark...",
            Self::GeneratingPreview => "Generating 10s preview sample...",
            Self::Ripping => "Ripping optical disc...",
        }
    }
}

/// One-click corrective action surfaced inside the inline Error Recovery Banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryAction {
    /// Switches the selected ripping engine to `auto` so format-aware fallback engages.
    SwitchEngineToAuto,
    /// Opens the OS folder picker to choose a destination volume with more free space.
    BrowseOutputDir,
    /// Navigates to the Settings tab to configure external engine paths or safeguards.
    OpenSettings,
    /// Opens the collapsible console log drawer to inspect detailed backend output.
    OpenLogs,
    /// Re-scans the selected optical drive for inserted media.
    RetryScan,
}

impl RecoveryAction {
    /// Returns the concise action button label displayed in the recovery banner.
    #[must_use]
    pub const fn button_label(self) -> &'static str {
        match self {
            Self::SwitchEngineToAuto => "✨ Switch Engine to Auto",
            Self::BrowseOutputDir => "📂 Choose Another Folder",
            Self::OpenSettings => "⚙️ Open Settings",
            Self::OpenLogs => "📋 View Console Logs",
            Self::RetryScan => "🔍 Re-Scan Drive",
        }
    }
}

/// Structured, plain-language error report with constructive recovery guidance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserFacingError {
    /// Short, plain-language headline describing what went wrong.
    pub title: String,
    /// Plain-English explanation without raw exit codes or internal stack jargon.
    pub explanation: String,
    /// Constructive next step(s) to resolve the problem.
    pub suggestion: String,
    /// Original technical diagnostic message (shown only when expanded).
    pub technical_detail: String,
    /// Optional one-click recovery action button.
    pub recovery_action: Option<RecoveryAction>,
}

/// Translates a raw backend/engine error string into a structured [`UserFacingError`].
#[must_use]
pub fn translate_error_message(raw: &str) -> UserFacingError {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();

    // 1. Copy protection (CSS / AACS / BD+)
    if lower.contains("libdvdcss")
        || lower.contains("aacs")
        || lower.contains("bd+")
        || lower.contains("encrypted")
        || lower.contains("css support")
    {
        return UserFacingError {
            title: "Encrypted Disc Requires Decryption Support".to_string(),
            explanation: "This commercial disc uses copy protection that the currently selected engine cannot decrypt directly.".to_string(),
            suggestion: "Switch the transcoder to Auto or MakeMKV (with MakeMKV installed), or install libdvdcss for DVD decryption.".to_string(),
            technical_detail: trimmed.to_string(),
            recovery_action: Some(RecoveryAction::SwitchEngineToAuto),
        };
    }

    // 2. Disk space safeguard
    if lower.contains("disk space")
        || lower.contains("minimum threshold")
        || lower.contains("no space left")
    {
        return UserFacingError {
            title: "Not Enough Free Disk Space".to_string(),
            explanation: "The destination drive does not have enough free storage to safely hold the ripped media.".to_string(),
            suggestion: "Pick a different destination folder on a drive with more free space, or adjust the minimum free-space guard in Settings.".to_string(),
            technical_detail: trimmed.to_string(),
            recovery_action: Some(RecoveryAction::BrowseOutputDir),
        };
    }

    // 3. Missing external binary / executable not installed
    if lower.contains("failed to spawn")
        || lower.contains("is ffmpeg installed")
        || lower.contains("makemkvcon")
            && (lower.contains("not found")
                || lower.contains("no such file")
                || lower.contains("program not found"))
        || lower.contains("handbrakecli")
            && (lower.contains("not found")
                || lower.contains("no such file")
                || lower.contains("program not found"))
        || lower.contains("executable not found")
        || lower.contains("cannot find the file specified")
    {
        return UserFacingError {
            title: "Required Ripping Tool Not Found".to_string(),
            explanation: "An external media tool (FFmpeg, MakeMKV, or HandBrakeCLI) could not be launched from the configured path.".to_string(),
            suggestion: "Open Settings to verify your engine paths or browse directly to the installed executable.".to_string(),
            technical_detail: trimmed.to_string(),
            recovery_action: Some(RecoveryAction::OpenSettings),
        };
    }

    // 4. Drive or disc path missing / no disc detected
    if lower.contains("does not exist")
        || lower.contains("drive not found")
        || lower.contains("no optical disc")
        || lower.contains("failed to open optical drive")
    {
        return UserFacingError {
            title: "Optical Drive or Disc Not Accessible".to_string(),
            explanation: "The selected drive path could not be opened or does not currently contain a readable disc.".to_string(),
            suggestion: "Check that the disc is fully inserted and spun up, verify the drive letter, and click Re-Scan Drive.".to_string(),
            technical_detail: trimmed.to_string(),
            recovery_action: Some(RecoveryAction::RetryScan),
        };
    }

    // 5. Scratched disc / bad sectors / premature truncation / playlist trap
    if lower.contains("stopped early")
        || lower.contains("bad sector")
        || lower.contains("demux read error")
        || lower.contains("copy-protection")
    {
        return UserFacingError {
            title: "Disc Read Interrupted (Possible Scratch or Copy Protection)".to_string(),
            explanation: "Reading stopped before the end of the title, which usually happens on scratched discs or discs with fake-playlist protection.".to_string(),
            suggestion: "Clean the disc surface, try switching the engine to Auto or MakeMKV, or manually pick an alternate Title # in Advanced Mode.".to_string(),
            technical_detail: trimmed.to_string(),
            recovery_action: Some(RecoveryAction::SwitchEngineToAuto),
        };
    }

    // 6. No TV episodes detected
    if lower.contains("no valid tv episode") || lower.contains("no episodic") {
        return UserFacingError {
            title: "No TV Episode Tracks Found".to_string(),
            explanation: "No titles matching typical episode durations were detected on this disc.".to_string(),
            suggestion: "Click 'Scan Disc for Episodes' again after the disc finishes spinning up, or switch to the Rip Disc tab to extract a specific Title #.".to_string(),
            technical_detail: trimmed.to_string(),
            recovery_action: Some(RecoveryAction::RetryScan),
        };
    }

    // 7. Generic fallback with console log recovery
    UserFacingError {
        title: "Operation Could Not Be Completed".to_string(),
        explanation: "The media engine reported a failure before finishing this task.".to_string(),
        suggestion: "Open the Console Logs below to review the full engine output, or try switching the engine to Auto.".to_string(),
        technical_detail: trimmed.to_string(),
        recovery_action: Some(RecoveryAction::OpenLogs),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_translate_error_message_all_categories() {
        let css = translate_error_message(
            "FFmpeg cannot rip this encrypted DVD because CSS support is unavailable. Install libdvdcss.",
        );
        assert!(css.title.contains("Encrypted Disc"));
        assert_eq!(
            css.recovery_action,
            Some(RecoveryAction::SwitchEngineToAuto)
        );

        let disk = translate_error_message(
            "Disk Space Guard Safeguard Triggered: Only 2.0 GB free, minimum threshold is 10 GB.",
        );
        assert!(disk.title.contains("Disk Space"));
        assert_eq!(disk.recovery_action, Some(RecoveryAction::BrowseOutputDir));

        let bin = translate_error_message(
            "Failed to spawn FFmpeg process ('ffmpeg'). Is FFmpeg installed?",
        );
        assert!(bin.title.contains("Tool Not Found"));
        assert_eq!(bin.recovery_action, Some(RecoveryAction::OpenSettings));

        let drive = translate_error_message("Error: DVD path does not exist (Z:\\)");
        assert!(drive.title.contains("Not Accessible"));
        assert_eq!(drive.recovery_action, Some(RecoveryAction::RetryScan));

        let bad_sec = translate_error_message(
            "DVD Title #1 stopped early at 22.0% due to copy-protection bad sectors.",
        );
        assert!(bad_sec.title.contains("Interrupted"));
        assert_eq!(
            bad_sec.recovery_action,
            Some(RecoveryAction::SwitchEngineToAuto)
        );

        let no_tv = translate_error_message("No valid TV episode titles found on DVD disc.");
        assert!(no_tv.title.contains("TV Episode"));
        assert_eq!(no_tv.recovery_action, Some(RecoveryAction::RetryScan));

        let generic = translate_error_message("FFmpeg exited with non-zero status code: Some(1)");
        assert!(generic.title.contains("Could Not Be Completed"));
        assert_eq!(generic.recovery_action, Some(RecoveryAction::OpenLogs));
        assert_eq!(
            generic.technical_detail,
            "FFmpeg exited with non-zero status code: Some(1)"
        );
    }

    #[test]
    fn test_active_operation_and_recovery_labels_non_empty() {
        for op in [
            ActiveOperation::ScanningDrive,
            ActiveOperation::SearchingMetadata,
            ActiveOperation::ScanningTvEpisodes,
            ActiveOperation::ProbingAutoCrf,
            ActiveOperation::RunningBenchmark,
            ActiveOperation::GeneratingPreview,
            ActiveOperation::Ripping,
        ] {
            assert!(!op.label().is_empty());
        }
        for act in [
            RecoveryAction::SwitchEngineToAuto,
            RecoveryAction::BrowseOutputDir,
            RecoveryAction::OpenSettings,
            RecoveryAction::OpenLogs,
            RecoveryAction::RetryScan,
        ] {
            assert!(!act.button_label().is_empty());
        }
    }
}
