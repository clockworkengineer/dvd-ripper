//! Optical drive read performance and speed benchmarking tab.
//! Follows Jakob Nielsen's Heuristic #1 (Visibility of System Status) and #8 (Minimalist Design).

use super::super::components::DiscViewContext;
use eframe::egui;

/// Renders the drive benchmark tab view.
pub fn render_benchmark_tab(
    ui: &mut egui::Ui,
    input_drive: &mut String,
    disc_ctx: &DiscViewContext<'_>,
    benchmark_report: Option<&crate::dvd::DriveBenchmarkReport>,
    is_busy: bool,
    on_run_benchmark: impl FnOnce(),
) {
    let disc_format = disc_ctx.format;
    let disc_is_encrypted = disc_ctx.is_encrypted;
    ui.group(|ui| {
        ui.horizontal(|ui| {
            ui.heading("⚡ Optical Drive Read Benchmark");
            super::super::components::status_banner::render_disc_format_pill(
                ui,
                disc_format,
                disc_is_encrypted,
            );
        });
        ui.label("Measures raw optical sector throughput to test drive read stability and mechanical health.");
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            super::super::components::render_drive_selector(ui, "benchmark_drive_select", input_drive);

            let can_benchmark = !is_busy && !disc_format.is_bluray();
            let bench_resp = ui.add_enabled(
                can_benchmark,
                egui::Button::new(egui::RichText::new("▶ Run 10s Benchmark").strong()),
            );
            if disc_format.is_bluray() {
                bench_resp.on_disabled_hover_text(
                    "DVD-Video only: drive throughput benchmark uses FFmpeg's dvdvideo demuxer.",
                );
            } else if bench_resp
                .on_hover_text("Execute a 10-second sequential read benchmark against the loaded DVD")
                .clicked()
            {
                on_run_benchmark();
            }
        });

        ui.add_space(12.0);

        if let Some(report) = benchmark_report {
            ui.group(|ui| {
                ui.label(egui::RichText::new("📊 Benchmark Diagnostic Report").strong());
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.label("Average Read Speed:");
                    ui.label(
                        egui::RichText::new(format!("{:.2} MB/s", report.read_speed_mbps))
                            .strong()
                            .color(super::super::theme::ACCENT_COLOR),
                    );
                });

                ui.horizontal(|ui| {
                    ui.label("Drive Speed Rating:");
                    ui.label(
                        egui::RichText::new(&report.rating_summary)
                            .strong()
                            .color(super::super::theme::SUCCESS_COLOR),
                    );
                });

                ui.horizontal(|ui| {
                    ui.label("Demux Throughput:");
                    ui.label(format!("{:.2} MB/s ({} FPS)", report.demux_speed_mbps, report.fps));
                });

                ui.horizontal(|ui| {
                    ui.label("Total Data Transferred:");
                    ui.label(format!("{:.1} MB", report.read_bytes as f64 / (1024.0 * 1024.0)));
                });

                ui.horizontal(|ui| {
                    ui.label("Benchmark Duration:");
                    ui.label(format!("{} seconds", report.test_duration_secs));
                });
            });
        } else {
            ui.label(egui::RichText::new("No benchmark has been run in this session. Insert a disc and click Run.").italics().weak());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_benchmark_tab_headless() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut drive = "D:\\".to_string();

                // 1. Without benchmark report (DVD-Video)
                let dvd_ctx = DiscViewContext::new(
                    crate::dvd::OpticalDiscFormat::DvdVideo,
                    None,
                    "D:\\",
                    false,
                    None,
                );
                render_benchmark_tab(ui, &mut drive, &dvd_ctx, None, false, || {});

                // 2. With benchmark report (Blu-ray disables DVD benchmark button)
                let report = crate::dvd::DriveBenchmarkReport {
                    drive_path: "D:\\".to_string(),
                    test_duration_secs: 10,
                    read_bytes: 100_000_000,
                    read_speed_mbps: 10.0,
                    demux_speed_mbps: 9.8,
                    fps: "240.0".to_string(),
                    rating_summary: "Fast 8x Optical Read".to_string(),
                };
                let bd_ctx = DiscViewContext::new(
                    crate::dvd::OpticalDiscFormat::BluRay,
                    None,
                    "D:\\",
                    true,
                    None,
                );
                render_benchmark_tab(ui, &mut drive, &bd_ctx, Some(&report), false, || {});
            });
        });
    }
}
