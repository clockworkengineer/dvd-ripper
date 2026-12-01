//! Disc-format-aware transcoder / ripping engine selector widget.
//!
//! Only enables transcoders relevant to the detected optical disc format (DVD-Video vs Blu-ray vs Audio CD)
//! and clearly explains why incompatible transcoders are disabled.

use eframe::egui;

use crate::dvd::OpticalDiscFormat;
use crate::infrastructure::engines::{
    all_engine_descriptors, canonical_engine_id, engine_incompatibility_reason,
    find_engine_descriptor, is_engine_relevant_for_disc,
};

/// Renders the selectable transcoder/engine chip bar, enabling only transcoders relevant to the
/// currently detected optical disc format (`DVD-Video`, `Blu-ray`, `Audio CD`, or `Unknown`).
///
/// Returns `true` if the user changed the selected engine.
pub fn render_engine_selector(
    ui: &mut egui::Ui,
    engine: &mut String,
    disc_format: OpticalDiscFormat,
    is_encrypted: bool,
    switch_notice: Option<&str>,
) -> bool {
    let mut changed = false;
    let active_id = canonical_engine_id(engine);

    let active_accent = match disc_format {
        OpticalDiscFormat::BluRay => super::super::theme::BLURAY_COLOR,
        OpticalDiscFormat::DvdVideo => super::super::theme::DVD_COLOR,
        OpticalDiscFormat::AudioCd => super::super::theme::AUDIO_CD_COLOR,
        OpticalDiscFormat::Unknown => super::super::theme::ACCENT_COLOR,
    };

    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new("Transcoder:").strong());

        for desc in all_engine_descriptors() {
            let relevant = is_engine_relevant_for_disc(desc.id, disc_format, is_encrypted);
            let is_selected = active_id == desc.id;

            let is_recommended_bd = disc_format.is_bluray()
                && (desc.id == "makemkv" || desc.id == "makemkv+ffmpeg");

            let label_text = if is_recommended_bd {
                format!("{} ★", desc.chip_label)
            } else {
                desc.chip_label.to_string()
            };

            let rich = if !relevant {
                egui::RichText::new(label_text)
                    .small()
                    .strikethrough()
                    .color(super::super::theme::MUTED_TEXT)
            } else if is_selected {
                let fg = if disc_format.is_bluray() {
                    egui::Color32::WHITE
                } else {
                    egui::Color32::BLACK
                };
                egui::RichText::new(label_text).small().strong().color(fg)
            } else {
                egui::RichText::new(label_text).small()
            };

            let mut btn = egui::Button::new(rich);
            if relevant && is_selected {
                btn = btn.fill(active_accent);
            }

            let resp = ui.add_enabled(relevant, btn);

            if relevant {
                let extra_note = if is_recommended_bd {
                    "\n★ Recommended for Blu-ray discs."
                } else if desc.id == "auto" && disc_format.is_bluray() {
                    "\nActive Blu-ray cascade: MakeMKV / MakeMKV + FFmpeg (skips DVD-only FFmpeg & Native IFO)."
                } else if desc.id == "auto" && disc_format.is_dvd() {
                    "\nActive DVD cascade: FFmpeg → Native IFO → HandBrake → MakeMKV."
                } else {
                    ""
                };
                let tip = format!(
                    "{} [{}]\n{}{}",
                    desc.display_name, desc.format_tag, desc.description, extra_note
                );
                if resp.on_hover_text(tip).clicked() && !is_selected {
                    *engine = desc.id.to_string();
                    changed = true;
                }
            } else if let Some(reason) =
                engine_incompatibility_reason(desc.id, disc_format, is_encrypted)
            {
                resp.on_disabled_hover_text(format!("🚫 Disabled: {}", reason));
            }
        }
    });

    // Contextual pipeline summary for the active transcoder + disc format
    let active_desc = find_engine_descriptor(engine);
    let summary = match (active_desc.id, disc_format) {
        ("auto", OpticalDiscFormat::BluRay) if is_encrypted => {
            "Active Blu-ray (AACS) pipeline: MakeMKV / MakeMKV + FFmpeg (DVD-only FFmpeg, Native IFO & HandBrake disabled)".to_string()
        }
        ("auto", OpticalDiscFormat::BluRay) => {
            "Active Blu-ray pipeline: MakeMKV / MakeMKV + FFmpeg → HandBrakeCLI (DVD-only FFmpeg & Native IFO disabled)".to_string()
        }
        ("auto", OpticalDiscFormat::DvdVideo) => {
            "Active DVD-Video pipeline: FFmpeg → Native IFO → HandBrakeCLI → MakeMKV".to_string()
        }
        ("auto", OpticalDiscFormat::AudioCd) => {
            "Active Audio CD pipeline: FFmpeg Lossless FLAC".to_string()
        }
        _ => format!(
            "Selected: {} [{}] — {}",
            active_desc.display_name, active_desc.format_tag, active_desc.description
        ),
    };
    ui.label(
        egui::RichText::new(summary)
            .small()
            .color(super::super::theme::MUTED_TEXT),
    );

    if let Some(notice) = switch_notice
        && !notice.is_empty()
    {
        ui.label(
            egui::RichText::new(format!("ℹ️ {}", notice))
                .small()
                .color(super::super::theme::WARNING_COLOR),
        );
    }

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_engine_selector_headless_all_formats() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut engine = "auto".to_string();
                let _ = render_engine_selector(
                    ui,
                    &mut engine,
                    OpticalDiscFormat::DvdVideo,
                    false,
                    None,
                );

                let _ =
                    render_engine_selector(ui, &mut engine, OpticalDiscFormat::BluRay, false, None);

                let _ = render_engine_selector(
                    ui,
                    &mut engine,
                    OpticalDiscFormat::BluRay,
                    true,
                    Some("Blu-ray Disc detected — switched from 'ffmpeg' to 'auto'."),
                );

                let _ = render_engine_selector(
                    ui,
                    &mut engine,
                    OpticalDiscFormat::AudioCd,
                    false,
                    None,
                );

                let _ = render_engine_selector(
                    ui,
                    &mut engine,
                    OpticalDiscFormat::Unknown,
                    false,
                    None,
                );
            });
        });
    }
}
