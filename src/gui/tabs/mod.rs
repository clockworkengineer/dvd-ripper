//! Tab navigation router and active view definitions.
//! Follows Jakob Nielsen's Heuristic #7 (Flexibility & Efficiency) and #8 (Aesthetic & Minimalist Design).

pub mod benchmark_tab;
pub mod history_tab;
pub mod queue_tab;
pub mod rip_tab;
pub mod settings_tab;
pub mod tv_tab;

use eframe::egui;

/// Active top-level workflow tab in the GUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveTab {
    /// Primary single-title movie and 1:1 ISO extraction workflow tab.
    #[default]
    Rip,
    /// Multi-episode TV series season box set batch ripping tab.
    TvSeries,
    /// Batch job queue and fast-spooling management tab.
    Queue,
    /// Optical drive read throughput benchmark diagnostic tab.
    Benchmark,
    /// Persistent history log of past ripping operations.
    History,
    /// Global application settings, paths, and encoding defaults tab.
    Settings,
}

impl ActiveTab {
    /// Ordered list of all top-level workflow tabs.
    pub const ALL: [ActiveTab; 6] = [
        ActiveTab::Rip,
        ActiveTab::TvSeries,
        ActiveTab::Queue,
        ActiveTab::Benchmark,
        ActiveTab::History,
        ActiveTab::Settings,
    ];

    /// Human-friendly display label with icon.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Rip => "🎬 Rip Disc",
            Self::TvSeries => "📺 TV Box Sets",
            Self::Queue => "📋 Job Queue",
            Self::Benchmark => "⚡ Benchmark",
            Self::History => "📜 History",
            Self::Settings => "⚙️ Settings",
        }
    }

    /// Short tooltip describing the purpose of the tab and its keyboard accelerator.
    pub fn tooltip(&self) -> &'static str {
        match self {
            Self::Rip => "Single movie and 1:1 ISO dump extraction (Ctrl+1)",
            Self::TvSeries => "Multi-episode TV series season box set batch ripper (Ctrl+2)",
            Self::Queue => "Decoupled batch job queue and fast optical spooling (Ctrl+3)",
            Self::Benchmark => "Optical drive read throughput and speed diagnostic (Ctrl+4)",
            Self::History => "Persistent ripping activity log and recorded files (Ctrl+5)",
            Self::Settings => "Global configuration, hardware acceleration, and defaults (Ctrl+6)",
        }
    }
}

/// Renders the horizontal tab navigation bar with live queue/history count badges.
/// Keeps non-destructive navigation accessible even while a rip is running (Nielsen Heuristic #3 & #7).
pub fn render_tab_bar_with_badges(
    ui: &mut egui::Ui,
    current_tab: &mut ActiveTab,
    is_ripping: bool,
    queued_count: usize,
    history_count: usize,
) {
    ui.horizontal_wrapped(|ui| {
        for tab in ActiveTab::ALL {
            let is_selected = *current_tab == tab;
            let text = match tab {
                ActiveTab::Queue if queued_count > 0 => {
                    format!("{} ({})", tab.label(), queued_count)
                }
                ActiveTab::History if history_count > 0 => {
                    format!("{} ({})", tab.label(), history_count)
                }
                ActiveTab::Rip if is_ripping => format!("{} •", tab.label()),
                _ => tab.label().to_string(),
            };
            let rich_text = if is_selected {
                egui::RichText::new(text)
                    .strong()
                    .color(super::theme::ACCENT_COLOR)
            } else {
                egui::RichText::new(text)
            };

            let resp = ui.button(rich_text).on_hover_text(tab.tooltip());
            if resp.clicked() {
                *current_tab = tab;
            }
        }
    });
}

/// Renders the horizontal tab navigation bar (backward-compatible wrapper).
pub fn render_tab_bar(ui: &mut egui::Ui, current_tab: &mut ActiveTab, is_busy: bool) {
    render_tab_bar_with_badges(ui, current_tab, is_busy, 0, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_active_tab_labels_and_tooltips() {
        assert_eq!(ActiveTab::default(), ActiveTab::Rip);
        for tab in ActiveTab::ALL {
            assert!(!tab.label().is_empty());
            assert!(!tab.tooltip().is_empty());
        }
    }

    #[test]
    fn test_render_tab_bar_headless() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut current = ActiveTab::Rip;
                render_tab_bar(ui, &mut current, false);
                render_tab_bar(ui, &mut current, true);
            });
        });
    }
}
