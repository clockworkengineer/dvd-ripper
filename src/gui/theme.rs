//! Design tokens, color palette, and styling constants for the DVD Ripper GUI.
//! Follows Jakob Nielsen's Heuristic #4 (Consistency and Standards) and #8 (Aesthetic and Minimalist Design).

use crate::domain::entities::disc::OpticalDiscFormat;
use eframe::egui::Color32;

pub const ACCENT_COLOR: Color32 = Color32::from_rgb(56, 189, 248); // #38bdf8 - Active blue/cyan
pub const SUCCESS_COLOR: Color32 = Color32::from_rgb(34, 197, 94); // #22c55e - Completed / healthy green
pub const WARNING_COLOR: Color32 = Color32::from_rgb(245, 158, 11); // #f59e0b - Scanning / caution amber
pub const DANGER_COLOR: Color32 = Color32::from_rgb(239, 68, 68); // #ef4444 - Error / cancelled red
pub const MUTED_TEXT: Color32 = Color32::from_rgb(148, 163, 184); // #94a3b8 - Secondary slate
pub const CARD_BG: Color32 = Color32::from_rgb(30, 41, 59); // #1e293b - Slate card background
pub const BORDER_COLOR: Color32 = Color32::from_rgb(51, 65, 85); // #334155 - Subtle border
pub const RATING_GOLD: Color32 = Color32::from_rgb(245, 175, 25); // IMDb star rating gold
pub const TV_TAG_COLOR: Color32 = Color32::from_rgb(100, 180, 240); // TV Series badge blue
pub const MOVIE_TAG_COLOR: Color32 = Color32::from_rgb(240, 180, 100); // Movie badge amber
pub const QUEUED_COLOR: Color32 = Color32::from_rgb(100, 180, 255); // Queued episode sky blue

// Optical disc format palette (distinct DVD vs Blu-ray visual cues)
pub const BLURAY_COLOR: Color32 = Color32::from_rgb(37, 99, 235); // #2563eb - Royal Blu-ray blue
pub const BLURAY_BG: Color32 = Color32::from_rgb(23, 37, 84); // #172554 - Deep Blu-ray tint
pub const BLURAY_TEXT: Color32 = Color32::from_rgb(147, 197, 253); // #93c5fd - Crisp light blue text

pub const DVD_COLOR: Color32 = Color32::from_rgb(217, 119, 6); // #d97706 - Classic DVD amber/gold
pub const DVD_BG: Color32 = Color32::from_rgb(69, 26, 3); // #451a03 - Deep amber tint
pub const DVD_TEXT: Color32 = Color32::from_rgb(253, 211, 77); // #fdd34d - Warm gold text

pub const AUDIO_CD_COLOR: Color32 = Color32::from_rgb(16, 185, 129); // #10b981 - Audio CD emerald
pub const AUDIO_CD_BG: Color32 = Color32::from_rgb(6, 78, 59); // #064e3b - Deep emerald tint
pub const AUDIO_CD_TEXT: Color32 = Color32::from_rgb(110, 231, 183); // #6ee7b7 - Mint text

pub const PRIMARY_BTN_SIZE: [f32; 2] = [160.0, 32.0];
pub const SECONDARY_BTN_SIZE: [f32; 2] = [120.0, 28.0];
pub const SMALL_BTN_SIZE: [f32; 2] = [28.0, 24.0];

/// Single source of truth for visual styling tokens associated with an [`OpticalDiscFormat`].
#[derive(Debug, Clone, Copy)]
pub struct DiscFormatStyle {
    pub icon: &'static str,
    pub header_icon: &'static str,
    pub accent: Color32,
    pub banner_bg: Color32,
    pub text: Color32,
    pub pill_fg: Color32,
    pub short_badge: &'static str,
    pub banner_title: &'static str,
    pub rescan_label: &'static str,
    pub rip_label: &'static str,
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
        assert_eq!(PRIMARY_BTN_SIZE, [160.0, 32.0]);
        assert_eq!(SECONDARY_BTN_SIZE, [120.0, 28.0]);
        assert_eq!(SMALL_BTN_SIZE, [28.0, 24.0]);
    }
}
