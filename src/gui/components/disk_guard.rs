//! Proactive disk space monitoring and pre-flight validation guards.
//! Follows Jakob Nielsen's Heuristic #5 (Error Prevention) and #9 (Help Users Recognize and Recover from Errors).

use eframe::egui;
use std::path::Path;

/// Probes free disk space in gigabytes for `out_dir` (or its existing parent).
pub fn probe_free_disk_space_gb(out_dir: &str) -> Option<f64> {
    let p = Path::new(out_dir);
    let target = if p.exists() {
        p
    } else {
        p.parent().unwrap_or(Path::new("."))
    };

    crate::infrastructure::storage::disk_guard::get_free_disk_space_bytes(target)
        .ok()
        .map(|free_bytes| free_bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

/// Renders a free disk space gauge from a pre-probed gigabyte value, returning `true` if the user
/// clicks the inline `"📂 Change Folder"` recovery action when free space is critically low.
pub fn render_disk_space_gauge_with_action(
    ui: &mut egui::Ui,
    free_gb: Option<f64>,
    required_gb: u64,
) -> bool {
    let mut change_folder_clicked = false;
    if let Some(gb) = free_gb {
        let is_critical = gb < (required_gb as f64).max(5.0);
        let (color, icon) = if is_critical {
            (super::super::theme::DANGER_COLOR, "⚠️")
        } else if gb < (required_gb as f64 * 2.0).max(15.0) {
            (super::super::theme::WARNING_COLOR, "ℹ️")
        } else {
            (super::super::theme::SUCCESS_COLOR, "💾")
        };

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{} Free Disk Space: {:.1} GB ({} GB estimated needed)",
                    icon, gb, required_gb
                ))
                .small()
                .color(color),
            );
            if is_critical
                && ui
                    .small_button("📂 Change Folder")
                    .on_hover_text("Choose another destination volume with more free space")
                    .clicked()
            {
                change_folder_clicked = true;
            }
        });
    }
    change_folder_clicked
}

/// Renders a free disk space gauge from a pre-probed gigabyte value (avoiding per-frame disk I/O).
pub fn render_disk_space_gauge_cached(ui: &mut egui::Ui, free_gb: Option<f64>, required_gb: u64) {
    let _ = render_disk_space_gauge_with_action(ui, free_gb, required_gb);
}

/// Renders a live free disk space gauge for the destination directory.
pub fn render_disk_space_gauge(ui: &mut egui::Ui, out_dir: &str, required_gb: u64) {
    render_disk_space_gauge_cached(ui, probe_free_disk_space_gb(out_dir), required_gb);
}

/// Extended pre-flight validation parameters including storage capacity, year, and chapter ordering.
#[derive(Debug, Clone, Copy)]
pub struct RipPreflightInput<'a> {
    /// Selected optical drive path or `"auto"`.
    pub drive: &'a str,
    /// Whether 1:1 archival ISO mode is active.
    pub is_iso: bool,
    /// Whether TV series mode is active.
    pub is_tv: bool,
    /// Movie or TV show title.
    pub title: &'a str,
    /// Optional user-entered release year string.
    pub year: &'a str,
    /// Destination base directory path.
    pub out_dir: &'a str,
    /// Selected ripping/transcoding engine identifier.
    pub engine: &'a str,
    /// Detected optical disc format.
    pub disc_format: crate::domain::entities::disc::OpticalDiscFormat,
    /// Whether the disc has copy protection (such as AACS).
    pub is_encrypted: bool,
    /// Cached free space on the destination drive in GiB, if known.
    pub cached_free_disk_gb: Option<f64>,
    /// Minimum required free space threshold in GiB.
    pub min_free_gb: u64,
    /// Optional inclusive start chapter.
    pub start_chapter: Option<u32>,
    /// Optional inclusive end chapter.
    pub end_chapter: Option<u32>,
}

/// Evaluates all rip pre-flight checks including disk space guard, year format, and chapter range.
pub fn validate_rip_preflight_ext(input: &RipPreflightInput<'_>) -> Result<(), Vec<String>> {
    let mut errors = match validate_rip_preflight(
        input.drive,
        input.is_iso,
        input.is_tv,
        input.title,
        input.out_dir,
        input.engine,
        input.disc_format,
        input.is_encrypted,
    ) {
        Ok(()) => Vec::new(),
        Err(errs) => errs,
    };

    if !input.is_iso {
        let trimmed_year = input.year.trim();
        if !trimmed_year.is_empty() {
            let valid_year = trimmed_year
                .parse::<u32>()
                .ok()
                .is_some_and(|y| (1888..=2100).contains(&y));
            if !valid_year {
                errors.push(
                    "Release Year must be a 4-digit year between 1888 and 2100 (or leave blank)."
                        .to_string(),
                );
            }
        }
    }

    if let (Some(start), Some(end)) = (input.start_chapter, input.end_chapter)
        && start > end
    {
        errors.push(format!(
            "Start chapter ({}) cannot be greater than End chapter ({}).",
            start, end
        ));
    }

    if input.min_free_gb > 0
        && let Some(free_gb) = input.cached_free_disk_gb
        && free_gb < input.min_free_gb as f64
    {
        errors.push(format!(
            "Insufficient free disk space: {:.1} GB available, but at least {} GB is required.",
            free_gb, input.min_free_gb
        ));
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Evaluates all rip pre-flight checks (drive, title, output directory, and disc/engine compatibility).
#[allow(clippy::too_many_arguments)]
pub fn validate_rip_preflight(
    drive: &str,
    is_iso: bool,
    is_tv: bool,
    title: &str,
    out_dir: &str,
    engine: &str,
    disc_format: crate::domain::entities::disc::OpticalDiscFormat,
    is_encrypted: bool,
) -> Result<(), Vec<String>> {
    let mut errors = match validate_preflight_checks(drive, is_iso, is_tv, title, out_dir) {
        Ok(()) => Vec::new(),
        Err(errs) => errs,
    };
    if let Err(engine_err) = validate_engine_for_disc(engine, is_iso, disc_format, is_encrypted) {
        errors.push(engine_err);
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Evaluates pre-flight prerequisites before initiating a rip.
pub fn validate_preflight_checks(
    drive: &str,
    is_iso: bool,
    is_tv: bool,
    title: &str,
    out_dir: &str,
) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();

    if drive.trim().is_empty() {
        errors.push(
            "No optical input drive selected. Choose 'auto' or a valid optical drive.".to_string(),
        );
    }

    if !is_iso && title.trim().is_empty() {
        if is_tv {
            errors.push("TV Show Name cannot be empty. Please enter a series title.".to_string());
        } else {
            errors.push(
                "Movie Title cannot be empty. Enter a title or click 'Match Title Online'."
                    .to_string(),
            );
        }
    }

    if out_dir.trim().is_empty() {
        errors.push("Destination folder path is required.".to_string());
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Validates that the selected ripping/transcoding engine is compatible with the detected optical disc format.
pub fn validate_engine_for_disc(
    engine: &str,
    is_iso: bool,
    disc_format: crate::domain::entities::disc::OpticalDiscFormat,
    is_encrypted: bool,
) -> Result<(), String> {
    if is_iso {
        return Ok(());
    }
    if let Some(reason) = crate::infrastructure::engines::engine_incompatibility_reason(
        engine,
        disc_format,
        is_encrypted,
    ) {
        Err(format!(
            "Selected transcoder '{}' is incompatible with {}: {}",
            engine,
            disc_format.display_name(),
            reason
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_disk_space_gauge_headless() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let temp = std::env::temp_dir();
                render_disk_space_gauge(ui, &temp.to_string_lossy(), 10);
                render_disk_space_gauge(ui, "Z:\\DefinitelyNonExistent12345", 100);
            });
        });
    }

    #[test]
    fn test_validate_preflight_checks_matrix() {
        // All empty
        let errs = validate_preflight_checks("", false, false, "", "").unwrap_err();
        assert_eq!(errs.len(), 3);

        // TV mode empty title
        let errs_tv = validate_preflight_checks("D:\\", false, true, "", "C:\\Out").unwrap_err();
        assert_eq!(errs_tv.len(), 1);
        assert!(errs_tv[0].contains("TV Show Name"));

        // Movie mode empty title
        let errs_movie =
            validate_preflight_checks("D:\\", false, false, "", "C:\\Out").unwrap_err();
        assert_eq!(errs_movie.len(), 1);
        assert!(errs_movie[0].contains("Movie Title"));

        // ISO mode doesn't require title
        let ok_iso = validate_preflight_checks("D:\\", true, false, "", "C:\\Out");
        assert!(ok_iso.is_ok());

        // Empty out_dir
        let err_dir = validate_preflight_checks("D:\\", true, false, "", "").unwrap_err();
        assert_eq!(err_dir.len(), 1);
        assert!(err_dir[0].contains("Destination folder"));
    }

    #[test]
    fn test_validate_engine_for_disc_matrix() {
        use crate::domain::entities::disc::OpticalDiscFormat;

        // DVD-Video permits all transcoders
        assert!(
            validate_engine_for_disc("ffmpeg", false, OpticalDiscFormat::DvdVideo, false).is_ok()
        );
        assert!(
            validate_engine_for_disc("native", false, OpticalDiscFormat::DvdVideo, false).is_ok()
        );
        assert!(
            validate_engine_for_disc("handbrake", false, OpticalDiscFormat::DvdVideo, false)
                .is_ok()
        );
        assert!(
            validate_engine_for_disc("makemkv", false, OpticalDiscFormat::DvdVideo, false).is_ok()
        );

        // Blu-ray blocks DVD-only ffmpeg & native
        assert!(
            validate_engine_for_disc("ffmpeg", false, OpticalDiscFormat::BluRay, false).is_err()
        );
        assert!(
            validate_engine_for_disc("native", false, OpticalDiscFormat::BluRay, false).is_err()
        );
        assert!(
            validate_engine_for_disc("handbrake", false, OpticalDiscFormat::BluRay, false).is_ok()
        );
        assert!(
            validate_engine_for_disc("handbrake", false, OpticalDiscFormat::BluRay, true).is_err()
        );
        assert!(
            validate_engine_for_disc("makemkv", false, OpticalDiscFormat::BluRay, true).is_ok()
        );
        assert!(
            validate_engine_for_disc("makemkv+ffmpeg", false, OpticalDiscFormat::BluRay, true)
                .is_ok()
        );
        assert!(validate_engine_for_disc("auto", false, OpticalDiscFormat::BluRay, true).is_ok());

        // ISO dump bypasses transcoder format check
        assert!(validate_engine_for_disc("ffmpeg", true, OpticalDiscFormat::BluRay, true).is_ok());
    }

    #[test]
    fn test_validate_rip_preflight_ext_checks_disk_year_and_chapters() {
        use crate::domain::entities::disc::OpticalDiscFormat;

        let base = RipPreflightInput {
            drive: "D:\\",
            is_iso: false,
            is_tv: false,
            title: "Inception",
            year: "2010",
            out_dir: "C:\\Out",
            engine: "auto",
            disc_format: OpticalDiscFormat::DvdVideo,
            is_encrypted: false,
            cached_free_disk_gb: Some(50.0),
            min_free_gb: 10,
            start_chapter: Some(1),
            end_chapter: Some(5),
        };
        assert!(validate_rip_preflight_ext(&base).is_ok());

        // Low disk space fails preflight
        let low_disk = RipPreflightInput {
            cached_free_disk_gb: Some(4.0),
            min_free_gb: 10,
            ..base
        };
        let errs = validate_rip_preflight_ext(&low_disk).unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.contains("Insufficient free disk space"))
        );

        // Invalid release year fails preflight
        let bad_year = RipPreflightInput {
            year: "1776",
            ..base
        };
        let errs = validate_rip_preflight_ext(&bad_year).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("Release Year")));

        // Start chapter > End chapter fails preflight
        let bad_ch = RipPreflightInput {
            start_chapter: Some(8),
            end_chapter: Some(3),
            ..base
        };
        let errs = validate_rip_preflight_ext(&bad_ch).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("Start chapter")));
    }
}
