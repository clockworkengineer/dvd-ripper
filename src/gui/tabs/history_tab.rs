//! Persistent ripping activity history tab.
//! Follows Jakob Nielsen's Heuristic #3 (User Control & Freedom) and #6 (Recognition Rather than Recall).

use crate::domain::entities::RipRecord;
use eframe::egui;
use std::path::PathBuf;

use super::super::theme;

/// User action emitted by the History tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryTabAction {
    /// Requests opening the confirmation dialog to clear all history records.
    RequestClear,
    /// Requests opening the specified output file or enclosing directory in the OS file manager.
    OpenFolder(PathBuf),
}

/// Renders the persistent history tab view and returns any triggered [`HistoryTabAction`].
pub fn render_history_tab(
    ui: &mut egui::Ui,
    history: &[RipRecord],
    filter_query: &mut String,
) -> Option<HistoryTabAction> {
    let mut action = None;

    ui.group(|ui| {
        ui.horizontal(|ui| {
            ui.heading(format!("📜 Ripping History Log ({})", history.len()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !history.is_empty()
                    && ui
                        .add(egui::Button::new(
                            egui::RichText::new("🗑 Clear History").color(theme::DANGER_COLOR),
                        ))
                        .on_hover_text("Safely clear all local ripping activity history records")
                        .clicked()
                {
                    action = Some(HistoryTabAction::RequestClear);
                }
            });
        });

        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label("🔍 Filter Records:");
            ui.add(
                egui::TextEdit::singleline(filter_query)
                    .hint_text("Search by title, status, or path...")
                    .desired_width(260.0),
            );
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
