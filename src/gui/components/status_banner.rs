//! Status pill badge, real-time telemetry, and progress bar widgets.
//! Follows Jakob Nielsen's Heuristic #1 (Visibility of System Status) and #8 (Aesthetic and Minimalist Design).

use super::super::diagnostics::{ActiveOperation, RecoveryAction, StatusSeverity, UserFacingError};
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

/// Action returned by the inline Error Recovery Banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorBannerAction {
    /// User clicked the one-click corrective recovery button.
    Recover(RecoveryAction),
    /// User dismissed the error banner.
    Dismiss,
}

/// Renders a prominent, plain-language Error Recovery Banner with actionable recovery button
/// and collapsible technical details (Nielsen Heuristic #9).
pub fn render_error_recovery_banner(
    ui: &mut egui::Ui,
    error: &UserFacingError,
    show_technical: &mut bool,
) -> Option<ErrorBannerAction> {
    let mut action = None;
    let danger_bg = egui::Color32::from_rgb(69, 10, 10);
    let danger_text = egui::Color32::from_rgb(254, 202, 202);

    egui::Frame::none()
        .fill(danger_bg)
        .stroke(egui::Stroke::new(
            1.0_f32,
            super::super::theme::DANGER_COLOR,
        ))
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("⚠️ {}", error.title))
                        .strong()
                        .color(egui::Color32::WHITE),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button("✖")
                        .on_hover_text("Dismiss error notice")
                        .clicked()
                    {
                        action = Some(ErrorBannerAction::Dismiss);
                    }
                    if let Some(rec) = error.recovery_action
                        && ui
                            .small_button(rec.button_label())
                            .on_hover_text("Apply suggested fix")
                            .clicked()
                    {
                        action = Some(ErrorBannerAction::Recover(rec));
                    }
                    let toggle_lbl = if *show_technical {
                        "▾ Hide Details"
                    } else {
                        "▸ Technical Details"
                    };
                    if ui.small_button(toggle_lbl).clicked() {
                        *show_technical = !*show_technical;
                    }
                });
            });

            ui.label(
                egui::RichText::new(&error.explanation)
                    .small()
                    .color(danger_text),
            );
            ui.label(
                egui::RichText::new(format!("Suggested fix: {}", error.suggestion))
                    .small()
                    .strong()
                    .color(egui::Color32::WHITE),
            );

            if *show_technical && !error.technical_detail.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(&error.technical_detail)
                        .monospace()
                        .small()
                        .color(danger_text),
                );
            }
        });

    action
}

/// Action emitted by the inline Undo notification banner (Nielsen Heuristic #3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoBannerAction {
    /// Restore the previously deleted or reset state.
    Undo,
    /// Dismiss the undo notice.
    Dismiss,
}

/// Renders an inline non-blocking Undo bar so users can immediately recover from accidental removals or resets.
pub fn render_undo_banner(ui: &mut egui::Ui, summary: &str) -> Option<UndoBannerAction> {
    let mut action = None;
    egui::Frame::none()
        .fill(super::super::theme::CARD_BG)
        .stroke(egui::Stroke::new(
            1.0_f32,
            super::super::theme::ACCENT_COLOR,
        ))
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(10.0, 5.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("ℹ️ {}", summary)).small());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✖").on_hover_text("Dismiss").clicked() {
                        action = Some(UndoBannerAction::Dismiss);
                    }
                    if ui
                        .small_button(
                            egui::RichText::new("↩ Undo (Ctrl+Z)")
                                .strong()
                                .color(super::super::theme::ACCENT_COLOR),
                        )
                        .clicked()
                    {
                        action = Some(UndoBannerAction::Undo);
                    }
                });
            });
        });
    action
}

/// Renders the complete telemetry card with typed severity and busy spinner feedback.
#[allow(clippy::too_many_arguments)]
pub fn render_telemetry_bar_with_state(
    ui: &mut egui::Ui,
    is_ripping: bool,
    detecting: bool,
    active_operation: Option<ActiveOperation>,
    severity: StatusSeverity,
    progress_percent: f32,
    fps: &str,
    speed: &str,
    status_message: &str,
    start_time: Option<Instant>,
    eta_seconds: Option<f64>,
) {
    super::super::theme::compact_card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Progress & Telemetry").strong());
            if detecting && !is_ripping {
                ui.spinner();
                if let Some(op) = active_operation {
                    ui.label(
                        egui::RichText::new(op.label())
                            .small()
                            .color(super::super::theme::WARNING_COLOR),
                    );
                }
            }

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

        ui.add_space(2.0);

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
        } else if detecting {
            active_operation
                .map(ActiveOperation::label)
                .unwrap_or("Working...")
                .to_string()
        } else if progress_percent >= 1.0 {
            "100% (Completed)".to_string()
        } else if severity == StatusSeverity::Error {
            "Attention Needed".to_string()
        } else if status_message.to_lowercase().contains("cancel") {
            "Cancelled (0%)".to_string()
        } else if progress_percent <= 0.0 {
            "Ready".to_string()
        } else {
            format!("{:.1}%", pct_val)
        };

        let bar_val = if detecting && !is_ripping {
            0.0
        } else {
            progress_percent
        };
        let progress_bar = egui::ProgressBar::new(bar_val)
            .text(progress_text)
            .animate(is_ripping || detecting)
            .desired_width(avail_w);
        ui.add(progress_bar);

        ui.add_space(4.0);

        let status_color = match severity {
            StatusSeverity::Error => super::super::theme::DANGER_COLOR,
            StatusSeverity::Warning => super::super::theme::WARNING_COLOR,
            StatusSeverity::Success => super::super::theme::SUCCESS_COLOR,
            StatusSeverity::Busy => super::super::theme::ACCENT_COLOR,
            StatusSeverity::Idle | StatusSeverity::Info => {
                if status_message.to_lowercase().contains("error") {
                    super::super::theme::DANGER_COLOR
                } else {
                    super::super::theme::MUTED_TEXT
                }
            }
        };

        ui.horizontal(|ui| {
            ui.label(format!("FPS: {}", fps));
            ui.separator();
            ui.label(format!("Speed: {}", speed));
            ui.separator();
            ui.add(
                egui::Label::new(
                    egui::RichText::new(status_message)
                        .small()
                        .color(status_color),
                )
                .truncate(),
            )
            .on_hover_text(status_message);
        });
    });
}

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
    let inferred = if is_ripping {
        StatusSeverity::Busy
    } else if status_message.to_lowercase().contains("error") {
        StatusSeverity::Error
    } else if progress_percent >= 1.0 {
        StatusSeverity::Success
    } else {
        StatusSeverity::Idle
    };
    render_telemetry_bar_with_state(
        ui,
        is_ripping,
        false,
        None,
        inferred,
        progress_percent,
        fps,
        speed,
        status_message,
        start_time,
        eta_seconds,
    );
}

/// Actions emitted from the collapsible console log drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogDrawerAction {
    /// Copies all log lines to the system clipboard.
    CopyAll,
    /// Clears the in-memory log buffer.
    Clear,
}

/// Renders a collapsible bottom drawer for logs with Copy & Clear controls and optional forced expansion.
pub fn render_collapsible_log_drawer_with_actions(
    ui: &mut egui::Ui,
    logs: &VecDeque<String>,
    force_open: &mut bool,
) -> Option<LogDrawerAction> {
    let mut action = None;
    let mut header = egui::CollapsingHeader::new(format!("Console Logs ({})", logs.len()))
        .id_salt("collapsible_log_drawer_header")
        .default_open(false);
    if *force_open {
        header = header.open(Some(true));
        *force_open = false;
    }

    header.show(ui, |ui| {
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!logs.is_empty(), egui::Button::new("📋 Copy Logs").small())
                .on_hover_text("Copy all console log lines to clipboard")
                .clicked()
            {
                action = Some(LogDrawerAction::CopyAll);
            }
            if ui
                .add_enabled(!logs.is_empty(), egui::Button::new("🗑 Clear").small())
                .on_hover_text("Clear console log display")
                .clicked()
            {
                action = Some(LogDrawerAction::Clear);
            }
        });
        ui.add_space(2.0);
        egui::ScrollArea::vertical()
            .id_salt("collapsible_log_console_scroll")
            .max_height(110.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if logs.is_empty() {
                    ui.label(
                        egui::RichText::new("No console messages recorded yet.")
                            .weak()
                            .italics()
                            .small(),
                    );
                } else {
                    for log in logs {
                        ui.label(egui::RichText::new(log).monospace().small());
                    }
                }
            });
    });

    action
}

/// Renders a collapsible bottom drawer for logs.
pub fn render_collapsible_log_drawer(ui: &mut egui::Ui, logs: &VecDeque<String>) {
    let mut force_open = false;
    let _ = render_collapsible_log_drawer_with_actions(ui, logs, &mut force_open);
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

                let err = crate::gui::diagnostics::translate_error_message(
                    "Blu-ray AACS decryption failed",
                );
                let mut show_tech = true;
                let _ = render_error_recovery_banner(ui, &err, &mut show_tech);
                let _ = render_undo_banner(ui, "Removed 'Matrix' from the job queue.");
                render_telemetry_bar_with_state(
                    ui,
                    false,
                    true,
                    Some(ActiveOperation::ScanningDrive),
                    StatusSeverity::Busy,
                    0.0,
                    "N/A",
                    "N/A",
                    "Scanning optical drive...",
                    None,
                    None,
                );
                let mut force_open = true;
                let _ = render_collapsible_log_drawer_with_actions(ui, &logs, &mut force_open);
                assert!(!force_open);
            });
        });
    }
}
