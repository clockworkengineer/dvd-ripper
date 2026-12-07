//! TV Series season box set multi-episode batch ripper tab.
//! Follows Jakob Nielsen's Heuristic #2 (Match Real World), #6 (Recognition), and #7 (Efficiency).

use super::super::components::{
    DiscViewContext, RipPreflightInput, render_cancel_rip_button, render_disc_format_pill,
    render_dvd_only_button, render_engine_selector, render_inline_help_icon,
    render_primary_action_button, validate_rip_preflight_ext,
};
use super::super::theme;
use crate::domain::entities::disc::TvEpisodeInfo;
use eframe::egui;
use std::collections::{HashMap, HashSet};

/// Borrowed state slice rendered by the TV Series batch extraction tab.
pub struct TvTabState<'a> {
    /// Active ripping/transcoding engine identifier.
    pub engine: &'a mut String,
    /// Selected optical drive path or `"auto"`.
    pub input_drive: &'a str,
    /// Destination root directory path.
    pub out_dir: &'a str,
    /// Cached free disk space in GiB for pre-flight validation.
    pub cached_free_disk_gb: Option<f64>,
    /// Minimum free disk space threshold in GiB.
    pub min_free_gb: u64,
    /// TV series title used for naming and metadata lookup.
    pub show_name: &'a mut String,
    /// Season number assigned to episodes extracted from the disc.
    pub season_number: &'a mut u32,
    /// Starting episode number for the first detected episode on the disc.
    pub start_episode: &'a mut u32,
    /// Optional inclusive ending episode number limiting the batch range.
    pub end_episode: &'a mut Option<u32>,
    /// Whether automatic multi-disc boxset episode numbering is enabled.
    pub auto_boxset: &'a mut bool,
    /// Whether all detected episodes in range should be ripped sequentially.
    pub all_episodes: &'a mut bool,
    /// Slice of candidate episode titles discovered on the current disc.
    pub detected_episodes: &'a [TvEpisodeInfo],
    /// Set of disc title numbers already completed during this session or found on disk/history.
    pub completed_episodes: &'a HashSet<u32>,
    /// Disc title number currently being ripped, if any.
    pub current_ripping_title: Option<u32>,
    /// Cached preview thumbnails keyed by disc title number.
    pub title_thumbnails: &'a HashMap<u32, (Vec<u8>, Option<egui::TextureHandle>)>,
}

/// Typed user actions emitted by the TV Series tab.
#[derive(Debug, Default)]
pub struct TvTabOutcome {
    /// Indicates that the show name, season, or episode range changed and episode labels should refresh.
    pub range_changed: bool,
    /// Indicates the user requested scanning the disc for TV episode titles.
    pub scan_disc: bool,
    /// Optional disc title number for which the user requested a preview thumbnail.
    pub preview_thumb: Option<u32>,
    /// Indicates the user triggered batch ripping of the selected episodes.
    pub start_batch_rip: bool,
    /// Indicates the user requested cancellation of the active rip.
    pub cancel_rip: bool,
}

#[derive(Clone, Copy)]
enum EpisodeRowStatus {
    Done,
    Ripping,
    Queued,
    Excluded,
}

impl EpisodeRowStatus {
    fn badge(self) -> (&'static str, egui::Color32, &'static str, bool) {
        match self {
            Self::Done => (
                "✅ Done",
                theme::SUCCESS_COLOR,
                "Episode successfully ripped",
                true,
            ),
            Self::Ripping => (
                "⏳ Ripping...",
                theme::ACCENT_COLOR,
                "Currently extracting and encoding this episode",
                true,
            ),
            Self::Queued => (
                "✓ Queued",
                theme::QUEUED_COLOR,
                "Queued to rip in this batch",
                true,
            ),
            Self::Excluded => (
                "✗ Excluded",
                theme::MUTED_TEXT,
                "Excluded (outside Start-End range)",
                false,
            ),
        }
    }

    fn format_episode_text(self, ep: &TvEpisodeInfo) -> egui::RichText {
        let base = format!(
            "• {} (Title #{}, {:.0} mins)",
            ep.formatted_name,
            ep.title_num,
            ep.duration_secs / 60.0
        );
        match self {
            Self::Done => egui::RichText::new(format!("{} [Done]", base))
                .small()
                .color(theme::SUCCESS_COLOR)
                .strong(),
            Self::Ripping => egui::RichText::new(format!("{} [Ripping...]", base))
                .small()
                .color(theme::ACCENT_COLOR)
                .strong(),
            Self::Queued => egui::RichText::new(base).small(),
            Self::Excluded => egui::RichText::new(format!("{} [Excluded]", base))
                .small()
                .strikethrough()
                .color(theme::MUTED_TEXT),
        }
    }
}

/// Renders the TV Series batch extraction tab and returns triggered user actions.
pub fn render_tv_tab(
    ui: &mut egui::Ui,
    disc_ctx: &DiscViewContext<'_>,
    state: &mut TvTabState<'_>,
    is_busy: bool,
) -> TvTabOutcome {
    let mut outcome = TvTabOutcome::default();
    let disc_format = disc_ctx.format;
    let disc_is_encrypted = disc_ctx.is_encrypted;
    let engine_switch_notice = disc_ctx.engine_switch_notice;

    ui.group(|ui| {
        ui.horizontal(|ui| {
            ui.heading("📺 TV Series Box Set Extraction");
            render_disc_format_pill(ui, disc_format, disc_is_encrypted);
        });
        ui.label("Automatically discovers episodic titles, strips menu loops, and sequences multi-disc box sets.");
        ui.add_space(6.0);

        let default_end = if !state.detected_episodes.is_empty() {
            *state.start_episode + state.detected_episodes.len() as u32 - 1
        } else {
            *state.start_episode
        };
        let effective_end = state.end_episode.unwrap_or(default_end);
        let included_count = state
            .detected_episodes
            .iter()
            .filter(|ep| ep.episode_num >= *state.start_episode && ep.episode_num <= effective_end)
            .count();

        ui.add_enabled_ui(!is_busy, |ui| {
            ui.group(|ui| {
                ui.label(egui::RichText::new("1. Series Metadata & Episode Range").strong());
                ui.horizontal(|ui| {
                    ui.label("Show Title:");
                    if ui
                        .add(
                            egui::TextEdit::singleline(state.show_name)
                                .hint_text("e.g. The Office")
                                .desired_width(180.0),
                        )
                        .changed()
                    {
                        outcome.range_changed = true;
                    }

                    ui.label("Season #:");
                    if ui
                        .add(egui::DragValue::new(state.season_number).range(1..=99))
                        .changed()
                    {
                        outcome.range_changed = true;
                    }

                    ui.label("Start Ep #:");
                    if ui
                        .add(egui::DragValue::new(state.start_episode).range(1..=99))
                        .on_hover_text("Starting episode number for this disc")
                        .changed()
                    {
                        *state.end_episode = None;
                        outcome.range_changed = true;
                    }

                    ui.label("End Ep #:");
                    let mut current_end = state.end_episode.unwrap_or(default_end);
                    if ui
                        .add(egui::DragValue::new(&mut current_end).range(*state.start_episode..=99))
                        .on_hover_text("Ending episode number to extract from this disc")
                        .changed()
                    {
                        *state.end_episode = Some(current_end);
                        outcome.range_changed = true;
                    }

                    let eff_end = state.end_episode.unwrap_or(default_end);
                    let count = eff_end.saturating_sub(*state.start_episode) + 1;
                    ui.label(
                        egui::RichText::new(format!(
                            "(S{:02}E{:02}..S{:02}E{:02} • {} eps)",
                            state.season_number,
                            state.start_episode,
                            state.season_number,
                            eff_end,
                            count
                        ))
                        .small()
                        .strong()
                        .color(theme::ACCENT_COLOR),
                    );
                });

                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.checkbox(state.auto_boxset, "📦 Auto BoxSet Mode").on_hover_text(
                        "Automatically remembers the last ripped episode number and increments across discs",
                    );
                    render_inline_help_icon(
                        ui,
                        "Auto BoxSet Mode saves your progress after each disc so Disc 2 automatically starts at Episode 5 (no manual counting).",
                    );

                    ui.checkbox(state.all_episodes, "Extract All Discovered Episodes")
                        .on_hover_text(
                            "Rips every detected episodic title sequentially without manual confirmation",
                        );

                    if ui
                        .add_enabled(!is_busy, egui::Button::new("🔍 Scan Disc for Episodes"))
                        .on_hover_text("Probes disc titles and clusters episodes by median duration")
                        .clicked()
                    {
                        outcome.scan_disc = true;
                    }
                });

                ui.add_space(4.0);
                let _ = render_engine_selector(
                    ui,
                    state.engine,
                    disc_format,
                    disc_is_encrypted,
                    engine_switch_notice,
                );
            });

            ui.add_space(8.0);

            let done_count = state
                .detected_episodes
                .iter()
                .filter(|ep| state.completed_episodes.contains(&ep.title_num))
                .count();

            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "2. Discovered Episode Tracks ({})",
                            state.detected_episodes.len()
                        ))
                        .strong(),
                    );
                    if !state.detected_episodes.is_empty() {
                        ui.label(
                            egui::RichText::new(format!(
                                "• Selected: {} / {}",
                                included_count,
                                state.detected_episodes.len()
                            ))
                            .small()
                            .color(if included_count > 0 {
                                theme::ACCENT_COLOR
                            } else {
                                theme::DANGER_COLOR
                            }),
                        );
                        if done_count > 0 {
                            ui.label(
                                egui::RichText::new(format!(
                                    "• Done: {} / {}",
                                    done_count,
                                    state.detected_episodes.len()
                                ))
                                .small()
                                .strong()
                                .color(theme::SUCCESS_COLOR),
                            );
                        }
                    }
                });

                if state.detected_episodes.is_empty() {
                    ui.label(
                        egui::RichText::new(
                            "No episodic tracks identified yet. Click 'Scan Disc for Episodes' above.",
                        )
                        .weak()
                        .italics()
                        .small(),
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("tv_tab_episodes_scroll")
                        .max_height(200.0)
                        .show(ui, |ui| {
                            for ep in state.detected_episodes {
                                let status = if state.completed_episodes.contains(&ep.title_num) {
                                    EpisodeRowStatus::Done
                                } else if is_busy && state.current_ripping_title == Some(ep.title_num) {
                                    EpisodeRowStatus::Ripping
                                } else if ep.episode_num >= *state.start_episode
                                    && ep.episode_num <= effective_end
                                {
                                    EpisodeRowStatus::Queued
                                } else {
                                    EpisodeRowStatus::Excluded
                                };

                                ui.horizontal(|ui| {
                                    let (badge_txt, badge_color, badge_tip, is_strong) =
                                        status.badge();
                                    let mut rich = egui::RichText::new(badge_txt).color(badge_color);
                                    rich = if is_strong { rich.strong() } else { rich.weak() };
                                    ui.label(rich).on_hover_text(badge_tip);

                                    if let Some((_, Some(texture))) =
                                        state.title_thumbnails.get(&ep.title_num)
                                    {
                                        ui.add(
                                            egui::Image::new(texture)
                                                .max_height(24.0)
                                                .rounding(2.0),
                                        );
                                    } else if render_dvd_only_button(
                                        ui,
                                        egui::Button::new("📸").small(),
                                        disc_format.is_bluray(),
                                        "DVD-Video only: thumbnail preview uses FFmpeg's dvdvideo demuxer.",
                                        "Capture visual thumbnail preview",
                                    ) {
                                        outcome.preview_thumb = Some(ep.title_num);
                                    }

                                    ui.label(status.format_episode_text(ep));
                                });
                            }
                        });
                }
            });
        });

        ui.add_space(10.0);

        if is_busy {
            if render_cancel_rip_button(
                ui,
                220.0,
                "Abort the active batch ripping operation (Esc)",
            ) {
                outcome.cancel_rip = true;
            }
        } else {
            let mut preflight_errs = match validate_rip_preflight_ext(&RipPreflightInput {
                drive: state.input_drive,
                is_iso: false,
                is_tv: true,
                title: state.show_name,
                year: "",
                out_dir: state.out_dir,
                engine: state.engine,
                disc_format,
                is_encrypted: disc_is_encrypted,
                cached_free_disk_gb: state.cached_free_disk_gb,
                min_free_gb: state.min_free_gb,
                start_chapter: None,
                end_chapter: None,
            }) {
                Ok(()) => Vec::new(),
                Err(e) => e,
            };
            if state.detected_episodes.is_empty() {
                preflight_errs
                    .push("Click 'Scan Disc for Episodes' to discover episode tracks first.".to_string());
            } else if included_count == 0 {
                preflight_errs.push(
                    "No episodes fall within the specified Start-End episode range.".to_string(),
                );
            }

            let can_rip = preflight_errs.is_empty();
            let btn_text =
                if included_count > 0 && included_count < state.detected_episodes.len() {
                    format!(
                        "▶ Batch Rip Episodes (S{:02}E{:02}..S{:02}E{:02} • {} tracks)",
                        state.season_number,
                        state.start_episode,
                        state.season_number,
                        effective_end,
                        included_count
                    )
                } else {
                    format!(
                        "▶ Batch Rip All Episodes ({} tracks)",
                        state.detected_episodes.len()
                    )
                };
            let disabled_tip = (!can_rip).then(|| {
                format!(
                    "⚠️ Prerequisites incomplete:\n• {}",
                    preflight_errs.join("\n• ")
                )
            });

            if render_primary_action_button(
                ui,
                &btn_text,
                can_rip,
                theme::ACCENT_COLOR,
                220.0,
                Some("Start ripping all selected TV episodes sequentially"),
                disabled_tip.as_deref(),
            ) {
                outcome.start_batch_rip = true;
            }
        }
    });

    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_tv_tab_headless() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut show_name = "Lost".to_string();
                let mut engine = "auto".to_string();
                let mut season = 1;
                let mut start_ep = 1;
                let mut end_ep = Some(4);
                let mut auto_boxset = true;
                let mut all_episodes = true;
                let title_thumbnails = HashMap::new();
                let mut completed = HashSet::new();
                completed.insert(1);

                let dvd_ctx = DiscViewContext::new(
                    crate::domain::entities::disc::OpticalDiscFormat::DvdVideo,
                    None,
                    "D:\\",
                    false,
                    None,
                );
                let mut empty_state = TvTabState {
                    engine: &mut engine,
                    input_drive: "D:\\",
                    out_dir: "C:\\Videos",
                    cached_free_disk_gb: Some(100.0),
                    min_free_gb: 10,
                    show_name: &mut show_name,
                    season_number: &mut season,
                    start_episode: &mut start_ep,
                    end_episode: &mut end_ep,
                    auto_boxset: &mut auto_boxset,
                    all_episodes: &mut all_episodes,
                    detected_episodes: &[],
                    completed_episodes: &completed,
                    current_ripping_title: None,
                    title_thumbnails: &title_thumbnails,
                };
                let _ = render_tv_tab(ui, &dvd_ctx, &mut empty_state, false);

                let episodes = vec![
                    TvEpisodeInfo {
                        title_num: 1,
                        episode_num: 1,
                        formatted_name: "Lost - S01E01".to_string(),
                        duration_secs: 2520.0,
                    },
                    TvEpisodeInfo {
                        title_num: 2,
                        episode_num: 2,
                        formatted_name: "Lost - S01E02".to_string(),
                        duration_secs: 2580.0,
                    },
                    TvEpisodeInfo {
                        title_num: 3,
                        episode_num: 5,
                        formatted_name: "Lost - S01E05".to_string(),
                        duration_secs: 2500.0,
                    },
                ];
                let bd_ctx = DiscViewContext::new(
                    crate::domain::entities::disc::OpticalDiscFormat::BluRay,
                    Some("LOST_S1_BD"),
                    "D:\\",
                    true,
                    None,
                );
                let mut busy_state = TvTabState {
                    engine: &mut engine,
                    input_drive: "D:\\",
                    out_dir: "C:\\Videos",
                    cached_free_disk_gb: Some(100.0),
                    min_free_gb: 10,
                    show_name: &mut show_name,
                    season_number: &mut season,
                    start_episode: &mut start_ep,
                    end_episode: &mut end_ep,
                    auto_boxset: &mut auto_boxset,
                    all_episodes: &mut all_episodes,
                    detected_episodes: &episodes,
                    completed_episodes: &completed,
                    current_ripping_title: Some(2),
                    title_thumbnails: &title_thumbnails,
                };
                let _ = render_tv_tab(ui, &bd_ctx, &mut busy_state, true);
            });
        });
    }
}
