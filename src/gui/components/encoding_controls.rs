//! Shared encoding combo-box and loudness normalization controls used across Rip and Settings tabs (DRY).

use eframe::egui;

/// Canonical `(value, compact_label, detailed_label)` definitions for quality profiles.
pub const PROFILE_OPTIONS: &[(&str, &str, &str)] = &[
    (
        "standard",
        "Standard",
        "Standard (Recommended - balanced MP4)",
    ),
    (
        "archival",
        "Archival Lossless MKV",
        "Archival Lossless (Remuxed MKV)",
    ),
    (
        "plex",
        "Plex Direct Play",
        "Plex Direct Play (Universal compatibility)",
    ),
    ("mobile", "Mobile 720p", "Mobile 720p (Compact file size)"),
];

/// Canonical `(value, label)` definitions for video codecs.
pub const CODEC_OPTIONS: &[(&str, &str)] = &[
    ("h264", "H.264 (AVC)"),
    ("hevc", "HEVC (H.265)"),
    ("av1", "AV1 (SVT-AV1)"),
    ("copy", "Stream Copy (Passthrough / Lossless)"),
];

/// Canonical FFmpeg speed presets (single source of truth across Rip and Settings tabs).
pub const SPEED_PRESET_OPTIONS: &[&str] = &["ultrafast", "superfast", "veryfast", "fast", "medium"];

/// Human-friendly `(value, label)` pairs for encoder speed presets.
pub const SPEED_PRESET_LABELS: &[(&str, &str)] = &[
    ("ultrafast", "Ultrafast (Fastest, largest file)"),
    ("superfast", "Superfast (Very fast)"),
    ("veryfast", "Very Fast (Recommended)"),
    ("fast", "Fast (Smaller file)"),
    ("medium", "Medium (Best compression)"),
];

/// Human-friendly `(value, label)` pairs for deinterlacing algorithms.
pub const DEINTERLACE_ALGO_LABELS: &[(&str, &str)] = &[
    ("bwdif", "Highest Quality (bwdif)"),
    ("yadif", "Fast Standard (yadif)"),
    ("w3fdif", "Simple Film (w3fdif)"),
];

/// Resolves a human-friendly display label for a profile value.
#[must_use]
pub fn profile_display_label(value: &str) -> &str {
    PROFILE_OPTIONS
        .iter()
        .find(|(v, _, _)| v.eq_ignore_ascii_case(value))
        .map(|(_, compact, _)| *compact)
        .unwrap_or(value)
}

/// Resolves a human-friendly display label for a video codec value.
#[must_use]
pub fn codec_display_label(value: &str) -> &str {
    CODEC_OPTIONS
        .iter()
        .find(|(v, _)| v.eq_ignore_ascii_case(value))
        .map(|(_, label)| *label)
        .unwrap_or(value)
}

/// Resolves a human-friendly display label for a speed preset value.
#[must_use]
pub fn preset_display_label(value: &str) -> &str {
    SPEED_PRESET_LABELS
        .iter()
        .find(|(v, _)| v.eq_ignore_ascii_case(value))
        .map(|(_, label)| *label)
        .unwrap_or(value)
}

/// Resolves a human-friendly display label for a deinterlace algorithm value.
#[must_use]
pub fn deinterlace_display_label(value: &str) -> &str {
    DEINTERLACE_ALGO_LABELS
        .iter()
        .find(|(v, _)| v.eq_ignore_ascii_case(value))
        .map(|(_, label)| *label)
        .unwrap_or(value)
}

/// Renders the shared Quality Profile combo box with human-readable selected text.
pub fn render_profile_combo(
    ui: &mut egui::Ui,
    id_salt: &str,
    profile: &mut String,
    detailed_labels: bool,
) {
    egui::ComboBox::from_id_salt(id_salt)
        .selected_text(profile_display_label(profile))
        .show_ui(ui, |ui| {
            for &(value, compact, detailed) in PROFILE_OPTIONS {
                let text = if detailed_labels { detailed } else { compact };
                ui.selectable_value(profile, value.to_string(), text);
            }
        });
}

/// Renders the shared Video Codec combo box with human-readable selected text.
pub fn render_codec_combo(ui: &mut egui::Ui, id_salt: &str, codec: &mut String) {
    egui::ComboBox::from_id_salt(id_salt)
        .selected_text(codec_display_label(codec))
        .show_ui(ui, |ui| {
            for &(value, label) in CODEC_OPTIONS {
                ui.selectable_value(codec, value.to_string(), label);
            }
        });
}

/// Renders the shared FFmpeg Speed Preset combo box with human-readable selected text.
pub fn render_speed_preset_combo(ui: &mut egui::Ui, id_salt: &str, preset: &mut String) {
    egui::ComboBox::from_id_salt(id_salt)
        .selected_text(preset_display_label(preset))
        .show_ui(ui, |ui| {
            for &(value, label) in SPEED_PRESET_LABELS {
                ui.selectable_value(preset, value.to_string(), label);
            }
        });
}

/// Renders the shared audio loudness normalization toggle and target LUFS slider.
pub fn render_normalize_audio_controls(
    ui: &mut egui::Ui,
    normalize_audio: &mut bool,
    norm_target: &mut f64,
    checkbox_label: &str,
    slider_label: &str,
    checkbox_hover: Option<&str>,
    slider_hover: Option<&str>,
) {
    let mut cb = ui.checkbox(normalize_audio, checkbox_label);
    if let Some(tip) = checkbox_hover {
        cb = cb.on_hover_text(tip);
    }
    let _ = cb;
    if *normalize_audio {
        let mut slider = ui.add(egui::Slider::new(norm_target, -30.0..=-10.0).text(slider_label));
        if let Some(tip) = slider_hover {
            slider = slider.on_hover_text(tip);
        }
        let _ = slider;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_encoding_controls_headless() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut profile = "standard".to_string();
                let mut codec = "h264".to_string();
                let mut preset = "superfast".to_string();
                let mut normalize = true;
                let mut target = -23.0;

                render_profile_combo(ui, "test_profile", &mut profile, true);
                render_codec_combo(ui, "test_codec", &mut codec);
                render_speed_preset_combo(ui, "test_preset", &mut preset);
                render_normalize_audio_controls(
                    ui,
                    &mut normalize,
                    &mut target,
                    "Normalize",
                    "LUFS",
                    Some("Hover"),
                    Some("Slider hover"),
                );
            });
        });
        assert!(SPEED_PRESET_OPTIONS.contains(&"superfast"));
        assert!(profile_display_label("standard").contains("Standard"));
        assert!(codec_display_label("hevc").contains("H.265"));
        assert!(preset_display_label("superfast").contains("Superfast"));
        assert!(deinterlace_display_label("bwdif").contains("bwdif"));
        assert_eq!(profile_display_label("custom_unknown"), "custom_unknown");
    }
}
