//! Global settings, preferences, and hardware configuration tab.
//! Follows Jakob Nielsen's Heuristic #7 (Flexibility & Efficiency of Use) and #10 (Help & Documentation).

use super::super::components::{
    DiscViewContext, ToolAvailabilitySnapshot, render_codec_combo, render_destructive_button,
    render_disc_format_pill, render_engine_selector, render_inline_help_icon,
    render_normalize_audio_controls, render_path_browse_row, render_profile_combo,
    render_speed_preset_combo, render_tool_status_badge,
};
use super::super::theme;
use eframe::egui;

/// Borrowed mutable state slice rendered by the Settings tab.
pub struct SettingsTabState<'a> {
    /// Cached availability of external CLI tools (FFmpeg, HandBrakeCLI, MakeMKV, Tesseract).
    pub tools: ToolAvailabilitySnapshot,
    /// Default root output directory for ripped media.
    pub out_dir: &'a mut String,
    /// Subdirectory name under `out_dir` for movie outputs.
    pub films_dir: &'a mut String,
    /// Subdirectory name under `out_dir` for TV series outputs.
    pub tv_dir: &'a mut String,
    /// Default video codec identifier.
    pub codec: &'a mut String,
    /// Default encoding profile name.
    pub profile: &'a mut String,
    /// Default encoder speed preset name.
    pub preset: &'a mut String,
    /// Selected ripping/transcoding engine identifier.
    pub engine: &'a mut String,
    /// Configured path to the `HandBrakeCLI` executable.
    pub handbrake_path: &'a mut String,
    /// Configured path to the `makemkvcon` executable.
    pub makemkv_path: &'a mut String,
    /// Whether EBU R128 audio loudness normalization is enabled by default.
    pub normalize_audio: &'a mut bool,
    /// Target integrated loudness in LUFS when audio normalization is enabled.
    pub norm_target: &'a mut f64,
    /// Whether software encoding fallback is enabled when hardware acceleration fails.
    pub hwaccel_fallback: &'a mut bool,
    /// Minimum required free disk space in gigabytes before starting a rip.
    pub min_free_gb: &'a mut u64,
    /// Optional HTTP webhook URL notified upon rip completion or failure.
    pub webhook_url: &'a mut String,
    /// Whether to skip automatically ejecting the optical tray after ripping finishes.
    pub no_eject: &'a mut bool,
    /// Whether to compute and write a SHA-256 checksum file alongside each rip.
    pub checksum: &'a mut bool,
    /// Whether to generate a media-server `.nfo` metadata sidecar file.
    pub nfo: &'a mut bool,
    /// Whether persistent file logging of console output is enabled.
    pub file_log_enabled: &'a mut bool,
    /// Destination file path used when file logging is enabled.
    pub log_file: &'a mut String,
}

/// Typed user action emitted by the Settings tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTabAction {
    /// Opens an OS folder picker for the default output directory.
    BrowseOutDir,
    /// Opens an OS file picker to locate the `HandBrakeCLI` binary.
    BrowseHandBrake,
    /// Opens an OS file picker to locate the `makemkvcon` binary.
    BrowseMakeMkv,
    /// Opens an OS file picker to choose the persistent log file path.
    BrowseLogFile,
    /// Opens the configured log file in the OS default viewer.
    OpenLogFile,
    /// Resets all application settings back to factory defaults.
    ResetDefaults,
}

/// Renders the global settings tab view and returns any triggered [`SettingsTabAction`].
pub fn render_settings_tab(
    ui: &mut egui::Ui,
    disc_ctx: &DiscViewContext<'_>,
    state: &mut SettingsTabState<'_>,
) -> Option<SettingsTabAction> {
    let mut action = None;
    let disc_format = disc_ctx.format;
    let disc_is_encrypted = disc_ctx.is_encrypted;
    let engine_switch_notice = disc_ctx.engine_switch_notice;

    ui.group(|ui| {
        ui.heading("⚙️ Application Settings & Preferences");
        ui.label("Configure persistent transcoding defaults, storage limits, and integration hooks.");
        ui.add_space(8.0);

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("🚀 Ripping & Transcoding Engine").strong());
                    render_disc_format_pill(ui, disc_format, disc_is_encrypted);
                });

                let _ = render_engine_selector(
                    ui,
                    state.engine,
                    disc_format,
                    disc_is_encrypted,
                    engine_switch_notice,
                );

                ui.add_space(4.0);

                if *state.engine == "handbrake" || *state.engine == "auto" {
                    ui.horizontal_wrapped(|ui| {
                        if render_path_browse_row(
                            ui,
                            "HandBrakeCLI Path:",
                            state.handbrake_path,
                            240.0,
                            None,
                            None,
                        ) {
                            action = Some(SettingsTabAction::BrowseHandBrake);
                        }
                        render_tool_status_badge(ui, state.tools.handbrake, "HandBrakeCLI");
                    });
                }

                if *state.engine == "makemkv"
                    || *state.engine == "makemkv+ffmpeg"
                    || *state.engine == "auto"
                {
                    ui.horizontal_wrapped(|ui| {
                        if render_path_browse_row(
                            ui,
                            "MakeMKV (makemkvcon) Path:",
                            state.makemkv_path,
                            240.0,
                            None,
                            None,
                        ) {
                            action = Some(SettingsTabAction::BrowseMakeMkv);
                        }
                        render_tool_status_badge(ui, state.tools.makemkv, "MakeMKV");
                    });
                }
            });

            ui.add_space(6.0);
            ui.group(|ui| {
                ui.label(egui::RichText::new("📁 Storage & Paths").strong());
                if render_path_browse_row(
                    ui,
                    "Default Output Directory:",
                    state.out_dir,
                    320.0,
                    None,
                    None,
                ) {
                    action = Some(SettingsTabAction::BrowseOutDir);
                }

                ui.horizontal(|ui| {
                    ui.label("Films Subfolder Name:");
                    ui.add(egui::TextEdit::singleline(state.films_dir).desired_width(120.0))
                        .on_hover_text(
                            "Subfolder name for Movie/Film rips within output directory (default: Films)",
                        );

                    ui.label("TV Subfolder Name:");
                    ui.add(egui::TextEdit::singleline(state.tv_dir).desired_width(120.0))
                        .on_hover_text(
                            "Subfolder name for TV Series rips within output directory (default: TV)",
                        );
                });

                ui.horizontal(|ui| {
                    ui.label("Minimum Free Disk Space Guard:");
                    ui.add(
                        egui::DragValue::new(state.min_free_gb)
                            .range(1..=500)
                            .suffix(" GB"),
                    )
                    .on_hover_text(
                        "Aborts transcoding if free storage on target volume falls below this threshold",
                    );
                    render_inline_help_icon(
                        ui,
                        "Prevents filling up your drive mid-rip. Recommended: 10 GB for DVDs, 45 GB for Blu-rays.",
                    );
                });
            });

            ui.add_space(6.0);

            ui.group(|ui| {
                ui.label(egui::RichText::new("🎞️ Transcoding & Quality Defaults").strong());
                ui.horizontal_wrapped(|ui| {
                    ui.label("Default Codec:");
                    render_codec_combo(ui, "settings_codec_combo", state.codec);

                    ui.label("Default Profile:");
                    render_profile_combo(ui, "settings_profile_combo", state.profile, false);

                    ui.label("Speed Preset:");
                    render_speed_preset_combo(ui, "settings_preset_combo", state.preset);
                });

                ui.horizontal(|ui| {
                    ui.checkbox(
                        state.hwaccel_fallback,
                        "⚡ Enable GPU Hardware Acceleration (NVENC/VAAPI/QuickSync)",
                    )
                    .on_hover_text(
                        "Automatically falls back to software libx264/libx265 if GPU initialization fails",
                    );
                });
            });

            ui.add_space(6.0);

            ui.group(|ui| {
                ui.label(egui::RichText::new("🔊 Audio & Post-Processing").strong());
                ui.horizontal(|ui| {
                    render_normalize_audio_controls(
                        ui,
                        state.normalize_audio,
                        state.norm_target,
                        "Normalize Volume (EBU R128)",
                        "Target Loudness (LUFS)",
                        Some("Ensures balanced audio levels across action sequences and whispered dialogue"),
                        Some("Broadcast standard is -23 LUFS; streaming platforms use -14 to -16 LUFS"),
                    );
                    render_inline_help_icon(
                        ui,
                        "EBU R128 adjusts perceived loudness so dialogue and explosions stay balanced across your media library.",
                    );
                });

                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(state.nfo, "📄 Generate Kodi / Jellyfin .nfo Metadata Files");
                    ui.checkbox(state.checksum, "🔒 Generate SHA-256 Checksums (.sha256)");
                    ui.checkbox(state.no_eject, "🚫 Do not eject disc upon completion");
                });
            });

            ui.add_space(6.0);

            ui.group(|ui| {
                ui.label(egui::RichText::new("🔔 Automation & Webhooks").strong());
                ui.horizontal_wrapped(|ui| {
                    ui.label("Webhook URL:");
                    ui.add(
                        egui::TextEdit::singleline(state.webhook_url)
                            .hint_text("https://discord.com/api/webhooks/...")
                            .desired_width(320.0),
                    )
                    .on_hover_text(
                        "Sends an automated HTTP POST notification when ripping starts, completes, or fails",
                    );
                    let trimmed_url = state.webhook_url.trim();
                    if !trimmed_url.is_empty() {
                        match crate::infrastructure::system::http::validate_safe_http_url(
                            trimmed_url,
                        ) {
                            Ok(_) => {
                                ui.label(
                                    egui::RichText::new("✓ Valid URL")
                                        .small()
                                        .color(theme::SUCCESS_COLOR),
                                );
                            }
                            Err(_) => {
                                ui.label(
                                    egui::RichText::new("⚠️ Must start with http:// or https://")
                                        .small()
                                        .color(theme::DANGER_COLOR),
                                );
                            }
                        }
                    }
                });
            });

            ui.add_space(6.0);

            ui.group(|ui| {
                ui.label(egui::RichText::new("📝 Application Logging").strong());
                ui.horizontal(|ui| {
                    ui.checkbox(state.file_log_enabled, "Enable Logging to File")
                        .on_hover_text(
                            "When enabled, all application console and transcode logs are appended to the configured log file",
                        );
                });

                ui.horizontal_wrapped(|ui| {
                    ui.label("Log File Path:");
                    ui.add(egui::TextEdit::singleline(state.log_file).desired_width(280.0))
                        .on_hover_text(
                            "Path to the plain-text log file where messages are recorded",
                        );
                    if ui
                        .button("📂 Browse...")
                        .on_hover_text("Browse or choose destination log file")
                        .clicked()
                    {
                        action = Some(SettingsTabAction::BrowseLogFile);
                    }
                    if ui
                        .button("📄 Open Log File")
                        .on_hover_text("Opens the log file with your system default text editor")
                        .clicked()
                    {
                        action = Some(SettingsTabAction::OpenLogFile);
                    }
                });
            });

            ui.add_space(10.0);

            ui.horizontal(|ui| {
                if render_destructive_button(
                    ui,
                    "↺ Reset to Factory Defaults",
                    "Restores all settings and transcoding profiles to standard defaults (confirmation required; undoable)",
                ) {
                    action = Some(SettingsTabAction::ResetDefaults);
                }
            });
        });
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_settings_tab_headless() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut out_dir = "C:\\Videos".to_string();
                let mut films_dir = "Films".to_string();
                let mut tv_dir = "TV".to_string();
                let mut codec = "h264".to_string();
                let mut profile = "standard".to_string();
                let mut preset = "slow".to_string();
                let mut engine = "auto".to_string();
                let mut handbrake_path = "HandBrakeCLI".to_string();
                let mut makemkv_path = "makemkvcon".to_string();
                let mut normalize_audio = true;
                let mut norm_target = -23.0;
                let mut hwaccel_fallback = true;
                let mut min_free_gb = 10u64;
                let mut webhook_url = "http://example.com/webhook".to_string();
                let mut no_eject = false;
                let mut checksum = true;
                let mut nfo = true;
                let mut file_log_enabled = false;
                let mut log_file = "C:\\test.log".to_string();

                let bd_ctx = DiscViewContext::new(
                    crate::domain::entities::disc::OpticalDiscFormat::BluRay,
                    None,
                    "D:\\",
                    true,
                    None,
                );
                let mut state = SettingsTabState {
                    tools: ToolAvailabilitySnapshot::default(),
                    out_dir: &mut out_dir,
                    films_dir: &mut films_dir,
                    tv_dir: &mut tv_dir,
                    codec: &mut codec,
                    profile: &mut profile,
                    preset: &mut preset,
                    engine: &mut engine,
                    handbrake_path: &mut handbrake_path,
                    makemkv_path: &mut makemkv_path,
                    normalize_audio: &mut normalize_audio,
                    norm_target: &mut norm_target,
                    hwaccel_fallback: &mut hwaccel_fallback,
                    min_free_gb: &mut min_free_gb,
                    webhook_url: &mut webhook_url,
                    no_eject: &mut no_eject,
                    checksum: &mut checksum,
                    nfo: &mut nfo,
                    file_log_enabled: &mut file_log_enabled,
                    log_file: &mut log_file,
                };
                assert!(render_settings_tab(ui, &bd_ctx, &mut state).is_none());
            });
        });
    }
}
