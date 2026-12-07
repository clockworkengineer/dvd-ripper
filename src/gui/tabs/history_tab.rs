//! Persistent ripping activity history tab.
//! Follows Jakob Nielsen's Heuristic #3 (User Control & Freedom) and #6 (Recognition Rather than Recall).

use crate::domain::entities::RipRecord;
use eframe::egui;
use std::path::PathBuf;

use super::super::components::render_destructive_button;
use super::super::theme;

/// Stable widget ID for the History filter box so `Ctrl+F` focuses it directly.
pub const HISTORY_FILTER_INPUT_ID: &str = "history_tab_filter_input";

/// User action emitted by the History tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryTabAction {
    /// Requests opening the confirmation dialog to clear all history records.
    RequestClear,
    /// Requests opening the specified output file or enclosing directory in the OS file manager.
    OpenFolder(PathBuf),
    /// Emitted when the user tries to open an output path that no longer exists on disk.
    MissingPath(String),
}

fn format_human_bytes(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= GIB {
        format!("{:.2} GB", bytes as f64 / GIB)
    } else if bytes as f64 >= MIB {
        format!("{:.1} MB", bytes as f64 / MIB)
    } else {
        format!("{} KB", (bytes / 1024).max(1))
    }
}

fn format_human_duration(secs: f64) -> String {
    let total = secs.round().max(0.0) as u64;
    let mins = total / 60;
    let rem_secs = total % 60;
    if mins >= 60 {
        format!("{}h {:02}m", mins / 60, mins % 60)
    } else if mins > 0 {
        format!("{}m {:02}s", mins, rem_secs)
    } else {
        format!("{}s", rem_secs)
    }
}

/// Renders the persistent history tab view with optional `Ctrl+F` filter focus and returns any triggered [`HistoryTabAction`].
pub fn render_history_tab_with_focus(
    ui: &mut egui::Ui,
    history: &[RipRecord],
    filter_query: &mut String,
    focus_filter: &mut bool,
    is_busy: bool,
) -> Option<HistoryTabAction> {
    let mut action = None;

    ui.group(|ui| {
        ui.horizontal(|ui| {
            ui.heading(format!("📜 Ripping History Log ({})", history.len()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(!is_busy, |ui| {
                    if !history.is_empty()
                        && render_destructive_button(
                            ui,
                            "🗑 Clear History",
                            "Safely clear all local ripping activity history records (saved videos are never deleted)",
                        )
                    {
                        action = Some(HistoryTabAction::RequestClear);
                    }
                });
            });
        });

        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label("🔍 Filter Records:");
            let resp = ui.add(
                egui::TextEdit::singleline(filter_query)
                    .id(egui::Id::new(HISTORY_FILTER_INPUT_ID))
                    .hint_text("Search by title, status, or path... (Ctrl+F)")
                    .desired_width(280.0),
            );
            if *focus_filter {
                resp.request_focus();
                *focus_filter = false;
            }
            if !filter_query.is_empty() && ui.small_button("✖").clicked() {
                filter_query.clear();
            }
        });

        ui.add_space(8.0);

        if history.is_empty() {
            ui.label(
                egui::RichText::new("No past rip records found.")
                    .weak()
                    .italics(),
            );
        } else {
            let query = filter_query.trim().to_lowercase();
            let filtered: Vec<&RipRecord> = history
                .iter()
                .filter(|rec| {
                    query.is_empty()
                        || rec.title.to_lowercase().contains(&query)
                        || rec.status.to_lowercase().contains(&query)
                        || rec.output_path.to_lowercase().contains(&query)
                })
                .collect();

            if filtered.is_empty() {
                ui.label(
                    egui::RichText::new("No records match the current filter query.")
                        .weak()
                        .italics(),
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("history_tab_scroll")
                    .max_height(350.0)
                    .show(ui, |ui| {
                        for rec in filtered {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(&rec.timestamp)
                                        .weak()
                                        .monospace()
                                        .small(),
                                );

                                let tag_color = if rec.media_type == "TV Series" {
                                    theme::TV_TAG_COLOR
                                } else {
                                    theme::MOVIE_TAG_COLOR
                                };
                                ui.label(
                                    egui::RichText::new(format!("[{}]", rec.media_type))
                                        .color(tag_color)
                                        .small(),
                                );

                                let status_color = if rec.status.eq_ignore_ascii_case("success")
                                    || rec.status.eq_ignore_ascii_case("completed")
                                {
                                    theme::SUCCESS_COLOR
                                } else if rec.status.to_lowercase().contains("cancel") {
                                    theme::WARNING_COLOR
                                } else {
                                    theme::DANGER_COLOR
                                };
                                ui.label(
                                    egui::RichText::new(&rec.status)
                                        .color(status_color)
                                        .strong()
                                        .small(),
                                );

                                ui.label(egui::RichText::new(&rec.title).strong().small());

                                if let Some(sz) = rec.file_size_bytes.filter(|&b| b > 0) {
                                    ui.label(
                                        egui::RichText::new(format!("({})", format_human_bytes(sz)))
                                            .weak()
                                            .small(),
                                    );
                                }
                                if let Some(dur) = rec.duration_secs.filter(|&d| d > 0.0) {
                                    ui.label(
                                        egui::RichText::new(format!("⏱ {}", format_human_duration(dur)))
                                            .weak()
                                            .small(),
                                    );
                                }

                                if ui
                                    .small_button("↗ Open")
                                    .on_hover_text("Open enclosing folder in file manager")
                                    .clicked()
                                {
                                    let p = std::path::Path::new(&rec.output_path);
                                    if p.exists() {
                                        action =
                                            Some(HistoryTabAction::OpenFolder(p.to_path_buf()));
                                    } else if let Some(parent) = p.parent()
                                        && parent.exists()
                                    {
                                        action = Some(HistoryTabAction::OpenFolder(
                                            parent.to_path_buf(),
                                        ));
                                    } else {
                                        action = Some(HistoryTabAction::MissingPath(
                                            rec.output_path.clone(),
                                        ));
                                    }
                                }

                                ui.label(
                                    egui::RichText::new(&rec.output_path)
                                        .weak()
                                        .monospace()
                                        .small(),
                                );
                            });
                        }
                    });
            }
        }
    });

    action
}

/// Renders the persistent history tab view (backward-compatible wrapper).
pub fn render_history_tab(
    ui: &mut egui::Ui,
    history: &[RipRecord],
    filter_query: &mut String,
) -> Option<HistoryTabAction> {
    let mut focus = false;
    render_history_tab_with_focus(ui, history, filter_query, &mut focus, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_history_tab_headless() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut filter = String::new();
                assert!(render_history_tab(ui, &[], &mut filter).is_none());

                let history = vec![
                    RipRecord::new("The Matrix", "Movie", "C:\\Videos\\matrix.mp4", "Completed"),
                    RipRecord::new("Inception", "Movie", "C:\\Videos\\inc.mp4", "Success"),
                    RipRecord::new("Breaking Bad", "TV Series", "C:\\Videos\\bb.mp4", "Failed"),
                ];

                assert!(render_history_tab(ui, &history, &mut filter).is_none());

                let mut match_filter = "matrix".to_string();
                assert!(render_history_tab(ui, &history, &mut match_filter).is_none());

                let mut no_match = "nonexistent_query_xyz".to_string();
                assert!(render_history_tab(ui, &history, &mut no_match).is_none());
            });
        });
    }
}
