//! Design tokens, color palette, and styling constants for the DVD Ripper GUI.
//! Follows Jakob Nielsen's Heuristic #4 (Consistency and Standards) and #8 (Aesthetic and Minimalist Design).

use crate::domain::entities::disc::OpticalDiscFormat;
use eframe::egui::Color32;

/// Primary accent color (`#38bdf8`, active blue/cyan) for highlighted actions and tabs.
pub const ACCENT_COLOR: Color32 = Color32::from_rgb(56, 189, 248); // #38bdf8 - Active blue/cyan
/// Success status color (`#22c55e`, green) for completed operations and healthy indicators.
pub const SUCCESS_COLOR: Color32 = Color32::from_rgb(34, 197, 94); // #22c55e - Completed / healthy green
/// Warning status color (`#f59e0b`, amber) for scanning states and cautionary notices.
pub const WARNING_COLOR: Color32 = Color32::from_rgb(245, 158, 11); // #f59e0b - Scanning / caution amber
/// Danger status color (`#ef4444`, red) for errors, cancellations, and destructive actions.
pub const DANGER_COLOR: Color32 = Color32::from_rgb(239, 68, 68); // #ef4444 - Error / cancelled red
/// Muted secondary text color (`#94a3b8`, slate) for helper descriptions and metadata.
pub const MUTED_TEXT: Color32 = Color32::from_rgb(148, 163, 184); // #94a3b8 - Secondary slate
/// Card surface background color (`#1e293b`, dark slate).
pub const CARD_BG: Color32 = Color32::from_rgb(30, 41, 59); // #1e293b - Slate card background
/// Subtle container border color (`#334155`, slate).
pub const BORDER_COLOR: Color32 = Color32::from_rgb(51, 65, 85); // #334155 - Subtle border
/// Gold color used for IMDb star ratings.
pub const RATING_GOLD: Color32 = Color32::from_rgb(245, 175, 25); // IMDb star rating gold
/// Badge color used to tag TV series entries in history views.
pub const TV_TAG_COLOR: Color32 = Color32::from_rgb(100, 180, 240); // TV Series badge blue
/// Badge color used to tag movie entries in history views.
pub const MOVIE_TAG_COLOR: Color32 = Color32::from_rgb(240, 180, 100); // Movie badge amber
/// Sky-blue indicator color for queued TV episodes awaiting ripping.
pub const QUEUED_COLOR: Color32 = Color32::from_rgb(100, 180, 255); // Queued episode sky blue

// Optical disc format palette (distinct DVD vs Blu-ray visual cues)
/// Accent color (`#2563eb`, royal blue) for Blu-ray disc indicators.
pub const BLURAY_COLOR: Color32 = Color32::from_rgb(37, 99, 235); // #2563eb - Royal Blu-ray blue
/// Banner background tint (`#172554`, deep blue) for Blu-ray disc callouts.
pub const BLURAY_BG: Color32 = Color32::from_rgb(23, 37, 84); // #172554 - Deep Blu-ray tint
/// Foreground text color (`#93c5fd`, light blue) for Blu-ray disc callouts.
pub const BLURAY_TEXT: Color32 = Color32::from_rgb(147, 197, 253); // #93c5fd - Crisp light blue text

/// Accent color (`#d97706`, amber/gold) for DVD-Video disc indicators.
pub const DVD_COLOR: Color32 = Color32::from_rgb(217, 119, 6); // #d97706 - Classic DVD amber/gold
/// Banner background tint (`#451a03`, deep amber) for DVD-Video disc callouts.
pub const DVD_BG: Color32 = Color32::from_rgb(69, 26, 3); // #451a03 - Deep amber tint
/// Foreground text color (`#fdd34d`, warm gold) for DVD-Video disc callouts.
pub const DVD_TEXT: Color32 = Color32::from_rgb(253, 211, 77); // #fdd34d - Warm gold text

/// Accent color (`#10b981`, emerald) for Audio CD indicators.
pub const AUDIO_CD_COLOR: Color32 = Color32::from_rgb(16, 185, 129); // #10b981 - Audio CD emerald
/// Banner background tint (`#064e3b`, deep emerald) for Audio CD callouts.
pub const AUDIO_CD_BG: Color32 = Color32::from_rgb(6, 78, 59); // #064e3b - Deep emerald tint
/// Foreground text color (`#6ee7b7`, mint) for Audio CD callouts.
pub const AUDIO_CD_TEXT: Color32 = Color32::from_rgb(110, 231, 183); // #6ee7b7 - Mint text

/// Default `[width, height]` size in logical pixels for primary action buttons.
pub const PRIMARY_BTN_SIZE: [f32; 2] = [150.0, 28.0];
/// Default `[width, height]` size in logical pixels for secondary action buttons.
pub const SECONDARY_BTN_SIZE: [f32; 2] = [110.0, 24.0];
/// Default `[width, height]` size in logical pixels for compact icon/utility buttons.
pub const SMALL_BTN_SIZE: [f32; 2] = [26.0, 22.0];

/// Applies compact spacing tokens to an [`eframe::egui::Context`] to minimize excess whitespace across tabs.
pub fn apply_compact_style(ctx: &eframe::egui::Context) {
    ctx.style_mut(|style| {
        style.spacing.item_spacing = eframe::egui::vec2(6.0, 3.0);
        style.spacing.button_padding = eframe::egui::vec2(6.0, 2.5);
        style.spacing.window_margin = eframe::egui::Margin::same(6.0);
        style.spacing.indent = 14.0;
    });
}

/// Renders a full-width compact card container with reduced inner padding.
pub fn compact_card(ui: &mut eframe::egui::Ui, add_contents: impl FnOnce(&mut eframe::egui::Ui)) {
    eframe::egui::Frame::group(ui.style())
        .inner_margin(eframe::egui::Margin::symmetric(8.0, 5.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui);
        });
}

/// Single source of truth for visual styling tokens associated with an [`OpticalDiscFormat`].
#[derive(Debug, Clone, Copy)]
pub struct DiscFormatStyle {
    /// Icon glyph displayed on badges and format indicators.
    pub icon: &'static str,
    /// Icon glyph displayed in the top application header bar.
    pub header_icon: &'static str,
    /// Primary accent color for borders, pills, and active chips.
    pub accent: Color32,
    /// Background fill color for the disc format callout banner.
    pub banner_bg: Color32,
    /// Primary text color used inside the disc format callout banner.
    pub text: Color32,
    /// Foreground text color used on top of the `accent`-colored status pill.
    pub pill_fg: Color32,
    /// Short uppercase badge text (e.g., `"DVD-VIDEO"` or `"BLU-RAY (BDMV)"`).
    pub short_badge: &'static str,
    /// Full banner title describing the detected optical disc format.
    pub banner_title: &'static str,
    /// Label for the drive rescan/detection button tailored to this disc format.
    pub rescan_label: &'static str,
    /// Label for the primary rip button tailored to this disc format.
    pub rip_label: &'static str,
    /// Label for the 1:1 ISO dump action tailored to this disc format.
    pub iso_rip_label: &'static str,
}

/// Returns the canonical visual styling bundle for an [`OpticalDiscFormat`].
pub const fn style_for_disc_format(format: OpticalDiscFormat) -> DiscFormatStyle {
    match format {
        OpticalDiscFormat::BluRay => DiscFormatStyle {
            icon: "💠",
            header_icon: "💠",
            accent: BLURAY_COLOR,
            banner_bg: BLURAY_BG,
            text: BLURAY_TEXT,
            pill_fg: Color32::WHITE,
            short_badge: "BLU-RAY (BDMV)",
            banner_title: "💠 Blu-ray Disc in Drive (BDMV)",
            rescan_label: "🔍 Re-Scan Blu-ray",
            rip_label: "▶ Rip Blu-ray",
            iso_rip_label: "💠 Dump 1:1 Blu-ray ISO",
        },
        OpticalDiscFormat::DvdVideo => DiscFormatStyle {
            icon: "📀",
            header_icon: "📀",
            accent: DVD_COLOR,
            banner_bg: DVD_BG,
            text: DVD_TEXT,
            pill_fg: Color32::BLACK,
            short_badge: "DVD-VIDEO",
            banner_title: "📀 DVD-Video Disc in Drive (VIDEO_TS)",
            rescan_label: "🔍 Re-Scan DVD",
            rip_label: "▶ Rip DVD",
            iso_rip_label: "📀 Dump 1:1 DVD ISO",
        },
        OpticalDiscFormat::AudioCd => DiscFormatStyle {
            icon: "🎵",
            header_icon: "🎵",
            accent: AUDIO_CD_COLOR,
            banner_bg: AUDIO_CD_BG,
            text: AUDIO_CD_TEXT,
            pill_fg: Color32::BLACK,
            short_badge: "AUDIO CD",
            banner_title: "🎵 Audio CD in Drive (CDDA)",
            rescan_label: "🔍 Re-Scan CD",
            rip_label: "▶ Rip Audio CD",
            iso_rip_label: "📀 Dump 1:1 ISO Image",
        },
        OpticalDiscFormat::Unknown => DiscFormatStyle {
            icon: "⚪",
            header_icon: "💿",
            accent: BORDER_COLOR,
            banner_bg: CARD_BG,
            text: MUTED_TEXT,
            pill_fg: MUTED_TEXT,
            short_badge: "NO DISC",
            banner_title: "⚪ No DVD or Blu-ray Detected in Drive",
            rescan_label: "🔍 Detect Disc",
            rip_label: "▶ Start Rip",
            iso_rip_label: "📀 Dump 1:1 ISO Image",
        },
    }
}

/// Returns the foreground accent color for primary rip buttons matching the active disc format.
pub const fn primary_action_color(format: OpticalDiscFormat) -> Color32 {
    match format {
        OpticalDiscFormat::BluRay => BLURAY_TEXT,
        OpticalDiscFormat::DvdVideo => DVD_TEXT,
        OpticalDiscFormat::AudioCd => AUDIO_CD_TEXT,
        OpticalDiscFormat::Unknown => ACCENT_COLOR,
    }
}

/// Returns the active chip fill accent for the engine selector.
pub const fn engine_chip_accent(format: OpticalDiscFormat) -> Color32 {
    match format {
        OpticalDiscFormat::Unknown => ACCENT_COLOR,
        other => style_for_disc_format(other).accent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_constants() {
        assert_ne!(ACCENT_COLOR, DANGER_COLOR);
        assert_ne!(SUCCESS_COLOR, WARNING_COLOR);
        assert_eq!(PRIMARY_BTN_SIZE, [150.0, 28.0]);
        assert_eq!(SECONDARY_BTN_SIZE, [110.0, 24.0]);
        assert_eq!(SMALL_BTN_SIZE, [26.0, 22.0]);
    }
}
