//! Shared low-level form widgets and action buttons reused across GUI tabs (DRY).

use eframe::egui;

use super::super::theme;

/// Renders a labeled single-line path text field paired with a standard `📂 Browse...` button.
/// Returns `true` if the Browse button was clicked.
pub fn render_path_browse_row(
    ui: &mut egui::Ui,
    label: &str,
    path: &mut String,
    width: f32,
    field_hover: Option<&str>,
    browse_hover: Option<&str>,
) -> bool {
    let mut browse_clicked = false;
    ui.horizontal(|ui| {
        ui.label(label);
        let edit = ui.add(egui::TextEdit::singleline(path).desired_width(width));
        if let Some(tip) = field_hover {
            let _ = edit.on_hover_text(tip);
        }
        let btn = ui.button("📂 Browse...");
        let resp = if let Some(tip) = browse_hover {
            btn.on_hover_text(tip)
        } else {
            btn
        };
        if resp.clicked() {
            browse_clicked = true;
        }
    });
    browse_clicked
}

/// Renders a high-contrast red Cancel Ripping button using design tokens.
/// Returns `true` if clicked.
pub fn render_cancel_rip_button(ui: &mut egui::Ui, min_width: f32, tooltip: &str) -> bool {
    ui.add(
        egui::Button::new(
            egui::RichText::new("⏹ Cancel Ripping")
                .strong()
                .color(egui::Color32::WHITE),
        )
        .fill(theme::DANGER_COLOR)
        .min_size(egui::vec2(min_width, theme::PRIMARY_BTN_SIZE[1] + 2.0)),
    )
    .on_hover_text(tooltip)
    .clicked()
}

/// Renders a button that is automatically disabled with an explanatory tooltip when a Blu-ray disc is loaded.
/// Returns `true` if enabled and clicked.
pub fn render_dvd_only_button(
    ui: &mut egui::Ui,
    button: egui::Button<'_>,
    is_bluray: bool,
    bluray_disabled_reason: &str,
    enabled_hover: &str,
) -> bool {
    let resp = ui.add_enabled(!is_bluray, button);
    if is_bluray {
        resp.on_disabled_hover_text(bluray_disabled_reason);
        false
    } else {
        resp.on_hover_text(enabled_hover).clicked()
    }
}

/// Renders an optional `u32` DragValue where `none_sentinel` represents `None`.
pub fn render_optional_u32_drag(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<u32>,
    range: std::ops::RangeInclusive<u32>,
    none_sentinel: u32,
    hover: &str,
) {
    let mut current = value.unwrap_or(none_sentinel);
    ui.label(label);
    if ui
        .add(egui::DragValue::new(&mut current).range(range))
        .on_hover_text(hover)
        .changed()
    {
        *value = if current <= none_sentinel {
            None
        } else {
            Some(current)
        };
    }
}

/// Renders a standardized primary action button using consistent design tokens across all tabs
/// (Nielsen Heuristic #4 — Consistency & Standards).
pub fn render_primary_action_button(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    accent: egui::Color32,
    min_width: f32,
    enabled_hover: Option<&str>,
    disabled_hover: Option<&str>,
) -> bool {
    let mut resp = ui.add_enabled(
        enabled,
        egui::Button::new(egui::RichText::new(label).strong().color(if enabled {
            accent
        } else {
            theme::MUTED_TEXT
        }))
        .min_size(egui::vec2(min_width, theme::PRIMARY_BTN_SIZE[1])),
    );
    if enabled {
        if let Some(tip) = enabled_hover {
            resp = resp.on_hover_text(tip);
        }
        resp.clicked()
    } else {
        if let Some(tip) = disabled_hover {
            resp.on_disabled_hover_text(tip);
        }
        false
    }
}

/// Renders a standardized destructive action button styled with `DANGER_COLOR`.
pub fn render_destructive_button(ui: &mut egui::Ui, label: &str, hover: &str) -> bool {
    ui.add(egui::Button::new(
        egui::RichText::new(label).color(theme::DANGER_COLOR),
    ))
    .on_hover_text(hover)
    .clicked()
}

/// Renders a subtle inline contextual help badge (`❓`) with a plain-English hover tooltip
/// (Nielsen Heuristic #10 — Help & Documentation).
pub fn render_inline_help_icon(ui: &mut egui::Ui, tooltip: &str) {
    ui.label(egui::RichText::new("❓").small().color(theme::MUTED_TEXT))
        .on_hover_text(tooltip);
}

/// Renders a compact availability status badge (`✓ Found` or `⚠️ Not found`) next to external tool paths
/// (Nielsen Heuristic #6 — Recognition Rather Than Recall).
pub fn render_tool_status_badge(ui: &mut egui::Ui, is_available: bool, tool_name: &str) {
    let (label, color, tip) = if is_available {
        (
            "✓ Found",
            theme::SUCCESS_COLOR,
            format!("{} is available and ready to use.", tool_name),
        )
    } else {
        (
            "⚠️ Not found",
            theme::WARNING_COLOR,
            format!(
                "{} was not found at this path or on system PATH. Click Browse to locate it.",
                tool_name
            ),
        )
    };
    ui.label(egui::RichText::new(label).small().strong().color(color))
        .on_hover_text(tip);
}

/// Renders an optional `u8` DragValue where `0` represents `None`.
pub fn render_optional_u8_drag(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<u8>,
    range: std::ops::RangeInclusive<u8>,
    hover: &str,
) {
    let mut current = value.unwrap_or(0);
    ui.label(label);
    if ui
        .add(egui::DragValue::new(&mut current).range(range))
        .on_hover_text(hover)
        .changed()
    {
        *value = if current == 0 { None } else { Some(current) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_form_widgets_headless() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut path = "C:\\Tools\\tool.exe".to_string();
                assert!(!render_path_browse_row(
                    ui,
                    "Tool:",
                    &mut path,
                    200.0,
                    Some("Field tip"),
                    Some("Browse tip"),
                ));
                assert!(!render_cancel_rip_button(ui, 160.0, "Cancel"));
                assert!(!render_dvd_only_button(
                    ui,
                    egui::Button::new("Preview"),
                    true,
                    "DVD only",
                    "Preview clip",
                ));
                let mut opt_u32 = Some(2);
                render_optional_u32_drag(ui, "Ch:", &mut opt_u32, 0..=99, 0, "Tip");
                let mut opt_u8 = Some(18);
                render_optional_u8_drag(ui, "CRF:", &mut opt_u8, 0..=40, "Tip");
            });
        });
    }
}
