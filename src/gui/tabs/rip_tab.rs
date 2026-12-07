//! Single-title movie and 1:1 ISO dump extraction tab.
//! Supports Simple Mode vs Advanced Mode progressive disclosure.
//! Follows Jakob Nielsen's Heuristics #1, #2, #5, #7, #8.

use super::super::components::{
    DEINTERLACE_ALGO_LABELS, DiscViewContext, RipPreflightInput, deinterlace_display_label,
    render_cancel_rip_button, render_codec_combo, render_disc_format_banner,
    render_disk_space_gauge_with_action, render_drive_selector_with_drives, render_dvd_only_button,
    render_engine_selector, render_inline_help_icon, render_normalize_audio_controls,
    render_optional_u8_drag, render_optional_u32_drag, render_primary_action_button,
    render_profile_combo, render_speed_preset_combo, validate_rip_preflight_ext,
};
use super::super::theme;
use crate::domain::entities::disc::TitleStreamDetails;
use eframe::egui;
use std::collections::HashMap;

const COMMON_LANG_CODES: &[(&str, &str)] = &[
    ("", "Any / Default"),
    ("eng", "English (eng)"),
    ("spa", "Spanish (spa)"),
    ("fra", "French (fra)"),
    ("deu", "German (deu)"),
    ("ita", "Italian (ita)"),
    ("jpn", "Japanese (jpn)"),
];

/// Renders a recognition-friendly language selector populated with probed disc languages and common presets.
fn render_language_selector(
    ui: &mut egui::Ui,
    id_salt: &str,
    value: &mut String,
    probed_langs: &[String],
) {
    let selected_label = if value.trim().is_empty() {
        "Any"
    } else {
        value.as_str()
    };
    egui::ComboBox::from_id_salt(id_salt)
        .selected_text(selected_label)
        .width(90.0)
        .show_ui(ui, |ui| {
            for &(code, label) in COMMON_LANG_CODES {
                ui.selectable_value(value, code.to_string(), label);
            }
            for lang in probed_langs {
                if !lang.is_empty()
                    && lang != "und"
                    && !COMMON_LANG_CODES.iter().any(|(c, _)| c == lang)
                {
                    ui.selectable_value(value, lang.clone(), format!("Disc Track ({})", lang));
                }
            }
        });
}

/// Computes a live preview of the resolved movie/ISO output path for Card 3 (Heuristic #6).
pub fn format_rip_output_preview(state: &RipTabState<'_>) -> String {
    let ext = if *state.iso_mode {
        "iso"
    } else if *state.mkv || state.profile.eq_ignore_ascii_case("archival") {
        "mkv"
    } else if *state.transcode
        || (!state.profile.eq_ignore_ascii_case("archival")
            && !state.codec.eq_ignore_ascii_case("copy"))
    {
        "mp4"
    } else {
        "mpg"
    };
    let films_root =
        crate::domain::naming::resolve_films_root_custom(state.out_dir, state.films_dir);
    let title = state.film_name.trim();
    if title.is_empty() {
        films_root
            .join(format!("output.{}", ext))
            .display()
            .to_string()
    } else {
        let clean = crate::domain::value_objects::sanitize_filename(title);
        let safe = if clean.is_empty() {
            "DVD_Rip".to_string()
        } else {
            clean
        };
        let year = state.film_year.trim().parse::<u32>().ok();
        let folder = crate::domain::naming::format_title_folder_name(&safe, year);
        films_root
            .join(&folder)
            .join(format!("{}.{}", folder, ext))
            .display()
            .to_string()
    }
}

/// Borrowed state slice rendered by the primary Rip Disc tab.
pub struct RipTabState<'a> {
    /// Whether Simple Mode is active (`false` reveals Advanced Mode controls).
    pub simple_mode: &'a mut bool,
    /// Selected optical drive path, mount point, or source ISO/directory path.
    pub input_drive: &'a mut String,
    /// Cached list of optical drive paths detected on the system.
    pub detected_drives: &'a [String],
    /// Cached free disk space in gigabytes at the current output directory, if available.
    pub cached_free_disk_gb: Option<f64>,
    /// Minimum free disk space threshold in gigabytes configured by the user.
    pub min_free_gb: u64,
    /// Selected ripping/transcoding engine identifier.
    pub engine: &'a mut String,
    /// User-entered or auto-detected movie or show title.
    pub film_name: &'a mut String,
    /// User-entered or auto-detected release year string.
    pub film_year: &'a mut String,
    /// Recently searched movie/TV titles shown for quick recall.
    pub recent_searches: &'a [String],
    /// Root output directory path for ripped files.
    pub out_dir: &'a mut String,
    /// Recently selected output directories shown for quick recall.
    pub recent_out_dirs: &'a [String],
    /// Subdirectory name under `out_dir` for movie outputs.
    pub films_dir: &'a str,
    /// Subdirectory name under `out_dir` for TV series outputs.
    pub tv_dir: &'a str,
    /// Disc title number to extract (`0` selects the longest/main title automatically).
    pub title_number: &'a mut u32,
    /// Whether to perform a 1:1 raw ISO disc dump.
    pub iso_mode: &'a mut bool,
    /// Whether to package output in a Matroska (`.mkv`) container instead of MP4.
    pub mkv: &'a mut bool,
    /// Whether to re-encode video instead of performing a lossless stream copy.
    pub transcode: &'a mut bool,
    /// Selected encoding quality/device profile name.
    pub profile: &'a mut String,
    /// Selected video codec identifier (e.g., `"h264"`, `"hevc"`, `"av1"`, `"copy"`).
    pub codec: &'a mut String,
    /// Selected encoder speed preset name.
    pub preset: &'a mut String,
    /// Whether video deinterlacing is enabled.
    pub deinterlace: &'a mut bool,
    /// Selected deinterlacing filter algorithm (e.g., `"bwdif"`, `"yadif"`).
    pub deinterlace_algo: &'a mut String,
    /// Whether video denoising (`hqdn3d`) is enabled.
    pub denoise: &'a mut bool,
    /// Whether to fall back to software encoding if hardware acceleration fails.
    pub hwaccel_fallback: &'a mut bool,
    /// Whether to retain all available audio streams from the disc.
    pub all_audio: &'a mut bool,
    /// Whether EBU R128 loudness normalization is enabled.
    pub normalize_audio: &'a mut bool,
    /// Target integrated loudness in LUFS for audio normalization.
    pub norm_target: &'a mut f64,
    /// Whether to output dual audio streams (e.g., stereo AAC plus original surround passthrough).
    pub dual_audio: &'a mut bool,
    /// Preferred ISO-639 audio language filter (e.g., `"eng"`).
    pub audio_lang: &'a mut String,
    /// Whether subtitle extraction/muxing is enabled.
    pub subtitles: &'a mut bool,
    /// Preferred ISO-639 subtitle language filter.
    pub sub_lang: &'a mut String,
    /// Subtitle output format or handling mode.
    pub sub_format: &'a mut String,
    /// Whether to include only forced subtitle tracks.
    pub sub_forced_only: &'a mut bool,
    /// Whether to export subtitles as an external `.srt` sidecar file.
    pub sub_external_srt: &'a mut bool,
    /// Whether OCR conversion of bitmap DVD subtitles to text is enabled.
    pub ocr: &'a mut bool,
    /// Language code passed to Tesseract for subtitle OCR.
    pub ocr_lang: &'a mut String,
    /// Whether automatic black-bar crop detection is enabled.
    pub auto_crop: &'a mut bool,
    /// Whether inverse telecine (IVTC / detelecine) filtering is enabled.
    pub detelecine: &'a mut bool,
    /// Whether to split output into separate files per chapter.
    pub split_chapters: &'a mut bool,
    /// Optional 1-based starting chapter for partial title extraction.
    pub start_chapter: &'a mut Option<u32>,
    /// Optional 1-based ending chapter for partial title extraction.
    pub end_chapter: &'a mut Option<u32>,
    /// Optional multi-angle DVD video angle selection.
    pub angle: &'a mut Option<u32>,
    /// Optional custom Constant Rate Factor (CRF) quality override.
    pub custom_crf: &'a mut Option<u8>,
    /// Probed video, audio, subtitle, and chapter metadata for the current title.
    pub probed_stream_details: Option<&'a TitleStreamDetails>,
    /// Loaded poster artwork texture handle for the matched title, if available.
    pub poster_texture: Option<&'a egui::TextureHandle>,
    /// IMDb/OMDb rating string for the matched title.
    pub rating: &'a str,
    /// Genre string for the matched title.
    pub genre: &'a str,
    /// Plot synopsis for the matched title.
    pub plot: &'a str,
    /// Director credit for the matched title.
    pub director: &'a str,
    /// Cast / actors list for the matched title.
    pub actors: &'a str,
    /// Cached preview thumbnails keyed by disc title number.
    pub title_thumbnails: &'a HashMap<u32, (Vec<u8>, Option<egui::TextureHandle>)>,
}

/// Typed user action emitted by the primary Rip Disc tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RipTabAction {
    /// Triggers optical drive scanning and automatic metadata detection.
    DetectDrive,
    /// Triggers an online OMDb/IMDb metadata search using the entered title.
    SearchMetadata,
    /// Opens the OS folder picker to choose the output directory.
    BrowseOutDir,
    /// Opens the current output directory in the OS file manager.
    OpenOutDir,
    /// Requests capturing a preview thumbnail frame for the specified disc title number.
    PreviewThumb(u32),
    /// Probes the disc title to automatically select an optimal CRF value.
    AutoCrf,
    /// Generates a short encoded video preview sample using the current settings.
    PreviewClip,
    /// Adds the currently configured disc extraction job to the batch queue.
    EnqueueCurrent,
    /// Starts ripping the currently configured disc immediately.
    StartRip,
    /// Requests cancellation of the currently running rip operation.
    CancelRip,
}

/// Renders the primary Rip Disc tab and returns any triggered [`RipTabAction`].
pub fn render_rip_tab(
    ui: &mut egui::Ui,
    disc_ctx: &DiscViewContext<'_>,
    state: &mut RipTabState<'_>,
    is_busy: bool,
) -> Option<RipTabAction> {
    let mut action = None;
    let disc_format = disc_ctx.format;
    let disc_is_encrypted = disc_ctx.is_encrypted;
    let fmt_style = theme::style_for_disc_format(disc_format);

    ui.add_enabled_ui(!is_busy, |ui| {
        ui.horizontal(|ui| {
            ui.heading("🎬 Disc Extraction");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mode_btn_text = if *state.simple_mode {
                    "Switch to 🛠️ Advanced Mode"
                } else {
                    "Switch to ✨ Simple Mode"
                };
                if ui
                    .button(egui::RichText::new(mode_btn_text).small())
                    .clicked()
                {
                    *state.simple_mode = !*state.simple_mode;
                }
            });
        });

        ui.add_space(6.0);

        // 1. Drive & Media Identification Card (no redundant pill — already shown in header + banner)
        ui.group(|ui| {
            ui.label(egui::RichText::new("1. Optical Drive & Disc Source").strong());
            ui.horizontal_wrapped(|ui| {
                render_drive_selector_with_drives(
                    ui,
                    "rip_tab_drive_combo",
                    state.input_drive,
                    state.detected_drives,
                );

                if ui
                    .add_enabled(!is_busy, egui::Button::new(fmt_style.rescan_label))
                    .on_hover_text(
                        "Inspect optical drive for DVD, Blu-ray, or Audio CD, detect copy protection, and query metadata (F5)",
                    )
                    .clicked()
                {
                    action = Some(RipTabAction::DetectDrive);
                }

                ui.separator();
                let iso_label = if disc_format.is_bluray() {
                    "💠 1:1 Archival Blu-ray ISO Dump"
                } else {
                    "📀 1:1 Archival ISO Dump"
                };
                ui.checkbox(state.iso_mode, iso_label).on_hover_text(
                    "Creates an exact bit-for-bit ISO copy without transcoding, preserving full menus and bonus content",
                );
            });

            ui.add_space(4.0);
            render_disc_format_banner(
                ui,
                disc_format,
                disc_ctx.volume_label,
                disc_ctx.drive_path,
                disc_is_encrypted,
            );
        });

        ui.add_space(6.0);

        // 2. Film Metadata Card
        if !*state.iso_mode {
            ui.group(|ui| {
                ui.label(egui::RichText::new("2. Movie Identification & Artwork").strong());

                ui.horizontal(|ui| {
                    if let Some(texture) = state.poster_texture {
                        ui.add(egui::Image::new(texture).max_height(100.0).rounding(4.0));
                    }

                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Movie Title:");
                            ui.add(
                                egui::TextEdit::singleline(state.film_name)
                                    .hint_text("e.g. Inception")
                                    .desired_width(200.0),
                            );

                            if !state.recent_searches.is_empty() {
                                egui::ComboBox::from_id_salt("recent_searches_combo")
                                    .selected_text("Recent ▾")
                                    .width(85.0)
                                    .show_ui(ui, |ui| {
                                        for prev in state.recent_searches {
                                            if ui
                                                .selectable_label(state.film_name == prev, prev)
                                                .clicked()
                                            {
                                                *state.film_name = prev.clone();
                                            }
                                        }
                                    });
                            }

                            ui.label("Year:");
                            ui.add(
                                egui::TextEdit::singleline(state.film_year)
                                    .hint_text("2010")
                                    .desired_width(48.0),
                            );

                            if ui
                                .add_enabled(!is_busy, egui::Button::new("🔍 Match Title Online"))
                                .on_hover_text(
                                    "Match title online (IMDb / OMDb / TMDB) for high-res posters, plot, genre, and exact release year (Ctrl+F)",
                                )
                                .clicked()
                            {
                                action = Some(RipTabAction::SearchMetadata);
                            }
                        });

                        if !state.rating.is_empty() || !state.genre.is_empty() {
                            ui.horizontal(|ui| {
                                if !state.rating.is_empty() {
                                    ui.label(
                                        egui::RichText::new(format!("⭐ {}/10", state.rating))
                                            .strong()
                                            .color(theme::RATING_GOLD),
                                    );
                                }
                                if !state.genre.is_empty() {
                                    ui.label(egui::RichText::new(state.genre).weak().small());
                                }
                            });
                        }

                        if !state.plot.is_empty() {
                            ui.label(egui::RichText::new(state.plot).italics().small());
                        }

                        if !state.director.is_empty() || !state.actors.is_empty() {
                            let mut info = Vec::new();
                            if !state.director.is_empty() {
                                info.push(format!("Director: {}", state.director));
                            }
                            if !state.actors.is_empty() {
                                info.push(format!("Cast: {}", state.actors));
                            }
                            ui.label(egui::RichText::new(info.join(" | ")).weak().small());
                        }
                    });
                });
            });

            ui.add_space(6.0);
        }

        // 3. Destination Directory Card
        ui.group(|ui| {
            ui.label(egui::RichText::new("3. Destination Folder & Output Preview").strong());
            ui.horizontal_wrapped(|ui| {
                ui.label("Base Folder:");
                ui.add(egui::TextEdit::singleline(state.out_dir).desired_width(290.0));

                if !state.recent_out_dirs.is_empty() {
                    egui::ComboBox::from_id_salt("recent_dirs_combo")
                        .selected_text("Recent Folders ▾")
                        .show_ui(ui, |ui| {
                            for dir in state.recent_out_dirs {
                                if ui.selectable_label(state.out_dir == dir, dir).clicked() {
                                    *state.out_dir = dir.clone();
                                }
                            }
                        });
                }

                if ui
                    .button("📂 Browse...")
                    .on_hover_text("Select custom destination base folder (Ctrl+B)")
                    .clicked()
                {
                    action = Some(RipTabAction::BrowseOutDir);
                }

                if ui
                    .button("↗ Open")
                    .on_hover_text("Open current destination directory in File Explorer (Ctrl+O)")
                    .clicked()
                {
                    action = Some(RipTabAction::OpenOutDir);
                }
            });

            let output_preview = format_rip_output_preview(state);
            ui.label(
                egui::RichText::new(format!("Output File Preview: {}", output_preview))
                    .weak()
                    .small(),
            );

            let estimated_required_gb = if disc_format.is_bluray() {
                state.min_free_gb.max(45)
            } else {
                state.min_free_gb.max(10)
            };
            if render_disk_space_gauge_with_action(
                ui,
                state.cached_free_disk_gb,
                estimated_required_gb,
            ) {
                action = Some(RipTabAction::BrowseOutDir);
            }
        });

        ui.add_space(6.0);

        // 4. Transcoder, Quality & Video Profile Card
        if !*state.iso_mode {
            ui.group(|ui| {
                ui.label(egui::RichText::new("4. Transcoder & Video Quality Profile").strong());

                let _ = render_engine_selector(
                    ui,
                    state.engine,
                    disc_format,
                    disc_is_encrypted,
                    disc_ctx.engine_switch_notice,
                );

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                ui.horizontal_wrapped(|ui| {
                    ui.label("Quality Profile:");
                    render_profile_combo(ui, "rip_profile_combo", state.profile, true);

                    if *state.simple_mode {
                        ui.checkbox(state.mkv, "Save as Matroska (.mkv)");
                    }
                });

                if !*state.simple_mode {
                    ui.add_space(4.0);
                    let probed_audio_langs: Vec<String> = state
                        .probed_stream_details
                        .map(|d| d.audio_streams.iter().map(|s| s.language.clone()).collect())
                        .unwrap_or_default();
                    let probed_sub_langs: Vec<String> = state
                        .probed_stream_details
                        .map(|d| {
                            d.subtitle_streams
                                .iter()
                                .map(|s| s.language.clone())
                                .collect()
                        })
                        .unwrap_or_default();

                    egui::CollapsingHeader::new("🎞 Video Codec & Picture Filters")
                        .default_open(true)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.checkbox(state.transcode, "Re-encode Video");
                                ui.checkbox(state.mkv, "Matroska Container (.mkv)");
                                ui.label("Codec:");
                                render_codec_combo(ui, "rip_codec_combo", state.codec);
                                ui.label("Speed:");
                                render_speed_preset_combo(ui, "rip_preset_combo", state.preset);
                            });

                            ui.horizontal_wrapped(|ui| {
                                ui.checkbox(state.deinterlace, "🧹 Deinterlace Video");
                                if *state.deinterlace {
                                    egui::ComboBox::from_id_salt("rip_deint_algo")
                                        .selected_text(deinterlace_display_label(
                                            state.deinterlace_algo,
                                        ))
                                        .show_ui(ui, |ui| {
                                            for &(val, label) in DEINTERLACE_ALGO_LABELS {
                                                ui.selectable_value(
                                                    state.deinterlace_algo,
                                                    val.to_string(),
                                                    label,
                                                );
                                            }
                                        });
                                }
                                ui.checkbox(state.denoise, "✨ Smooth Film Grain (Denoise)")
                                    .on_hover_text("Applies spatial-temporal video noise reduction (hqdn3d)");
                                ui.checkbox(state.hwaccel_fallback, "⚡ GPU Acceleration");
                            });
                        });

                    egui::CollapsingHeader::new("🔊 Audio Tracks & Volume Normalization")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.checkbox(state.all_audio, "Keep All Audio Tracks");
                                render_normalize_audio_controls(
                                    ui,
                                    state.normalize_audio,
                                    state.norm_target,
                                    "🔊 Normalize Volume",
                                    "Target Loudness (LUFS)",
                                    Some("Balances quiet dialogue and loud action scenes (EBU R128)"),
                                    Some("-23 LUFS = broadcast standard; -16 LUFS = streaming/mobile"),
                                );
                                ui.checkbox(state.dual_audio, "📻 Dual Audio (Stereo + Surround)");
                                ui.label("Preferred Language:");
                                render_language_selector(
                                    ui,
                                    "rip_audio_lang_combo",
                                    state.audio_lang,
                                    &probed_audio_langs,
                                );
                            });
                        });

                    egui::CollapsingHeader::new("💬 Subtitles & OCR")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.checkbox(state.subtitles, "Include Subtitles");
                                ui.checkbox(state.sub_forced_only, "Forced Only");
                                ui.checkbox(state.sub_external_srt, "External .srt");
                                ui.checkbox(state.ocr, "🔤 Convert to Text (OCR)");
                                if *state.ocr {
                                    ui.label("OCR Lang:");
                                    ui.add(
                                        egui::TextEdit::singleline(state.ocr_lang)
                                            .hint_text("eng")
                                            .desired_width(40.0),
                                    );
                                }
                                ui.label("Language:");
                                render_language_selector(
                                    ui,
                                    "rip_sub_lang_combo",
                                    state.sub_lang,
                                    &probed_sub_langs,
                                );
                                let bitmap_sub_label = if disc_format.is_bluray() {
                                    "PGS Bitmap (Blu-ray)"
                                } else {
                                    "DVD Bitmap (dvdsub)"
                                };
                                let is_text_sub = matches!(
                                    state.sub_format.trim().to_ascii_lowercase().as_str(),
                                    "srt" | "subrip" | "mov_text"
                                );
                                ui.label("Format:");
                                egui::ComboBox::from_id_salt("rip_sub_fmt")
                                    .selected_text(if is_text_sub {
                                        "Text (.srt)"
                                    } else {
                                        bitmap_sub_label
                                    })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            state.sub_format,
                                            "dvdsub".to_string(),
                                            bitmap_sub_label,
                                        );
                                        ui.selectable_value(
                                            state.sub_format,
                                            "subrip".to_string(),
                                            "Text (.srt)",
                                        );
                                    });
                            });
                        });

                    egui::CollapsingHeader::new("🔬 Title, Chapters, Angles & Quality Probing")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if let Some(details) = state.probed_stream_details {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Probed: {} Chapters | {} Audio | {} Subtitles | {} Angle(s)",
                                            details.chapters.len(),
                                            details.audio_streams.len(),
                                            details.subtitle_streams.len(),
                                            details.angles
                                        ))
                                        .small()
                                        .color(theme::ACCENT_COLOR),
                                    );
                                }
                                render_inline_help_icon(
                                    ui,
                                    "Pro Video Pipeline controls: Auto-Crop removes letterbox bars, IVTC restores 24fps film cadence, and Auto-CRF probes 98% SSIM quality.",
                                );
                            });

                            ui.horizontal_wrapped(|ui| {
                                ui.label("Title #:");
                                ui.add(egui::DragValue::new(state.title_number).range(0..=99));
                                if *state.title_number == 0 {
                                    ui.label(
                                        egui::RichText::new("(Auto-select main feature)")
                                            .weak()
                                            .small(),
                                    );
                                }
                                let active = (*state.title_number).max(1);
                                if let Some((_, Some(texture))) = state.title_thumbnails.get(&active)
                                {
                                    ui.add(egui::Image::new(texture).max_height(28.0).rounding(2.0))
                                        .on_hover_text(format!(
                                            "Title #{} video preview snapshot",
                                            active
                                        ));
                                } else if render_dvd_only_button(
                                    ui,
                                    egui::Button::new("📸 Preview Frame").small(),
                                    disc_format.is_bluray(),
                                    "DVD-Video only: thumbnail preview uses FFmpeg's dvdvideo demuxer.",
                                    "Capture video preview thumbnail from this title",
                                ) {
                                    action = Some(RipTabAction::PreviewThumb(*state.title_number));
                                }
                            });

                            ui.horizontal_wrapped(|ui| {
                                ui.checkbox(state.auto_crop, "✂ Auto-Crop Black Bars")
                                    .on_hover_text(
                                        "Automatically detect and crop letterbox/pillarbox borders (-vf cropdetect)",
                                    );
                                ui.checkbox(state.detelecine, "🎞 Restore 24fps Film (IVTC)")
                                    .on_hover_text(
                                        "Inverse Telecine: restores 29.97fps telecined NTSC film to 23.976fps progressive",
                                    );
                                ui.checkbox(state.split_chapters, "🔪 Split by Chapters")
                                    .on_hover_text(
                                        "Split Play-All / Concert / Anthology titles into one file per chapter",
                                    );

                                ui.separator();
                                render_optional_u32_drag(
                                    ui,
                                    "Ch Start:",
                                    state.start_chapter,
                                    0..=99,
                                    0,
                                    "0 = Start from Chapter 1",
                                );
                                render_optional_u32_drag(
                                    ui,
                                    "End:",
                                    state.end_chapter,
                                    0..=99,
                                    0,
                                    "0 = Rip through final chapter",
                                );
                            });

                            ui.horizontal_wrapped(|ui| {
                                render_optional_u32_drag(
                                    ui,
                                    "Angle:",
                                    state.angle,
                                    1..=9,
                                    1,
                                    "Select multi-angle camera track (1..9)",
                                );
                                ui.separator();
                                render_optional_u8_drag(
                                    ui,
                                    "Quality Factor (CRF):",
                                    state.custom_crf,
                                    0..=40,
                                    "0 = Use profile default; lower CRF (16-22) = higher quality",
                                );

                                let is_bluray = disc_format.is_bluray();
                                if render_dvd_only_button(
                                    ui,
                                    egui::Button::new("🎯 Auto-CRF (98% Quality)"),
                                    is_bluray,
                                    "DVD-Video only: Auto-CRF probing uses FFmpeg's dvdvideo demuxer.",
                                    "Probe video complexity to calculate optimal CRF for 98% SSIM perceptual quality",
                                ) {
                                    action = Some(RipTabAction::AutoCrf);
                                }
                                if render_dvd_only_button(
                                    ui,
                                    egui::Button::new("🎬 Preview 10s Sample"),
                                    is_bluray,
                                    "DVD-Video only: live 10s preview uses FFmpeg's dvdvideo demuxer.",
                                    "Encode a 10-second sample clip with active filters to verify quality before ripping",
                                ) {
                                    action = Some(RipTabAction::PreviewClip);
                                }
                            });
                        });
                }
            });

            ui.add_space(6.0);
        }
    });

    // 5. Execution Controls (consistent across Simple & Advanced modes)
    ui.horizontal(|ui| {
        let preflight = validate_rip_preflight_ext(&RipPreflightInput {
            drive: state.input_drive,
            is_iso: *state.iso_mode,
            is_tv: false,
            title: state.film_name,
            year: state.film_year,
            out_dir: state.out_dir,
            engine: state.engine,
            disc_format,
            is_encrypted: disc_is_encrypted,
            cached_free_disk_gb: state.cached_free_disk_gb,
            min_free_gb: state.min_free_gb,
            start_chapter: *state.start_chapter,
            end_chapter: *state.end_chapter,
        });

        if !is_busy {
            let can_start = preflight.is_ok();
            let btn_text = if *state.iso_mode {
                fmt_style.iso_rip_label
            } else {
                fmt_style.rip_label
            };
            let disabled_tip = preflight
                .as_ref()
                .err()
                .map(|errs| format!("⚠️ Prerequisites incomplete:\n• {}", errs.join("\n• ")));
            if render_primary_action_button(
                ui,
                btn_text,
                can_start,
                theme::primary_action_color(disc_format),
                180.0,
                Some("Start ripping now (Ctrl+R)"),
                disabled_tip.as_deref(),
            ) {
                action = Some(RipTabAction::StartRip);
            }

            let queue_btn = ui.add_enabled(
                can_start,
                egui::Button::new("➕ Add to Queue")
                    .min_size(egui::vec2(130.0, theme::PRIMARY_BTN_SIZE[1])),
            );
            if can_start {
                if queue_btn
                    .on_hover_text("Add this disc to the batch job queue (Ctrl+Q)")
                    .clicked()
                {
                    action = Some(RipTabAction::EnqueueCurrent);
                }
            } else if let Some(ref tip) = disabled_tip {
                queue_btn.on_disabled_hover_text(tip);
            }
        } else if render_cancel_rip_button(
            ui,
            theme::PRIMARY_BTN_SIZE[0],
            "Abort the active ripping operation (Esc)",
        ) {
            action = Some(RipTabAction::CancelRip);
        }
    });

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entities::disc::OpticalDiscFormat;

    #[test]
    fn test_render_rip_tab_headless() {
        let ctx = egui::Context::default();
        let drives = vec!["D:\\".to_string()];
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut input_drive = "D:\\".to_string();
                let mut engine = "auto".to_string();
                let mut film_name = "The Matrix".to_string();
                let mut film_year = "1999".to_string();
                let mut out_dir = "C:\\Videos".to_string();
                let recent_out_dirs = vec!["C:\\Videos".to_string()];
                let mut title_number = 1u32;
                let mut iso_mode = false;
                let mut mkv = false;
                let mut transcode = true;
                let mut profile = "standard".to_string();
                let mut codec = "h264".to_string();
                let mut preset = "superfast".to_string();
                let mut deinterlace = true;
                let mut deinterlace_algo = "bwdif".to_string();
                let mut denoise = false;
                let mut hwaccel_fallback = true;
                let mut all_audio = false;
                let mut normalize_audio = true;
                let mut norm_target = -23.0;
                let mut dual_audio = false;
                let mut audio_lang = "eng".to_string();
                let mut subtitles = true;
                let mut sub_lang = "eng".to_string();
                let mut sub_format = "srt".to_string();
                let mut sub_forced_only = false;
                let mut sub_external_srt = false;
                let mut ocr = false;
                let mut ocr_lang = "eng".to_string();
                let mut auto_crop = false;
                let mut detelecine = false;
                let mut split_chapters = false;
                let mut start_chapter = None;
                let mut end_chapter = None;
                let mut angle = None;
                let mut custom_crf = None;
                let title_thumbnails = HashMap::new();

                for (is_simple, is_busy, fmt, encrypted) in [
                    (true, false, OpticalDiscFormat::DvdVideo, false),
                    (false, false, OpticalDiscFormat::BluRay, true),
                    (false, true, OpticalDiscFormat::DvdVideo, false),
                ] {
                    let mut simple_mode = is_simple;
                    let disc_ctx = DiscViewContext::new(fmt, Some("DISC"), "D:\\", encrypted, None);
                    let mut state = RipTabState {
                        simple_mode: &mut simple_mode,
                        input_drive: &mut input_drive,
                        detected_drives: &drives,
                        cached_free_disk_gb: Some(120.0),
                        min_free_gb: 10,
                        engine: &mut engine,
                        film_name: &mut film_name,
                        film_year: &mut film_year,
                        recent_searches: &["Inception".to_string()],
                        out_dir: &mut out_dir,
                        recent_out_dirs: &recent_out_dirs,
                        films_dir: "Films",
                        tv_dir: "TV",
                        title_number: &mut title_number,
                        iso_mode: &mut iso_mode,
                        mkv: &mut mkv,
                        transcode: &mut transcode,
                        profile: &mut profile,
                        codec: &mut codec,
                        preset: &mut preset,
                        deinterlace: &mut deinterlace,
                        deinterlace_algo: &mut deinterlace_algo,
                        denoise: &mut denoise,
                        hwaccel_fallback: &mut hwaccel_fallback,
                        all_audio: &mut all_audio,
                        normalize_audio: &mut normalize_audio,
                        norm_target: &mut norm_target,
                        dual_audio: &mut dual_audio,
                        audio_lang: &mut audio_lang,
                        subtitles: &mut subtitles,
                        sub_lang: &mut sub_lang,
                        sub_format: &mut sub_format,
                        sub_forced_only: &mut sub_forced_only,
                        sub_external_srt: &mut sub_external_srt,
                        ocr: &mut ocr,
                        ocr_lang: &mut ocr_lang,
                        auto_crop: &mut auto_crop,
                        detelecine: &mut detelecine,
                        split_chapters: &mut split_chapters,
                        start_chapter: &mut start_chapter,
                        end_chapter: &mut end_chapter,
                        angle: &mut angle,
                        custom_crf: &mut custom_crf,
                        probed_stream_details: None,
                        poster_texture: None,
                        rating: "8.7",
                        genre: "Sci-Fi",
                        plot: "A hacker discovers reality.",
                        director: "Wachowskis",
                        actors: "Keanu Reeves",
                        title_thumbnails: &title_thumbnails,
                    };
                    assert!(render_rip_tab(ui, &disc_ctx, &mut state, is_busy).is_none());
                }
            });
        });
    }
}
