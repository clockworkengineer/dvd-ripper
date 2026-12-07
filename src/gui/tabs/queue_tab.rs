//! Decoupled Batch Job Queue & Fast-Spooling Tab.
//! Allows users to enqueue multiple optical discs, spool discs to NVMe/SSD so the tray frees up in minutes,
//! and reorder or manage background transcoding jobs.

use super::super::components::{
    render_destructive_button, render_inline_help_icon, render_primary_action_button,
};
use super::super::theme;
use crate::domain::entities::JobItem;
use eframe::egui;

/// Maps a queue job status string to a semantic palette color (Nielsen Heuristic #6).
fn job_status_color(status: &str) -> egui::Color32 {
    let lower = status.to_ascii_lowercase();
    if lower.contains("complete") || lower == "done" {
        theme::SUCCESS_COLOR
    } else if lower.contains("fail") || lower.contains("error") {
        theme::DANGER_COLOR
    } else if lower.contains("encod") || lower.contains("spooling") || lower.contains("cancel") {
        theme::WARNING_COLOR
    } else if lower.contains("spooled") {
        theme::ACCENT_COLOR
    } else {
        theme::QUEUED_COLOR
    }
}

/// Typed user action emitted by the Batch Job Queue tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueTabAction {
    /// Enqueues the currently configured disc/title into the batch job queue.
    EnqueueCurrent,
    /// Moves the job with the given ID one position higher in priority.
    MoveUp(String),
    /// Moves the job with the given ID one position lower in priority.
    MoveDown(String),
    /// Removes the job with the given ID from the queue.
    RemoveJob(String),
    /// Removes all jobs currently stored in the queue.
    ClearQueue,
    /// Starts processing the next ready queued or spooled job.
    ProcessNext,
}

/// Renders the batch job queue management tab and returns any triggered [`QueueTabAction`].
pub fn render_queue_tab(
    ui: &mut egui::Ui,
    jobs: &[JobItem],
    spool_mode: &mut bool,
    is_busy: bool,
) -> Option<QueueTabAction> {
    let mut action = None;

    ui.add_enabled_ui(!is_busy, |ui| {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.heading(format!("📋 Batch Job Queue ({})", jobs.len()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !jobs.is_empty()
                        && render_destructive_button(
                            ui,
                            "🗑 Clear Queue",
                            "Remove all queued jobs (confirmation required; undoable)",
                        )
                    {
                        action = Some(QueueTabAction::ClearQueue);
                    }
                });
            });

            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(
                    "Decouple fast optical disc reading (~5 mins) from CPU/GPU encoding so you can feed multiple discs back-to-back.",
                )
                .weak()
                .small(),
            );

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .button(egui::RichText::new("➕ Add Current Disc Configuration to Queue").strong())
                    .on_hover_text("Enqueue the currently configured Movie or TV Series disc (Ctrl+Q)")
                    .clicked()
                {
                    action = Some(QueueTabAction::EnqueueCurrent);
                }

                ui.separator();
                ui.checkbox(
                    spool_mode,
                    "⚡ Fast-Spool to SSD & Eject Immediately",
                )
                .on_hover_text(
                    "Dumps raw optical sectors to a temporary local spool folder at full drive speed and ejects the disc immediately before background transcoding",
                );
                render_inline_help_icon(
                    ui,
                    "Fast-Spool copies raw disc sectors to your SSD in ~5 minutes so you can insert the next disc while encoding finishes in the background.",
                );
            });
        });

        ui.add_space(8.0);

        ui.group(|ui| {
            if jobs.is_empty() {
                ui.label(
                    egui::RichText::new(
                        "No jobs currently queued. Configure a disc in the '🎬 Rip Disc' or '📺 TV Box Sets' tab and click '➕ Add Current Disc Configuration to Queue'.",
                    )
                    .weak()
                    .italics(),
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("queue_tab_scroll")
                    .max_height(340.0)
                    .show(ui, |ui| {
                        for (idx, job) in jobs.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("#{}", idx + 1))
                                        .monospace()
                                        .strong(),
                                );
                                ui.label(
                                    egui::RichText::new(format!("[{}]", job.media_type))
                                        .color(theme::ACCENT_COLOR)
                                        .small(),
                                );
                                ui.label(egui::RichText::new(&job.title).strong());
                                ui.label(
                                    egui::RichText::new(format!("({})", job.drive))
                                        .weak()
                                        .small(),
                                );
                                ui.label(
                                    egui::RichText::new(&job.status)
                                        .color(job_status_color(&job.status))
                                        .strong()
                                        .small(),
                                );

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button("✖")
                                            .on_hover_text("Remove job from queue (undoable)")
                                            .clicked()
                                        {
                                            action = Some(QueueTabAction::RemoveJob(job.id.clone()));
                                        }
                                        if ui
                                            .add_enabled(
                                                idx + 1 < jobs.len(),
                                                egui::Button::new("⬇").small(),
                                            )
                                            .on_hover_text("Move Down in priority")
                                            .clicked()
                                        {
                                            action = Some(QueueTabAction::MoveDown(job.id.clone()));
                                        }
                                        if ui
                                            .add_enabled(idx > 0, egui::Button::new("⬆").small())
                                            .on_hover_text("Move Up in priority")
                                            .clicked()
                                        {
                                            action = Some(QueueTabAction::MoveUp(job.id.clone()));
                                        }
                                    },
                                );
                            });
                            ui.separator();
                        }
                    });
            }
        });

        if !jobs.is_empty() {
            ui.add_space(6.0);
            if render_primary_action_button(
                ui,
                "▶ Process Next Queued / Spooled Job",
                !is_busy,
                theme::ACCENT_COLOR,
                230.0,
                Some("Pop the highest-priority spooled or queued disc job and start encoding"),
                Some("Wait for the current operation to finish before starting the next job"),
            ) {
                action = Some(QueueTabAction::ProcessNext);
            }
        }
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_queue_tab_headless() {
        let ctx = egui::Context::default();
        let mut spool = true;
        let jobs = vec![
            JobItem {
                id: "job_1".to_string(),
                title: "The Matrix (1999)".to_string(),
                media_type: "Movie".to_string(),
                drive: "D:\\".to_string(),
                status: "Spooled (Ready to Encode)".to_string(),
                timestamp: "2026-11-10 12:00:00".to_string(),
                spool_path: Some("C:\\Out\\.spool\\job_1\\spooled_disc.iso".to_string()),
                output_path: None,
                progress: 0.5,
                priority: 1,
                title_number: Some(1),
                season: None,
                episode: None,
            },
            JobItem {
                id: "job_2".to_string(),
                title: "Aliens (1986)".to_string(),
                media_type: "Movie".to_string(),
                drive: "D:\\".to_string(),
                status: "Queued".to_string(),
                timestamp: "2026-11-10 12:05:00".to_string(),
                spool_path: None,
                output_path: None,
                progress: 0.0,
                priority: 1,
                title_number: Some(1),
                season: None,
                episode: None,
            },
        ];

        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(render_queue_tab(ui, &[], &mut spool, false).is_none());
                assert!(render_queue_tab(ui, &jobs, &mut spool, false).is_none());
            });
        });
    }
}
