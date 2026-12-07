//! Optical drive read performance and speed benchmarking tab.
//! Follows Jakob Nielsen's Heuristic #1 (Visibility of System Status) and #8 (Minimalist Design).

use super::super::components::{
    DiscViewContext, render_disc_format_pill, render_drive_selector_with_drives,
    render_dvd_only_button,
};
use super::super::theme;
use eframe::egui;

/// Renders the drive benchmark tab view and returns `true` if a benchmark run was requested.
pub fn render_benchmark_tab(
    ui: &mut egui::Ui,
    input_drive: &mut String,
    detected_drives: &[String],
    disc_ctx: &DiscViewContext<'_>,
    benchmark_report: Option<&crate::domain::entities::disc::DriveBenchmarkReport>,
    is_busy: bool,
) -> bool {
    let mut run_requested = false;
    let disc_format = disc_ctx.format;
    let disc_is_encrypted = disc_ctx.is_encrypted;

    theme::compact_card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.heading("⚡ Optical Drive Read Benchmark");
            render_disc_format_pill(ui, disc_format, disc_is_encrypted);
        });
        ui.label(
            egui::RichText::new(
                "Measures raw optical sector throughput to test drive read stability and mechanical health.",
            )
            .weak()
            .small(),
        );
        ui.add_space(3.0);

        ui.horizontal_wrapped(|ui| {
            render_drive_selector_with_drives(
                ui,
                "benchmark_drive_select",
                input_drive,
                detected_drives,
            );

            let clicked = ui
                .add_enabled_ui(!is_busy, |ui| {
                    render_dvd_only_button(
                        ui,
                        egui::Button::new(
                            egui::RichText::new("▶ Run 10s Benchmark")
                                .strong()
                                .color(if disc_format.is_bluray() {
                                    theme::MUTED_TEXT
                                } else {
                                    theme::ACCENT_COLOR
                                }),
                        )
                        .min_size(egui::vec2(170.0, theme::PRIMARY_BTN_SIZE[1])),
                        disc_format.is_bluray(),
                        "DVD-Video only: drive throughput benchmark uses FFmpeg's dvdvideo demuxer.",
                        "Execute a 10-second sequential read benchmark against the loaded DVD",
                    )
                })
                .inner;
            if clicked {
                run_requested = true;
            }
        });

        ui.add_space(4.0);

        if let Some(report) = benchmark_report {
            theme::compact_card(ui, |ui| {
                ui.label(egui::RichText::new("📊 Benchmark Diagnostic Report").strong());
                egui::Grid::new("benchmark_report_grid")
                    .num_columns(4)
                    .spacing([14.0, 3.0])
                    .show(ui, |ui| {
                        ui.label("Average Read Speed:");
                        ui.label(
                            egui::RichText::new(format!("{:.2} MB/s", report.read_speed_mbps))
                                .strong()
                                .color(theme::ACCENT_COLOR),
                        );
                        ui.label("Drive Speed Rating:");
                        ui.label(
                            egui::RichText::new(&report.rating_summary)
                                .strong()
                                .color(theme::SUCCESS_COLOR),
                        );
                        ui.end_row();

                        ui.label("Demux Throughput:");
                        ui.label(format!(
                            "{:.2} MB/s ({} FPS)",
                            report.demux_speed_mbps, report.fps
                        ));
                        ui.label("Data / Duration:");
                        ui.label(format!(
                            "{:.1} MB in {}s",
                            report.read_bytes as f64 / (1024.0 * 1024.0),
                            report.test_duration_secs
                        ));
                        ui.end_row();
                    });
            });
        } else {
            ui.label(
                egui::RichText::new(
                    "No benchmark has been run in this session. Insert a disc and click Run.",
                )
                .italics()
                .weak()
                .small(),
            );
        }
    });

    run_requested
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_benchmark_tab_headless() {
        let ctx = egui::Context::default();
        let drives = vec!["D:\\".to_string()];
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut drive = "D:\\".to_string();

                let dvd_ctx = DiscViewContext::new(
                    crate::domain::entities::disc::OpticalDiscFormat::DvdVideo,
                    None,
                    "D:\\",
                    false,
                    None,
                );
                assert!(!render_benchmark_tab(
                    ui, &mut drive, &drives, &dvd_ctx, None, false,
                ));

                let report = crate::domain::entities::disc::DriveBenchmarkReport {
                    drive_path: "D:\\".to_string(),
                    test_duration_secs: 10,
                    read_bytes: 100_000_000,
                    read_speed_mbps: 10.0,
                    demux_speed_mbps: 9.8,
                    fps: "240.0".to_string(),
                    rating_summary: "Fast 8x Optical Read".to_string(),
                };
                let bd_ctx = DiscViewContext::new(
                    crate::domain::entities::disc::OpticalDiscFormat::BluRay,
                    None,
                    "D:\\",
                    true,
                    None,
                );
                assert!(!render_benchmark_tab(
                    ui,
                    &mut drive,
                    &drives,
                    &bd_ctx,
                    Some(&report),
                    false,
                ));
            });
        });
    }
}
