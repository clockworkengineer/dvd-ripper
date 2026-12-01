//! Design tokens, color palette, and styling constants for the DVD Ripper GUI.
//! Follows Jakob Nielsen's Heuristic #4 (Consistency and Standards) and #8 (Aesthetic and Minimalist Design).

use eframe::egui::Color32;

pub const ACCENT_COLOR: Color32 = Color32::from_rgb(56, 189, 248); // #38bdf8 - Active blue/cyan
pub const SUCCESS_COLOR: Color32 = Color32::from_rgb(34, 197, 94); // #22c55e - Completed / healthy green
pub const WARNING_COLOR: Color32 = Color32::from_rgb(245, 158, 11); // #f59e0b - Scanning / caution amber
pub const DANGER_COLOR: Color32 = Color32::from_rgb(239, 68, 68); // #ef4444 - Error / cancelled red
pub const MUTED_TEXT: Color32 = Color32::from_rgb(148, 163, 184); // #94a3b8 - Secondary slate
pub const CARD_BG: Color32 = Color32::from_rgb(30, 41, 59); // #1e293b - Slate card background
pub const BORDER_COLOR: Color32 = Color32::from_rgb(51, 65, 85); // #334155 - Subtle border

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
