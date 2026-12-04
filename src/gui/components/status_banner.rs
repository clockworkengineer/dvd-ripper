//! Status pill badge, real-time telemetry, and progress bar widgets.
//! Follows Jakob Nielsen's Heuristic #1 (Visibility of System Status) and #8 (Aesthetic and Minimalist Design).

use eframe::egui;
use std::collections::VecDeque;
use std::time::Instant;

/// Status state of the optical disc and ripping engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemDriveState {
    /// A readable disc is present and the application is idle and ready to rip.
    Ready,
    /// The drive or online metadata service is currently being scanned.
    Scanning,
    /// An extraction or transcoding job is actively running.
    Ripping,
    /// No optical disc is currently detected in the selected drive.
    NoDisc,
    /// The most recent drive or ripping operation reported an error.
    Error,
}

impl SystemDriveState {
    /// Returns the display label and background badge color for this drive state.
    pub fn badge(&self) -> (&'static str, egui::Color32) {
        match self {
            Self::Ready => ("🟢 READY", super::super::theme::SUCCESS_COLOR),
            Self::Scanning => ("🟡 SCANNING", super::super::theme::WARNING_COLOR),
            Self::Ripping => ("🔵 RIPPING", super::super::theme::ACCENT_COLOR),
            Self::NoDisc => ("⚪ NO DISC", super::super::theme::MUTED_TEXT),
            Self::Error => ("🔴 ERROR", super::super::theme::DANGER_COLOR),
        }
    }
}

/// Renders the drive status pill badge.
pub fn render_drive_status_pill(ui: &mut egui::Ui, state: SystemDriveState) {
    let (text, color) = state.badge();
    ui.label(
        egui::RichText::new(format!(" {} ", text))
            .strong()
            .small()
            .color(egui::Color32::BLACK)
            .background_color(color),
    );
}

/// Renders a high-contrast pill badge distinguishing DVD-Video vs Blu-ray vs Audio CD vs No Disc.
pub fn render_disc_format_pill(
    ui: &mut egui::Ui,
    format: crate::domain::entities::disc::OpticalDiscFormat,
    is_encrypted: bool,
) {
    let style = super::super::theme::style_for_disc_format(format);
    let label = if format.is_bluray() && is_encrypted {
        "BLU-RAY (BDMV • AACS)"
    } else {
        style.short_badge
    };
    let tooltip = super::engine_selector::format_disc_engine_summary(format, is_encrypted);

    ui.label(
        egui::RichText::new(format!(" {} {} ", style.icon, label))
            .strong()
            .small()
            .color(style.pill_fg)
            .background_color(style.accent),
    )
    .on_hover_text(tooltip);
}

/// Renders a prominent color-coded callout banner describing the disc currently in the drive
/// and which transcoders are relevant for it.
pub fn render_disc_format_banner(
    ui: &mut egui::Ui,
    format: crate::domain::entities::disc::OpticalDiscFormat,
    volume_label: Option<&str>,
    drive_path: &str,
    is_encrypted: bool,
) {
    let style = super::super::theme::style_for_disc_format(format);
    let detail = super::engine_selector::format_disc_engine_summary(format, is_encrypted);

    egui::Frame::none()
        .fill(style.banner_bg)
        .stroke(egui::Stroke::new(1.0_f32, style.accent))
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(style.banner_title)
                        .strong()
                        .color(style.text),
                );
                if let Some(lbl) = volume_label
                    && !lbl.trim().is_empty()
                {
                    ui.label(
                        egui::RichText::new(format!("• Volume: {}", lbl.trim()))
                            .small()
                            .strong()
                            .color(egui::Color32::WHITE),
                    );
                }
                if !drive_path.trim().is_empty() && format.is_present() {
                    ui.label(
                        egui::RichText::new(format!("({})", drive_path.trim()))
                            .small()
                            .color(style.text),
                    );
                }
            });
            ui.label(
                egui::RichText::new(detail)
                    .small()
                    .color(if format.is_present() {
                        style.text
                    } else {
                        super::super::theme::MUTED_TEXT
                    }),
            );
        });
}

/// Re-exports canonical MM:SS duration formatter from the domain layer.
pub use crate::domain::naming::format_mm_ss;

/// Renders the complete telemetry card: progress bar, ETA, elapsed time, fps, and speed.
#[allow(clippy::too_many_arguments)]
pub fn render_telemetry_bar(
    ui: &mut egui::Ui,
    is_ripping: bool,
    progress_percent: f32,
    fps: &str,
    speed: &str,
    status_message: &str,
    start_time: Option<Instant>,
    eta_seconds: Option<f64>,
) {
    ui.group(|ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Progress & Telemetry").strong());

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(start) = start_time
                    && is_ripping
                {
                    let elapsed = start.elapsed().as_secs();
                    ui.label(
                        egui::RichText::new(format!("⏱ Elapsed: {}", format_mm_ss(elapsed)))
                            .small()
                            .color(super::super::theme::MUTED_TEXT),
                    );
                }
            });
        });

        ui.add_space(4.0);

        let max_w = (ui.clip_rect().width() - 40.0).max(180.0);
        let avail_w = (ui.available_width() - 8.0).min(max_w);
        let pct_val = (progress_percent * 100.0).clamp(0.0, 100.0);

        let progress_text = if is_ripping {
            let eta_str = if let Some(eta) = eta_seconds
                && eta > 0.0
            {
                format!(" • ETA: {}", format_mm_ss(eta as u64))
            } else {
                String::new()
            };
            if progress_percent > 0.0 {
                format!("{:.1}%{}", pct_val, eta_str)
            } else {
                format!("Ripping... (0.0%){}", eta_str)
            }
        } else if progress_percent >= 1.0 {
            "100% (Completed)".to_string()
        } else if status_message.to_lowercase().contains("cancel") {
            "Cancelled (0%)".to_string()
        } else if progress_percent <= 0.0 {
            "Ready".to_string()
        } else {
            format!("{:.1}%", pct_val)
        };

        let progress_bar = egui::ProgressBar::new(progress_percent)
            .text(progress_text)
            .animate(is_ripping)
            .desired_width(avail_w);
        ui.add(progress_bar);

        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label(format!("FPS: {}", fps));
            ui.separator();
            ui.label(format!("Speed: {}", speed));
            ui.separator();
            ui.add(
                egui::Label::new(egui::RichText::new(status_message).small().color(
                    if status_message.to_lowercase().contains("error") {
                        super::super::theme::DANGER_COLOR
                    } else {
                        super::super::theme::MUTED_TEXT
                    },
                ))
                .truncate(),
            );
        });
    });
}

/// Renders a collapsible bottom drawer for logs.
pub fn render_collapsible_log_drawer(ui: &mut egui::Ui, logs: &VecDeque<String>) {
    egui::CollapsingHeader::new(format!("Console Logs ({})", logs.len()))
        .default_open(false)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("collapsible_log_console_scroll")
                .max_height(100.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for log in logs {
                        ui.label(egui::RichText::new(log).monospace().small());
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_mm_ss() {
        assert_eq!(format_mm_ss(0), "00:00");
        assert_eq!(format_mm_ss(59), "00:59");
        assert_eq!(format_mm_ss(60), "01:00");
        assert_eq!(format_mm_ss(3665), "61:05");
    }

    #[test]
    fn test_system_drive_state_badges() {
        let (txt, _) = SystemDriveState::Ready.badge();
        assert!(txt.contains("READY"));

        let (txt, _) = SystemDriveState::Scanning.badge();
        assert!(txt.contains("SCANNING"));

        let (txt, _) = SystemDriveState::Ripping.badge();
        assert!(txt.contains("RIPPING"));

        let (txt, _) = SystemDriveState::NoDisc.badge();
        assert!(txt.contains("NO DISC"));

        let (txt, _) = SystemDriveState::Error.badge();
        assert!(txt.contains("ERROR"));

        let cloned = SystemDriveState::Ready;
        assert_eq!(SystemDriveState::Ready, cloned);
        assert_eq!(
            format!("{:?}", SystemDriveState::Ready),
            format!("{:?}", cloned)
        );
    }

    #[test]
    fn test_headless_render_status_banner_and_telemetry() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_drive_status_pill(ui, SystemDriveState::Ready);
                render_drive_status_pill(ui, SystemDriveState::Scanning);
                render_drive_status_pill(ui, SystemDriveState::Ripping);
                render_drive_status_pill(ui, SystemDriveState::NoDisc);
                render_drive_status_pill(ui, SystemDriveState::Error);

                render_disc_format_pill(
                    ui,
                    crate::domain::entities::disc::OpticalDiscFormat::DvdVideo,
                    false,
                );
                render_disc_format_pill(
                    ui,
                    crate::domain::entities::disc::OpticalDiscFormat::BluRay,
                    false,
                );
                render_disc_format_pill(
                    ui,
                    crate::domain::entities::disc::OpticalDiscFormat::BluRay,
                    true,
                );
                render_disc_format_pill(
                    ui,
                    crate::domain::entities::disc::OpticalDiscFormat::AudioCd,
                    false,
                );
                render_disc_format_pill(
                    ui,
                    crate::domain::entities::disc::OpticalDiscFormat::Unknown,
                    false,
                );

                render_disc_format_banner(
                    ui,
                    crate::domain::entities::disc::OpticalDiscFormat::BluRay,
                    Some("INCEPTION_BD"),
                    "D:\\",
                    true,
                );
                render_disc_format_banner(
                    ui,
                    crate::domain::entities::disc::OpticalDiscFormat::DvdVideo,
                    Some("INCEPTION_DVD"),
                    "D:\\",
                    false,
                );
                render_disc_format_banner(
                    ui,
                    crate::domain::entities::disc::OpticalDiscFormat::Unknown,
                    None,
                    "",
                    false,
                );

                // Telemetry during ripping
                render_telemetry_bar(
                    ui,
                    true,
                    0.5,
                    "30.0",
                    "1.5x",
                    "Ripping Title #1...",
                    Some(Instant::now()),
                    Some(120.0),
                );

                // Telemetry completed
                render_telemetry_bar(
                    ui,
                    false,
                    1.0,
                    "N/A",
                    "N/A",
                    "Ripping completed successfully.",
                    None,
                    None,
                );

                // Telemetry cancelled
                render_telemetry_bar(
                    ui,
                    false,
                    0.0,
                    "N/A",
                    "N/A",
                    "Process cancelled",
                    None,
                    None,
                );

                // Telemetry error
                render_telemetry_bar(
                    ui,
                    false,
                    0.0,
                    "N/A",
                    "N/A",
                    "Error: drive failed",
                    None,
                    None,
                );

                let mut logs = VecDeque::new();
                logs.push_back("Log line 1".to_string());
                logs.push_back("Log line 2".to_string());
                render_collapsible_log_drawer(ui, &logs);
            });
        });
    }
}
