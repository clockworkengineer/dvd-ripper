//! Modal dialogs and user assistance overlays.
//! Follows Jakob Nielsen's Heuristic #3 (User Control & Freedom) and #10 (Help & Documentation).

use crate::domain::entities::SearchCandidate;
use eframe::egui;
use std::collections::BTreeMap;

/// Window title for the rip cancellation confirmation modal.
pub const TITLE_CONFIRM_CANCEL: &str = "⚠️ Confirm Operation Cancellation";
/// Window title for the clear-history confirmation modal.
pub const TITLE_CONFIRM_CLEAR: &str = "🗑 Confirm Clear History";
/// Window title for the clear-job-queue confirmation modal.
pub const TITLE_CONFIRM_CLEAR_QUEUE: &str = "🗑 Confirm Clear Job Queue";
/// Window title for the factory-defaults reset confirmation modal.
pub const TITLE_CONFIRM_RESET_SETTINGS: &str = "↺ Confirm Factory Defaults Reset";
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
    TITLE_CONFIRM_CLEAR_QUEUE,
    TITLE_CONFIRM_RESET_SETTINGS,
    TITLE_HELP,
    TITLE_ABOUT,
    TITLE_SEARCH_MATCH,
];

/// Renders a semi-transparent backdrop scrim beneath open modals so background controls cannot be
/// accidentally clicked (Nielsen Heuristic #3 & #5). Returns `true` if the scrim itself was clicked.
pub fn render_modal_scrim(ctx: &egui::Context) -> bool {
    let screen = ctx.screen_rect();
    let mut clicked = false;
    egui::Area::new(egui::Id::new("dvd_ripper_modal_backdrop_scrim"))
        .fixed_pos(screen.min)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(135));
            clicked = resp.clicked();
        });
    clicked
}

/// Summary of detected external tool availability displayed in the About diagnostics modal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToolAvailabilitySnapshot {
    /// Whether `ffmpeg` is available.
    pub ffmpeg: bool,
    /// Whether `HandBrakeCLI` is available.
    pub handbrake: bool,
    /// Whether `makemkvcon` is available.
    pub makemkv: bool,
    /// Whether `tesseract` OCR is available.
    pub tesseract: bool,
}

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
        egui::Window::new(title)
            .collapsible(false)
            .resizable(true)
            .order(egui::Order::Foreground),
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

/// Renders a confirmation dialog before clearing all queued batch jobs.
pub fn render_confirm_clear_queue_dialog(
    ctx: &egui::Context,
    is_open: &mut bool,
    job_count: usize,
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
    on_confirm: impl FnOnce(),
) {
    let headline = format!("Remove all {} queued jobs from the batch queue?", job_count);
    render_confirm_dialog(
        ctx,
        is_open,
        TITLE_CONFIRM_CLEAR_QUEUE,
        &headline,
        "You can immediately restore cleared jobs using the Undo banner (Ctrl+Z).",
        "Keep Queue",
        "🗑 Clear Queue",
        subwindow_rects,
        on_confirm,
    );
}

/// Renders a confirmation dialog before resetting all application settings to factory defaults.
pub fn render_confirm_reset_settings_dialog(
    ctx: &egui::Context,
    is_open: &mut bool,
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
    on_confirm: impl FnOnce(),
) {
    render_confirm_dialog(
        ctx,
        is_open,
        TITLE_CONFIRM_RESET_SETTINGS,
        "Restore all application settings to factory defaults?",
        "Your engine paths, encoding defaults, and webhook URL will be reset (ripping history and saved videos are untouched). You can undo immediately afterward.",
        "Keep Settings",
        "↺ Reset Defaults",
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

/// Task-oriented help sections searchable inside the Help modal (Nielsen Heuristic #10).
pub const HELP_TASK_GUIDES: &[(&str, &str)] = &[
    (
        "Rip a Movie (DVD or Blu-ray)",
        "1. Insert your DVD or Blu-ray and verify the header pill displays the disc format.\n\
         2. Enter the title or click '🔍 Match Title Online' to pull poster artwork, year, and runtime.\n\
         3. Choose a destination folder and quality profile (Standard MP4 or Archival MKV), then click '▶ Rip'.",
    ),
    (
        "Rip a TV Box Set",
        "1. Switch to '📺 TV Box Sets' (Ctrl+2) and enter the series title and season number.\n\
         2. Click '🔍 Scan Disc for Episodes' to automatically cluster episode tracks and skip Play-All loops.\n\
         3. Enable 'Auto BoxSet Mode' to automatically increment episode numbers across discs, then click Batch Rip.",
    ),
    (
        "Batch Queue & Fast-Spool to SSD",
        "1. Configure a disc and click '➕ Add to Queue' (Ctrl+Q).\n\
         2. Open '📋 Job Queue' (Ctrl+3) and enable 'Fast-Spool to SSD' to read discs at full drive speed (~5 min) and eject immediately while encoding runs in the background.",
    ),
    (
        "1:1 Archival ISO Image",
        "Enable '1:1 Archival ISO Dump' on the Rip Disc tab to save an exact bit-for-bit image with original menus, extras, and two-pass bad-sector recovery.",
    ),
];

/// Keyboard shortcuts table displayed and searched in the Help modal.
pub const HELP_SHORTCUTS: &[(&str, &str)] = &[
    (
        "Ctrl + 1 .. 6:",
        "Switch between Rip, TV Box Sets, Job Queue, Benchmark, History, and Settings",
    ),
    (
        "Ctrl + R / Enter:",
        "Start Rip on the Rip tab (when not typing in a field and prerequisites pass)",
    ),
    (
        "Escape:",
        "Dismiss open modal or open cancellation confirmation while ripping",
    ),
    ("F5:", "Re-scan optical drive for inserted media"),
    (
        "Ctrl + F:",
        "Match title online (Rip/TV tabs) or focus record filter (History tab)",
    ),
    (
        "Ctrl + O:",
        "Open destination folder in File Explorer / Finder",
    ),
    ("Ctrl + B:", "Browse custom destination directory"),
    (
        "Ctrl + Q:",
        "Add current disc configuration to the Job Queue",
    ),
    (
        "Ctrl + Z:",
        "Undo the most recent queue removal or settings reset",
    ),
    (
        "Ctrl + Shift + A:",
        "Toggle between Simple Mode and Advanced Mode",
    ),
    (
        "F1:",
        "Open this Help & Keyboard Shortcuts guide (available even while ripping)",
    ),
];

/// Plain-English glossary entries searchable in the Help modal.
pub const HELP_GLOSSARY: &[(&str, &str)] = &[
    (
        "Deinterlacing (bwdif/yadif)",
        "Removes horizontal 'comb' lines common in broadcast TV recordings and older interlaced DVDs.",
    ),
    (
        "Transcoding (H.264 / HEVC / AV1)",
        "Compresses MPEG-2/BDMV video into modern formats, shrinking 8GB discs to ~1.5GB with negligible visual loss.",
    ),
    (
        "Stream Copy / Archival MKV",
        "Losslessly remuxes original video streams without re-encoding, finishing in ~3–5 minutes.",
    ),
    (
        "Audio Normalization (EBU R128 / LUFS)",
        "Balances quiet dialogue and loud action scenes to a consistent broadcast/streaming loudness target.",
    ),
    (
        "1:1 ISO Dump",
        "Bit-for-bit disc archive preserving menus, bonus features, and raw sector structure.",
    ),
    (
        "Auto-Crop Black Bars",
        "Samples multiple points in the video to remove letterbox or pillarbox black borders automatically.",
    ),
    (
        "Inverse Telecine (IVTC)",
        "Restores 29.97fps telecined NTSC film DVDs back to smooth 23.976fps progressive video.",
    ),
    (
        "Quality Factor (CRF) & Auto-CRF (SSIM)",
        "Lower CRF means higher visual quality and larger files (18–22 is typical). Auto-CRF probes samples to hit 98% perceptual similarity.",
    ),
    (
        "Blu-ray AACS & MakeMKV",
        "Commercial Blu-ray discs use AACS/BD+ encryption. Select Auto, MakeMKV, or MakeMKV + FFmpeg with MakeMKV installed.",
    ),
];

/// Troubleshooting FAQ entries searchable in the Help modal.
pub const HELP_TROUBLESHOOTING: &[(&str, &str)] = &[
    (
        "Encrypted Blu-ray or DVD fails to rip",
        "Install MakeMKV and choose Auto or MakeMKV + FFmpeg. For DVDs with FFmpeg directly, install libdvdcss.",
    ),
    (
        "Wrong main movie title selected (playlist obfuscation)",
        "In Advanced Mode, inspect alternate Title # entries with '📸 Preview' or use MakeMKV/Auto engine.",
    ),
    (
        "Not enough free disk space warning",
        "DVDs require ~10 GB and Blu-rays ~45 GB. Click '📂 Change Folder' or adjust the Disk Guard limit in Settings.",
    ),
    (
        "Slow rip speed or drive noise",
        "Run the 10s Benchmark tab to check drive health, inspect the disc for smudges, or configure acoustic profile via CLI/Web Dashboard.",
    ),
];

/// Filters a `(heading, body)` help slice by case-insensitive substring query.
#[must_use]
pub fn filter_help_entries<'a>(
    entries: &'a [(&'a str, &'a str)],
    query: &str,
) -> Vec<(&'a str, &'a str)> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return entries.to_vec();
    }
    entries
        .iter()
        .copied()
        .filter(|(title, body)| {
            title.to_ascii_lowercase().contains(&q) || body.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

/// Renders the searchable Interactive Help, Task Guides, Glossary & Keyboard Shortcuts modal
/// (Nielsen Heuristic #10).
pub fn render_help_modal_searchable(
    ctx: &egui::Context,
    is_open: &mut bool,
    search_query: &mut String,
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
) {
    if !*is_open {
        return;
    }

    render_tracked_window(ctx, TITLE_HELP, [580.0, 480.0], subwindow_rects, |ui| {
        ui.heading("DVD & Blu-ray Ripper User Guide");
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.label("🔍 Search Help:");
            ui.add(
                egui::TextEdit::singleline(search_query)
                    .hint_text("Filter guides, shortcuts, terms, or troubleshooting...")
                    .desired_width(340.0),
            );
            if !search_query.is_empty()
                && ui
                    .small_button("✖")
                    .on_hover_text("Clear search filter")
                    .clicked()
            {
                search_query.clear();
            }
        });

        ui.add_space(6.0);

        let tasks = filter_help_entries(HELP_TASK_GUIDES, search_query);
        let shortcuts = filter_help_entries(HELP_SHORTCUTS, search_query);
        let glossary = filter_help_entries(HELP_GLOSSARY, search_query);
        let faq = filter_help_entries(HELP_TROUBLESHOOTING, search_query);
        let total_matches = tasks.len() + shortcuts.len() + glossary.len() + faq.len();

        egui::ScrollArea::vertical()
            .id_salt("help_modal_scroll")
            .max_height(355.0)
            .show(ui, |ui| {
                if total_matches == 0 {
                    ui.label(
                        egui::RichText::new(format!(
                            "No help topics match '{}'. Try searching for 'Blu-ray', 'shortcut', 'CRF', or 'space'.",
                            search_query.trim()
                        ))
                        .italics()
                        .weak(),
                    );
                }

                if !tasks.is_empty() {
                    ui.group(|ui| {
                        ui.label(egui::RichText::new("🚀 Step-by-Step Task Guides").strong());
                        for (title, body) in tasks {
                            ui.add_space(3.0);
                            ui.label(egui::RichText::new(title).strong().small());
                            ui.label(egui::RichText::new(body).small());
                        }
                    });
                    ui.add_space(6.0);
                }

                if !shortcuts.is_empty() {
                    ui.group(|ui| {
                        ui.label(egui::RichText::new("⌨️ Keyboard Accelerators (Shortcuts)").strong());
                        for (shortcut, desc) in shortcuts {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(egui::RichText::new(shortcut).monospace().small());
                                ui.label(egui::RichText::new(desc).small());
                            });
                        }
                    });
                    ui.add_space(6.0);
                }

                if !glossary.is_empty() {
                    ui.group(|ui| {
                        ui.label(
                            egui::RichText::new("📖 Plain-English Glossary of Media Terms").strong(),
                        );
                        for (term, def) in glossary {
                            ui.label(
                                egui::RichText::new(format!("• {}: {}", term, def)).small(),
                            );
                        }
                    });
                    ui.add_space(6.0);
                }

                if !faq.is_empty() {
                    ui.group(|ui| {
                        ui.label(egui::RichText::new("🛠️ Troubleshooting FAQ").strong());
                        for (problem, fix) in faq {
                            ui.add_space(2.0);
                            ui.label(egui::RichText::new(format!("Q: {}", problem)).strong().small());
                            ui.label(egui::RichText::new(format!("A: {}", fix)).small());
                        }
                    });
                }
            });

        ui.add_space(8.0);
        if ui.button("Close Guide (Esc)").clicked() {
            *is_open = false;
        }
    });
}

/// Renders the Interactive Help & Keyboard Shortcuts guide modal (backward-compatible wrapper).
pub fn render_help_modal(
    ctx: &egui::Context,
    is_open: &mut bool,
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
) {
    let mut empty = String::new();
    render_help_modal_searchable(ctx, is_open, &mut empty, subwindow_rects);
}

/// Renders the About modal window with tool availability diagnostics and clipboard export.
pub fn render_about_modal_with_diagnostics(
    ctx: &egui::Context,
    is_open: &mut bool,
    ffmpeg_path: &str,
    tools: ToolAvailabilitySnapshot,
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
) {
    if !*is_open {
        return;
    }

    render_tracked_window(ctx, TITLE_ABOUT, [460.0, 320.0], subwindow_rects, |ui| {
        ui.add_space(4.0);
        ui.heading("📀 DVD & Blu-ray Ripper Desktop Utility");
        ui.label(egui::RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).weak());
        ui.add_space(6.0);

        ui.label("A fast, portable optical media backup utility written in Rust.");
        ui.label("Features DVD/Blu-ray/Audio CD extraction, TV box set sequencing,");
        ui.label("batch fast-spooling, and online metadata matching.");
        ui.add_space(8.0);

        ui.group(|ui| {
            ui.label(
                egui::RichText::new("🧰 Detected External Tools")
                    .strong()
                    .small(),
            );
            for (name, ok) in [
                ("FFmpeg", tools.ffmpeg),
                ("HandBrakeCLI", tools.handbrake),
                ("MakeMKV (makemkvcon)", tools.makemkv),
                ("Tesseract OCR", tools.tesseract),
            ] {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("{}:", name)).small());
                    super::form_widgets::render_tool_status_badge(ui, ok, name);
                });
            }
            ui.label(
                egui::RichText::new(format!("FFmpeg Path: {}", ffmpeg_path))
                    .monospace()
                    .small()
                    .weak(),
            );
        });

        ui.add_space(6.0);
        ui.label(egui::RichText::new("License: MIT OR Apache-2.0").small());
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            ui.hyperlink_to(
                "🌐 GitHub Repository",
                "https://github.com/clockworkengineer/dvd-ripper",
            );
            ui.separator();
            ui.hyperlink_to("☕ Buy Me a Coffee", "https://buymeacoffee.com/roberttizz1");
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .button("📋 Copy Diagnostics")
                .on_hover_text("Copy version, OS, and detected tool summary to clipboard")
                .clicked()
            {
                let summary = format!(
                    "dvd-ripper v{} ({} {})\nFFmpeg ({}): {}\nHandBrakeCLI: {}\nMakeMKV: {}\nTesseract: {}",
                    env!("CARGO_PKG_VERSION"),
                    std::env::consts::OS,
                    std::env::consts::ARCH,
                    ffmpeg_path,
                    if tools.ffmpeg { "found" } else { "missing" },
                    if tools.handbrake { "found" } else { "missing" },
                    if tools.makemkv { "found" } else { "missing" },
                    if tools.tesseract { "found" } else { "missing" },
                );
                ui.output_mut(|o| o.copied_text = summary);
            }
            if ui.button("Close").clicked() {
                *is_open = false;
            }
        });
    });
}

/// Renders the About modal window (backward-compatible wrapper).
pub fn render_about_modal(
    ctx: &egui::Context,
    is_open: &mut bool,
    ffmpeg_path: &str,
    subwindow_rects: &BTreeMap<String, [f32; 4]>,
) {
    render_about_modal_with_diagnostics(
        ctx,
        is_open,
        ffmpeg_path,
        ToolAvailabilitySnapshot::default(),
        subwindow_rects,
    );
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

    #[test]
    fn test_filter_help_entries_and_new_modals_headless() {
        assert_eq!(
            filter_help_entries(HELP_SHORTCUTS, "").len(),
            HELP_SHORTCUTS.len()
        );
        let matches = filter_help_entries(HELP_GLOSSARY, "deinterlacing");
        assert_eq!(matches.len(), 1);
        assert!(matches[0].0.contains("Deinterlacing"));
        assert!(filter_help_entries(HELP_TROUBLESHOOTING, "zzzz-no-match").is_empty());

        let ctx = egui::Context::default();
        let rects = BTreeMap::new();
        let mut clear_q_open = true;
        let mut reset_open = true;
        let mut help_open = true;
        let mut about_open = true;
        let mut query = "bluray".to_string();
        let tools = ToolAvailabilitySnapshot {
            ffmpeg: true,
            handbrake: false,
            makemkv: true,
            tesseract: false,
        };
        let _ = ctx.run(Default::default(), |ctx| {
            let _ = render_modal_scrim(ctx);
            render_confirm_clear_queue_dialog(ctx, &mut clear_q_open, 3, &rects, || {});
            render_confirm_reset_settings_dialog(ctx, &mut reset_open, &rects, || {});
            render_help_modal_searchable(ctx, &mut help_open, &mut query, &rects);
            render_about_modal_with_diagnostics(ctx, &mut about_open, "ffmpeg", tools, &rects);
        });
    }
}
