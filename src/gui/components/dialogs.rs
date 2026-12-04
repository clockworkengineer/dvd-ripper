//! Modal dialogs and user assistance overlays.
//! Follows Jakob Nielsen's Heuristic #3 (User Control & Freedom) and #10 (Help & Documentation).

use crate::domain::entities::SearchCandidate;
use eframe::egui;
use std::collections::BTreeMap;

/// Window title for the rip cancellation confirmation modal.
pub const TITLE_CONFIRM_CANCEL: &str = "⚠️ Confirm Operation Cancellation";
/// Window title for the clear-history confirmation modal.
pub const TITLE_CONFIRM_CLEAR: &str = "🗑 Confirm Clear History";
/// Window title for the interactive help and keyboard shortcuts modal.
pub const TITLE_HELP: &str = "❓ Help & Keyboard Shortcuts Guide";
/// Window title for the About dialog modal.
pub const TITLE_ABOUT: &str = "ℹ️ About DVD Ripper";
/// Window title for the OMDb/IMDb metadata candidate selection modal.
pub const TITLE_SEARCH_MATCH: &str = "🔍 Select Movie / TV Show Match";

/// Known modal/subwindow titles tracked for position & size persistence.
pub const TRACKED_SUBWINDOW_TITLES: &[&str] = &[
    TITLE_CONFIRM_CANCEL,
    TITLE_CONFIRM_CLEAR,
    TITLE_HELP,
    TITLE_ABOUT,
    TITLE_SEARCH_MATCH,
];

/// Computes the default position for a movable modal window (centered in the current viewport on first open).
pub fn default_centered_pos(ctx: &egui::Context, default_size: [f32; 2]) -> egui::Pos2 {
    let screen = ctx.screen_rect();
    let x = (screen.center().x - default_size[0] * 0.5).max(16.0);
    let y = (screen.center().y - default_size[1] * 0.5).max(16.0);
    egui::pos2(x, y)
}

/// Applies saved `[x, y, width, height]` bounds from `subwindow_rects` (or centered defaults) to an `egui::Window`.
pub fn apply_saved_subwindow_bounds<'a>(
    window: egui::Window<'a>,
    ctx: &egui::Context,
    title: &str,
    fallback_size: [f32; 2],
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
) -> egui::Window<'a> {
    if let Some(&[x, y, w, h]) = subwindow_rects.get(title)
        && x.is_finite()
        && y.is_finite()
        && w >= 120.0
        && h >= 80.0
    {
        window.default_pos([x, y]).default_size([w, h])
    } else {
        window
            .default_pos(default_centered_pos(ctx, fallback_size))
            .default_size(fallback_size)
    }
}

/// Shared tracked-window helper applying saved geometry bounds and standard window chrome.
fn render_tracked_window(
    ctx: &egui::Context,
    title: &str,
    fallback_size: [f32; 2],
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let window = apply_saved_subwindow_bounds(
        egui::Window::new(title).collapsible(false).resizable(true),
        ctx,
        title,
        fallback_size,
        subwindow_rects,
    );
    window.show(ctx, add_contents);
}

/// Shared destructive confirmation dialog template.
#[allow(clippy::too_many_arguments)]
fn render_confirm_dialog(
    ctx: &egui::Context,
    is_open: &mut bool,
    title: &str,
    headline: &str,
    detail: &str,
    dismiss_label: &str,
    confirm_label: &str,
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
    on_confirm: impl FnOnce(),
) {
    if !*is_open {
        return;
    }

    let mut confirmed = false;
    render_tracked_window(ctx, title, [420.0, 150.0], subwindow_rects, |ui| {
        ui.add_space(6.0);
        ui.label(egui::RichText::new(headline).strong());
        ui.label(detail);
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            if ui.button(dismiss_label).clicked() {
                *is_open = false;
            }

            if ui
                .add(egui::Button::new(
                    egui::RichText::new(confirm_label).color(super::super::theme::DANGER_COLOR),
                ))
                .clicked()
            {
                *is_open = false;
                confirmed = true;
            }
        });
        ui.add_space(4.0);
    });

    if confirmed {
        on_confirm();
    }
}

/// Renders a confirmation dialog before cancelling an active rip.
pub fn render_confirm_cancel_dialog(
    ctx: &egui::Context,
    is_open: &mut bool,
    progress_percent: f32,
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
    on_confirm: impl FnOnce(),
) {
    let headline = format!(
        "Ripping is currently {:.1}% complete.",
        progress_percent * 100.0
    );
    render_confirm_dialog(
        ctx,
        is_open,
        TITLE_CONFIRM_CANCEL,
        &headline,
        "Cancelling will terminate the active encoder and delete incomplete files from the destination.",
        "▶ Continue Ripping",
        "⏹ Yes, Cancel Rip",
        subwindow_rects,
        on_confirm,
    );
}

/// Renders a confirmation dialog before clearing rip history records.
pub fn render_confirm_clear_history_dialog(
    ctx: &egui::Context,
    is_open: &mut bool,
    history_count: usize,
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
    on_confirm: impl FnOnce(),
) {
    let headline = format!(
        "Are you sure you want to permanently clear all {} history entries?",
        history_count
    );
    render_confirm_dialog(
        ctx,
        is_open,
        TITLE_CONFIRM_CLEAR,
        &headline,
        "This action removes local record logs but does not delete output video files.",
        "Cancel",
        "🗑 Clear All Records",
        subwindow_rects,
        on_confirm,
    );
}

/// Renders the OMDb/IMDb candidate selection modal and returns the selected IMDb ID if chosen.
pub fn render_search_modal(
    ctx: &egui::Context,
    is_open: &mut bool,
    candidates: &[SearchCandidate],
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
) -> Option<String> {
    if !*is_open {
        return None;
    }

    let mut selected_id = None;
    render_tracked_window(
        ctx,
        TITLE_SEARCH_MATCH,
        [550.0, 380.0],
        subwindow_rects,
        |ui| {
            ui.label("Multiple matches were found on OMDb/IMDb. Select the correct title:");
            ui.separator();

            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for cand in candidates {
                        ui.group(|ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    let year_str =
                                        cand.year.map(|y| format!(" ({})", y)).unwrap_or_default();
                                    let type_str = format!("[{}]", cand.type_field.to_uppercase());
                                    ui.label(
                                        egui::RichText::new(format!("{} {}", cand.title, year_str))
                                            .strong(),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Type: {}  |  IMDb ID: {}",
                                            type_str, cand.imdb_id
                                        ))
                                        .small()
                                        .weak(),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button("Select ▶").clicked() {
                                            selected_id = Some(cand.imdb_id.clone());
                                        }
                                    },
                                );
                            });
                        });
                        ui.add_space(4.0);
                    }
                });

            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    *is_open = false;
                }
            });
        },
    );

    if selected_id.is_some() {
        *is_open = false;
    }
    selected_id
}

/// Renders the Interactive Help & Keyboard Shortcuts guide modal.
pub fn render_help_modal(
    ctx: &egui::Context,
    is_open: &mut bool,
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
) {
    if !*is_open {
        return;
    }

    render_tracked_window(ctx, TITLE_HELP, [540.0, 420.0], subwindow_rects, |ui| {
        ui.heading("DVD Ripper User Guide");
        ui.add_space(6.0);

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.group(|ui| {
                ui.label(egui::RichText::new("🚀 Quick Start in 3 Easy Steps").strong());
                ui.label("1. Select Drive: Insert your DVD and verify the drive dropdown displays your disc.");
                ui.label("2. Identify Content: Enter film name or show title, or click '🔍 Search' to pull OMDb metadata.");
                ui.label("3. Choose Format & Rip: Select Standard (MP4) or MKV, then click '▶ Start Rip'.");
            });

            ui.add_space(6.0);

            ui.group(|ui| {
                ui.label(egui::RichText::new("⌨️ Keyboard Accelerators (Shortcuts)").strong());
                for (shortcut, desc) in [
                    ("Ctrl + R / Enter:", "Start Rip (when prerequisites are met)"),
                    ("Escape:", "Cancel rip prompt or dismiss open dialog"),
                    ("Ctrl + O:", "Open destination folder in File Explorer"),
                    ("Ctrl + F:", "Open OMDb online metadata search"),
                    ("Ctrl + B:", "Browse custom destination directory"),
                    ("F1:", "Open this Help & Keyboard Shortcuts dialog"),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(shortcut).monospace());
                        ui.label(desc);
                    });
                }
            });

            ui.add_space(6.0);

            ui.group(|ui| {
                ui.label(egui::RichText::new("📖 Plain-English Glossary of Media Terms").strong());
                ui.label("• Deinterlacing (bwdif/yadif): Removes horizontal 'comb' lines common in broadcast TV recordings and older interlaced DVDs.");
                ui.label("• Transcoding: Re-encodes MPEG-2 video into high-efficiency H.264/HEVC/AV1, reducing 8GB discs to ~1.5GB with zero perceptible quality loss.");
                ui.label("• Stream Copy: Losslessly remuxes original MPEG-2 video into MKV without re-encoding, taking only ~3-5 minutes.");
                ui.label("• Audio Normalization (EBU R128): Adjusts audio loudness to standard levels so quiet dialogue and loud explosions are balanced.");
                ui.label("• 1:1 ISO Dump: Bit-for-bit disc archive including original DVD menus, extra features, and raw VOB streams.");
            });
        });

        ui.add_space(8.0);
        if ui.button("Close Guide").clicked() {
            *is_open = false;
        }
    });
}

/// Renders the About modal window.
pub fn render_about_modal(
    ctx: &egui::Context,
    is_open: &mut bool,
    ffmpeg_path: &str,
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
) {
    if !*is_open {
        return;
    }

    render_tracked_window(ctx, TITLE_ABOUT, [440.0, 260.0], subwindow_rects, |ui| {
        ui.add_space(4.0);
        ui.heading("📀 DVD Ripper Desktop Utility");
        ui.label(egui::RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).weak());
        ui.add_space(8.0);

        ui.label("A fast, portable DVD backup utility written in Rust.");
        ui.label("Features automated transcoding, TV box set episode sequencing,");
        ui.label("and online IMDb/OMDb metadata matching.");
        ui.add_space(8.0);

        ui.label(egui::RichText::new("License: MIT OR Apache-2.0").small());
        ui.label(
            egui::RichText::new(format!("FFmpeg Path: {}", ffmpeg_path))
                .monospace()
                .small(),
        );
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            ui.hyperlink_to(
                "🌐 GitHub Repository",
                "https://github.com/clockworkengineer/dvd-ripper",
            );
            ui.separator();
            ui.hyperlink_to("☕ Buy Me a Coffee", "https://buymeacoffee.com/roberttizz1");
        });

        ui.add_space(10.0);
        if ui.button("Close").clicked() {
            *is_open = false;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_headless_render_dialogs() {
        let ctx = egui::Context::default();

        // 1. All closed
        let mut cancel_open = false;
        let mut clear_open = false;
        let mut help_open = false;
        let mut about_open = false;

        let rects = BTreeMap::new();
        let _ = ctx.run(Default::default(), |ctx| {
            render_confirm_cancel_dialog(ctx, &mut cancel_open, 0.45, &rects, || {});
            render_confirm_clear_history_dialog(ctx, &mut clear_open, 5, &rects, || {});
            render_help_modal(ctx, &mut help_open, &rects);
            render_about_modal(ctx, &mut about_open, "ffmpeg", &rects);
        });

        // 2. All open
        cancel_open = true;
        clear_open = true;
        help_open = true;
        about_open = true;

        let mut confirmed_cancel = false;
        let mut confirmed_clear = false;

        let _ = ctx.run(Default::default(), |ctx| {
            render_confirm_cancel_dialog(ctx, &mut cancel_open, 0.75, &rects, || {
                confirmed_cancel = true;
            });
            render_confirm_clear_history_dialog(ctx, &mut clear_open, 10, &rects, || {
                confirmed_clear = true;
            });
            render_help_modal(ctx, &mut help_open, &rects);
            render_about_modal(ctx, &mut about_open, "ffmpeg", &rects);
        });

        assert!(!confirmed_cancel); // Click not simulated, but UI code executed
        assert!(!confirmed_clear);
    }
}
