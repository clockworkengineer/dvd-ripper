#![cfg(feature = "gui")]

pub mod components;
pub mod controller;
pub mod diagnostics;
pub mod state;
pub mod tabs;
pub mod theme;

use eframe::egui;
use std::path::Path;

pub use controller::{GuiApplicationController, RipTaskSpecification};
pub use diagnostics::{ActiveOperation, RecoveryAction, StatusSeverity, UserFacingError};
pub use state::{DvdRipperApp, SettingsSnapshot, UndoAction};
pub use tabs::ActiveTab;

impl eframe::App for DvdRipperApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render_ui(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_window_state_to_config();
    }
}

impl DvdRipperApp {
    /// Checks extended rip preflight readiness using current GUI state.
    fn is_rip_preflight_ok(&self) -> bool {
        components::disk_guard::validate_rip_preflight_ext(
            &components::disk_guard::RipPreflightInput {
                drive: &self.input_drive,
                is_iso: self.iso_mode,
                is_tv: self.is_tv_mode,
                title: &self.film_name,
                year: &self.film_year,
                out_dir: &self.out_dir,
                engine: &self.engine,
                disc_format: self.detected_disc_format,
                is_encrypted: self.disc_is_encrypted,
                cached_free_disk_gb: self.cached_free_disk_gb,
                min_free_gb: self.min_free_gb,
                start_chapter: self.start_chapter,
                end_chapter: self.end_chapter,
            },
        )
        .is_ok()
    }

    /// Renders the complete desktop GUI frame, polls background events, handles keyboard shortcuts, and displays active tabs and modals.
    pub fn render_ui(&mut self, ctx: &egui::Context) {
        theme::apply_compact_style(ctx);
        self.poll_events(ctx);

        if self.is_busy() {
            // Throttle active progress repaints to ~10 Hz (FFmpeg stats emit ~2 Hz)
            // instead of spinning 100% GPU/CPU at unthrottled display refresh rate.
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }

        // --- Keyboard Shortcuts (Accelerators) - Nielsen Heuristic #7 ---
        let wants_keyboard_input = ctx.wants_keyboard_input();

        let mut shortcut_open_out_dir = false;
        let mut shortcut_search = false;
        let mut shortcut_browse_out = false;
        let mut shortcut_start_rip = false;
        let mut shortcut_enqueue = false;
        let mut shortcut_rescan = false;
        let mut shortcut_undo = false;
        let mut shortcut_toggle_advanced = false;

        ctx.input(|i| {
            let cmd = i.modifiers.ctrl || i.modifiers.command;

            if i.key_pressed(egui::Key::Escape) {
                if !self.close_topmost_modal() && self.is_ripping {
                    self.show_confirm_cancel = true;
                }
                return;
            }

            // Help is always accessible, even while ripping or inside a sub-view
            if i.key_pressed(egui::Key::F1) {
                self.show_help_modal = true;
                return;
            }

            // Do not fire background accelerators while any modal is open
            if self.has_open_modal() {
                return;
            }

            // Tab switching (Ctrl+1 .. Ctrl+6) — always navigable
            if cmd && i.key_pressed(egui::Key::Num1) {
                self.active_tab = ActiveTab::Rip;
            } else if cmd && i.key_pressed(egui::Key::Num2) {
                self.active_tab = ActiveTab::TvSeries;
            } else if cmd && i.key_pressed(egui::Key::Num3) {
                self.active_tab = ActiveTab::Queue;
            } else if cmd && i.key_pressed(egui::Key::Num4) {
                self.active_tab = ActiveTab::Benchmark;
            } else if cmd && i.key_pressed(egui::Key::Num5) {
                self.active_tab = ActiveTab::History;
            } else if cmd && i.key_pressed(egui::Key::Num6) {
                self.active_tab = ActiveTab::Settings;
            }

            if cmd && i.key_pressed(egui::Key::Z) && !wants_keyboard_input {
                shortcut_undo = true;
            }
            if cmd && i.modifiers.shift && i.key_pressed(egui::Key::A) {
                shortcut_toggle_advanced = true;
            }
            if cmd && i.key_pressed(egui::Key::O) {
                shortcut_open_out_dir = true;
            }
            if cmd && i.key_pressed(egui::Key::F) {
                if self.active_tab == ActiveTab::History {
                    self.focus_history_filter = true;
                } else if !self.is_ripping {
                    shortcut_search = true;
                }
            }

            if !self.is_ripping {
                if i.key_pressed(egui::Key::F5) && !self.detecting {
                    shortcut_rescan = true;
                }
                if cmd && i.key_pressed(egui::Key::B) {
                    shortcut_browse_out = true;
                }
                if cmd && i.key_pressed(egui::Key::Q) {
                    shortcut_enqueue = true;
                }
                if (cmd && i.key_pressed(egui::Key::R))
                    || (i.key_pressed(egui::Key::Enter)
                        && !wants_keyboard_input
                        && self.active_tab == ActiveTab::Rip
                        && !self.detecting)
                {
                    shortcut_start_rip = true;
                }
            }
        });

        if shortcut_undo {
            self.perform_undo();
        }
        if shortcut_toggle_advanced {
            self.simple_mode = !self.simple_mode;
            self.save_persisted_preferences();
        }
        if shortcut_open_out_dir {
            let p = Path::new(&self.out_dir);
            if p.exists() {
                self.controller.open_folder(p);
            } else {
                self.status_severity = StatusSeverity::Warning;
                self.status_message = format!("Output folder does not exist yet: {}", self.out_dir);
            }
        }
        if shortcut_search {
            self.trigger_custom_search();
        }
        if shortcut_rescan {
            self.trigger_detection();
        }
        if shortcut_browse_out {
            self.pick_output_dir();
        }
        if shortcut_enqueue && self.is_rip_preflight_ok() {
            self.enqueue_current_disc();
        }
        if shortcut_start_rip && !self.is_busy() && self.is_rip_preflight_ok() {
            self.start_ripping();
        }

        let is_busy = self.is_busy();

        // Drive status state
        let drive_state = if self.is_ripping {
            components::status_banner::SystemDriveState::Ripping
        } else if self.detecting {
            components::status_banner::SystemDriveState::Scanning
        } else if self.status_severity == StatusSeverity::Error {
            components::status_banner::SystemDriveState::Error
        } else if self.input_drive.is_empty() || !self.detected_disc_format.is_present() {
            components::status_banner::SystemDriveState::NoDisc
        } else {
            components::status_banner::SystemDriveState::Ready
        };

        egui::CentralPanel::default()
            .frame(
                egui::Frame::central_panel(&ctx.style())
                    .inner_margin(egui::Margin::symmetric(8.0, 5.0)),
            )
            .show(ctx, |ui| {
                // Header Bar
                ui.horizontal(|ui| {
                    let fmt_style = theme::style_for_disc_format(self.detected_disc_format);
                    ui.heading(format!("{} DVD & Blu-ray Ripper", fmt_style.header_icon));
                    components::status_banner::render_drive_status_pill(ui, drive_state);
                    components::status_banner::render_disc_format_pill(
                        ui,
                        self.detected_disc_format,
                        self.disc_is_encrypted,
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        // Help & About remain accessible at all times, including during active rips (Heuristic #10)
                        if ui
                            .button("ℹ️ About")
                            .on_hover_text("Version, detected external tools, and diagnostics")
                            .clicked()
                        {
                            self.tool_status_dirty = true;
                            self.refresh_tool_availability();
                            self.show_about_modal = true;
                        }
                        if ui
                            .button("❓ Help (F1)")
                            .on_hover_text(
                                "Open searchable User Guide, Glossary, and Keyboard Shortcuts",
                            )
                            .clicked()
                        {
                            self.show_help_modal = true;
                        }
                    });
                });

                ui.add_space(3.0);

                // Tab Navigation Bar (remains navigable during active rips; displays live Queue/History badges)
                tabs::render_tab_bar_with_badges(
                    ui,
                    &mut self.active_tab,
                    self.is_ripping,
                    self.queued_jobs.len(),
                    self.history.len(),
                );

                ui.add_space(4.0);

                // Inline Error Recovery & Undo Banners (rendered right under tabs only when active)
                if let Some(err) = self.last_error.clone() {
                    if let Some(act) = components::status_banner::render_error_recovery_banner(
                        ui,
                        &err,
                        &mut self.show_error_tech_details,
                    ) {
                        match act {
                            components::status_banner::ErrorBannerAction::Dismiss => {
                                self.last_error = None;
                                self.show_error_tech_details = false;
                            }
                            components::status_banner::ErrorBannerAction::Recover(rec) => {
                                self.apply_recovery_action(rec);
                            }
                        }
                    }
                    ui.add_space(3.0);
                }

                if let Some(ref undo) = self.undo_action {
                    let summary = undo.summary();
                    if let Some(act) = components::status_banner::render_undo_banner(ui, &summary) {
                        match act {
                            components::status_banner::UndoBannerAction::Undo => {
                                self.perform_undo();
                            }
                            components::status_banner::UndoBannerAction::Dismiss => {
                                self.undo_action = None;
                            }
                        }
                    }
                    ui.add_space(3.0);
                }

                // Scrollable Active Tab Content + Progress Telemetry & Logs directly beneath (no empty gap)
                egui::ScrollArea::vertical()
                    .id_salt("active_tab_scroll")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        match self.active_tab {
                            ActiveTab::Rip => {
                                let prev_engine = self.engine.clone();
                                let prev_simple_mode = self.simple_mode;
                                let disc_ctx = components::DiscViewContext::new(
                                    self.detected_disc_format,
                                    self.detected_volume_label.as_deref(),
                                    &self.detected_drive_path,
                                    self.disc_is_encrypted,
                                    self.engine_switch_notice.as_deref(),
                                );
                                let mut state = tabs::rip_tab::RipTabState {
                                    simple_mode: &mut self.simple_mode,
                                    input_drive: &mut self.input_drive,
                                    detected_drives: &self.cached_drives,
                                    cached_free_disk_gb: self.cached_free_disk_gb,
                                    min_free_gb: self.min_free_gb,
                                    engine: &mut self.engine,
                                    film_name: &mut self.film_name,
                                    film_year: &mut self.film_year,
                                    recent_searches: &self.recent_searches,
                                    out_dir: &mut self.out_dir,
                                    recent_out_dirs: &self.recent_out_dirs,
                                    films_dir: &self.films_dir,
                                    tv_dir: &self.tv_dir,
                                    title_number: &mut self.title_number,
                                    iso_mode: &mut self.iso_mode,
                                    mkv: &mut self.mkv,
                                    transcode: &mut self.transcode,
                                    profile: &mut self.profile,
                                    codec: &mut self.codec,
                                    preset: &mut self.preset,
                                    deinterlace: &mut self.deinterlace,
                                    deinterlace_algo: &mut self.deinterlace_algo,
                                    denoise: &mut self.denoise,
                                    hwaccel_fallback: &mut self.hwaccel_fallback,
                                    all_audio: &mut self.all_audio,
                                    normalize_audio: &mut self.normalize_audio,
                                    norm_target: &mut self.norm_target,
                                    dual_audio: &mut self.dual_audio,
                                    audio_lang: &mut self.audio_lang,
                                    subtitles: &mut self.subtitles,
                                    sub_lang: &mut self.sub_lang,
                                    sub_format: &mut self.sub_format,
                                    sub_forced_only: &mut self.sub_forced_only,
                                    sub_external_srt: &mut self.sub_external_srt,
                                    ocr: &mut self.ocr,
                                    ocr_lang: &mut self.ocr_lang,
                                    auto_crop: &mut self.auto_crop,
                                    detelecine: &mut self.detelecine,
                                    split_chapters: &mut self.split_chapters,
                                    start_chapter: &mut self.start_chapter,
                                    end_chapter: &mut self.end_chapter,
                                    angle: &mut self.angle,
                                    custom_crf: &mut self.custom_crf,
                                    probed_stream_details: self.probed_stream_details.as_ref(),
                                    poster_texture: self.poster_texture.as_ref(),
                                    rating: &self.rating,
                                    genre: &self.genre,
                                    plot: &self.plot,
                                    director: &self.director,
                                    actors: &self.actors,
                                    title_thumbnails: &self.title_thumbnails,
                                };
                                let action = tabs::rip_tab::render_rip_tab(
                                    ui, &disc_ctx, &mut state, is_busy,
                                );

                                if self.engine != prev_engine
                                    || self.simple_mode != prev_simple_mode
                                {
                                    if self.engine != prev_engine {
                                        self.engine_switch_notice = None;
                                    }
                                    self.save_persisted_preferences();
                                }

                                if let Some(act) = action {
                                    use tabs::rip_tab::RipTabAction;
                                    match act {
                                        RipTabAction::DetectDrive => self.trigger_detection(),
                                        RipTabAction::SearchMetadata => {
                                            self.trigger_custom_search()
                                        }
                                        RipTabAction::BrowseOutDir => self.pick_output_dir(),
                                        RipTabAction::OpenOutDir => {
                                            let p = Path::new(&self.out_dir);
                                            if p.exists() {
                                                self.controller.open_folder(p);
                                            } else {
                                                self.status_severity = StatusSeverity::Warning;
                                                self.status_message = format!(
                                                    "Output folder does not exist yet: {}",
                                                    self.out_dir
                                                );
                                            }
                                        }
                                        RipTabAction::PreviewThumb(t) => {
                                            self.trigger_thumbnail_preview(t)
                                        }
                                        RipTabAction::AutoCrf => self.trigger_auto_crf(),
                                        RipTabAction::PreviewClip => self.trigger_preview_clip(),
                                        RipTabAction::EnqueueCurrent => self.enqueue_current_disc(),
                                        RipTabAction::StartRip => self.start_ripping(),
                                        RipTabAction::CancelRip => self.show_confirm_cancel = true,
                                    }
                                }
                            }
                            ActiveTab::Queue => {
                                if let Some(act) = tabs::queue_tab::render_queue_tab(
                                    ui,
                                    &self.queued_jobs,
                                    &mut self.spool_mode,
                                    is_busy,
                                ) {
                                    use tabs::queue_tab::QueueTabAction;
                                    let queue_repo =
                                        self.controller.container().job_queue_repo.clone();
                                    match act {
                                        QueueTabAction::EnqueueCurrent => {
                                            self.enqueue_current_disc()
                                        }
                                        QueueTabAction::ProcessNext => self.start_next_queued_job(),
                                        QueueTabAction::MoveUp(id) => {
                                            queue_repo.move_job_up(&id);
                                            self.queued_jobs = queue_repo.list_jobs();
                                        }
                                        QueueTabAction::MoveDown(id) => {
                                            queue_repo.move_job_down(&id);
                                            self.queued_jobs = queue_repo.list_jobs();
                                        }
                                        QueueTabAction::RemoveJob(id) => {
                                            if let Some(removed) = self
                                                .queued_jobs
                                                .iter()
                                                .find(|j| j.id == id)
                                                .cloned()
                                            {
                                                self.undo_action = Some(
                                                    UndoAction::RemovedQueueJob(Box::new(removed)),
                                                );
                                            }
                                            queue_repo.remove_job(&id);
                                            self.queued_jobs = queue_repo.list_jobs();
                                        }
                                        QueueTabAction::ClearQueue => {
                                            if !self.queued_jobs.is_empty() {
                                                self.show_confirm_clear_queue = true;
                                            }
                                        }
                                    }
                                }
                            }
                            ActiveTab::TvSeries => {
                                let prev_engine = self.engine.clone();
                                let disc_ctx = components::DiscViewContext::new(
                                    self.detected_disc_format,
                                    self.detected_volume_label.as_deref(),
                                    &self.detected_drive_path,
                                    self.disc_is_encrypted,
                                    self.engine_switch_notice.as_deref(),
                                );
                                let mut state = tabs::tv_tab::TvTabState {
                                    engine: &mut self.engine,
                                    input_drive: &self.input_drive,
                                    out_dir: &self.out_dir,
                                    cached_free_disk_gb: self.cached_free_disk_gb,
                                    min_free_gb: self.min_free_gb,
                                    show_name: &mut self.film_name,
                                    season_number: &mut self.season_number,
                                    start_episode: &mut self.start_episode,
                                    end_episode: &mut self.end_episode,
                                    auto_boxset: &mut self.auto_boxset,
                                    all_episodes: &mut self.all_episodes,
                                    detected_episodes: &self.detected_episodes,
                                    completed_episodes: &self.completed_episodes,
                                    current_ripping_title: self.current_ripping_title,
                                    title_thumbnails: &self.title_thumbnails,
                                };
                                let outcome =
                                    tabs::tv_tab::render_tv_tab(ui, &disc_ctx, &mut state, is_busy);

                                if self.engine != prev_engine {
                                    self.engine_switch_notice = None;
                                    self.save_persisted_preferences();
                                }
                                if outcome.range_changed {
                                    self.update_detected_episode_names();
                                }
                                if outcome.scan_disc {
                                    self.trigger_tv_scan();
                                }
                                if let Some(t) = outcome.preview_thumb {
                                    self.trigger_thumbnail_preview(t);
                                }
                                if outcome.start_batch_rip {
                                    self.all_episodes = true;
                                    self.is_tv_mode = true;
                                    self.start_ripping();
                                }
                                if outcome.cancel_rip {
                                    self.show_confirm_cancel = true;
                                }
                            }
                            ActiveTab::Benchmark => {
                                let disc_ctx = components::DiscViewContext::new(
                                    self.detected_disc_format,
                                    self.detected_volume_label.as_deref(),
                                    &self.detected_drive_path,
                                    self.disc_is_encrypted,
                                    self.engine_switch_notice.as_deref(),
                                );
                                let bench_requested = ui
                                    .add_enabled_ui(!is_busy, |ui| {
                                        tabs::benchmark_tab::render_benchmark_tab(
                                            ui,
                                            &mut self.input_drive,
                                            &self.cached_drives,
                                            &disc_ctx,
                                            self.benchmark_report.as_ref(),
                                            is_busy,
                                        )
                                    })
                                    .inner;
                                if bench_requested {
                                    self.trigger_benchmark();
                                }
                            }
                            ActiveTab::History => {
                                let action = tabs::history_tab::render_history_tab_with_focus(
                                    ui,
                                    &self.history,
                                    &mut self.history_filter,
                                    &mut self.focus_history_filter,
                                    is_busy,
                                );
                                if let Some(act) = action {
                                    use tabs::history_tab::HistoryTabAction;
                                    match act {
                                        HistoryTabAction::RequestClear => {
                                            self.show_confirm_clear = true
                                        }
                                        HistoryTabAction::OpenFolder(path) => {
                                            self.controller.open_folder(&path)
                                        }
                                        HistoryTabAction::MissingPath(missing) => {
                                            self.status_severity = StatusSeverity::Warning;
                                            self.status_message = format!(
                                                "File or folder no longer exists on disk: {}",
                                                missing
                                            );
                                        }
                                    }
                                }
                            }
                            ActiveTab::Settings => {
                                let prev_engine = self.engine.clone();
                                let prev_handbrake = self.handbrake_path.clone();
                                let prev_makemkv = self.makemkv_path.clone();
                                let prev_log_enabled = self.file_log_enabled;
                                let prev_log_file = self.log_file.clone();

                                let disc_ctx = components::DiscViewContext::new(
                                    self.detected_disc_format,
                                    self.detected_volume_label.as_deref(),
                                    &self.detected_drive_path,
                                    self.disc_is_encrypted,
                                    self.engine_switch_notice.as_deref(),
                                );
                                let tools = self.cached_tool_status;
                                let action = ui
                                    .add_enabled_ui(!is_busy, |ui| {
                                        let mut state = tabs::settings_tab::SettingsTabState {
                                            out_dir: &mut self.out_dir,
                                            films_dir: &mut self.films_dir,
                                            tv_dir: &mut self.tv_dir,
                                            codec: &mut self.codec,
                                            profile: &mut self.profile,
                                            preset: &mut self.preset,
                                            engine: &mut self.engine,
                                            handbrake_path: &mut self.handbrake_path,
                                            makemkv_path: &mut self.makemkv_path,
                                            tools,
                                            normalize_audio: &mut self.normalize_audio,
                                            norm_target: &mut self.norm_target,
                                            hwaccel_fallback: &mut self.hwaccel_fallback,
                                            min_free_gb: &mut self.min_free_gb,
                                            webhook_url: &mut self.webhook_url,
                                            no_eject: &mut self.no_eject,
                                            checksum: &mut self.checksum,
                                            nfo: &mut self.nfo,
                                            file_log_enabled: &mut self.file_log_enabled,
                                            log_file: &mut self.log_file,
                                        };
                                        tabs::settings_tab::render_settings_tab(
                                            ui, &disc_ctx, &mut state,
                                        )
                                    })
                                    .inner;

                                if self.engine != prev_engine
                                    || self.handbrake_path != prev_handbrake
                                    || self.makemkv_path != prev_makemkv
                                    || self.file_log_enabled != prev_log_enabled
                                    || self.log_file != prev_log_file
                                {
                                    if self.engine != prev_engine {
                                        self.engine_switch_notice = None;
                                    }
                                    if self.handbrake_path != prev_handbrake
                                        || self.makemkv_path != prev_makemkv
                                    {
                                        self.tool_status_dirty = true;
                                    }
                                    self.save_persisted_preferences();
                                }

                                if let Some(act) = action {
                                    use tabs::settings_tab::SettingsTabAction;
                                    match act {
                                        SettingsTabAction::BrowseOutDir => self.pick_output_dir(),
                                        SettingsTabAction::BrowseHandBrake => {
                                            self.pick_handbrake_binary()
                                        }
                                        SettingsTabAction::BrowseMakeMkv => {
                                            self.pick_makemkv_binary()
                                        }
                                        SettingsTabAction::BrowseLogFile => self.pick_log_file(),
                                        SettingsTabAction::OpenLogFile => self.open_log_file(),
                                        SettingsTabAction::ResetDefaults => {
                                            self.show_confirm_reset_settings = true;
                                        }
                                    }
                                }
                            }
                        }

                        ui.add_space(4.0);

                        components::status_banner::render_telemetry_bar_with_state(
                            ui,
                            self.is_ripping,
                            self.detecting,
                            self.active_operation,
                            self.status_severity,
                            self.progress_percent,
                            &self.fps,
                            &self.speed,
                            &self.status_message,
                            self.start_time,
                            self.eta_seconds,
                        );

                        ui.add_space(2.0);

                        if let Some(log_act) =
                            components::status_banner::render_collapsible_log_drawer_with_actions(
                                ui,
                                &self.logs,
                                &mut self.force_open_logs,
                            )
                        {
                            match log_act {
                                components::status_banner::LogDrawerAction::CopyAll => {
                                    let joined =
                                        self.logs.iter().cloned().collect::<Vec<_>>().join("\n");
                                    ctx.output_mut(|o| o.copied_text = joined);
                                    self.status_severity = StatusSeverity::Info;
                                    self.status_message =
                                        "Copied console logs to clipboard.".to_string();
                                }
                                components::status_banner::LogDrawerAction::Clear => {
                                    self.logs.clear();
                                }
                            }
                        }
                    });
            });

        // Modals & Overlays with backdrop scrim (Nielsen Heuristic #3 & #5)
        if self.has_open_modal() {
            let _ = components::dialogs::render_modal_scrim(ctx);
        }

        self.render_search_modal(ctx);
        components::dialogs::render_about_modal_with_diagnostics(
            ctx,
            &mut self.show_about_modal,
            &self.ffmpeg_path,
            self.cached_tool_status,
            &self.subwindow_rects,
        );
        components::dialogs::render_help_modal_searchable(
            ctx,
            &mut self.show_help_modal,
            &mut self.help_search_query,
            &self.subwindow_rects,
        );

        let mut do_cancel = false;
        components::dialogs::render_confirm_cancel_dialog(
            ctx,
            &mut self.show_confirm_cancel,
            self.progress_percent,
            &self.subwindow_rects,
            || do_cancel = true,
        );
        if do_cancel {
            self.cancel_ripping();
        }

        let mut do_clear_history = false;
        let count = self.history.len();
        components::dialogs::render_confirm_clear_history_dialog(
            ctx,
            &mut self.show_confirm_clear,
            count,
            &self.subwindow_rects,
            || do_clear_history = true,
        );
        if do_clear_history {
            self.history.clear();
            let _ = self.controller.clear_history(None);
            self.status_severity = StatusSeverity::Info;
            self.status_message = "Cleared local ripping history.".to_string();
        }

        let mut do_clear_queue = false;
        let queue_count = self.queued_jobs.len();
        components::dialogs::render_confirm_clear_queue_dialog(
            ctx,
            &mut self.show_confirm_clear_queue,
            queue_count,
            &self.subwindow_rects,
            || do_clear_queue = true,
        );
        if do_clear_queue {
            let saved_jobs = self.queued_jobs.clone();
            let queue_repo = self.controller.container().job_queue_repo.clone();
            queue_repo.clear_queue();
            self.queued_jobs.clear();
            if !saved_jobs.is_empty() {
                self.undo_action = Some(UndoAction::ClearedQueue(saved_jobs));
            }
        }

        let mut do_reset_settings = false;
        components::dialogs::render_confirm_reset_settings_dialog(
            ctx,
            &mut self.show_confirm_reset_settings,
            &self.subwindow_rects,
            || do_reset_settings = true,
        );
        if do_reset_settings {
            let snapshot = self.capture_settings_snapshot();
            self.reset_to_defaults();
            self.save_persisted_preferences();
            self.undo_action = Some(UndoAction::ResetSettings(Box::new(snapshot)));
            self.status_severity = StatusSeverity::Info;
            self.status_message = "Settings restored to factory defaults.".to_string();
        }

        // Synchronize and persist main window and subwindow position & size
        self.sync_window_state(ctx);
    }
}

/// Builds an [`egui::ViewportBuilder`] initialized with saved window position, size, and maximized state from [`crate::config::AppConfig`].
pub fn build_viewport_from_config(cfg: &crate::config::AppConfig) -> egui::ViewportBuilder {
    let [default_width, default_height] = cfg
        .window_width
        .zip(cfg.window_height)
        .and_then(|(w, h)| state::sanitize_window_size(w, h, 520.0))
        .unwrap_or([860.0, 660.0]);

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([default_width, default_height])
        .with_min_inner_size([760.0, 520.0])
        .with_title("DVD & Blu-ray Ripper (Movies & TV Series)");

    if let Some([x, y]) = cfg
        .window_pos_x
        .zip(cfg.window_pos_y)
        .and_then(|(x, y)| state::sanitize_window_pos(x, y))
    {
        viewport = viewport.with_position(egui::pos2(x, y));
    }

    if cfg.window_maximized == Some(true) {
        viewport = viewport.with_maximized(true);
    }

    viewport
}

/// Entry point to launch the native eframe desktop window.
pub fn run_gui() -> eframe::Result<()> {
    let cfg = crate::config::load_config(None);
    let mut viewport = build_viewport_from_config(&cfg);

    let icon_bytes = include_bytes!("../../assets/icon.png");
    if let Ok(img) = image::load_from_memory(icon_bytes) {
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        let icon_data = egui::IconData {
            rgba: rgba.into_raw(),
            width: w,
            height: h,
        };
        viewport = viewport.with_icon(icon_data);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "DVD Ripper",
        options,
        Box::new(|cc| Ok(Box::new(DvdRipperApp::new(cc)))),
    )
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;
    use crate::domain::entities::ProgressEvent;

    #[test]
    fn test_cancel_ripping_cleans_up_progress_bar_and_stats() {
        let mut app = DvdRipperApp::default();
        app.is_ripping = true;
        app.progress_percent = 0.55;
        app.fps = "42.1".to_string();
        app.speed = "1.9x".to_string();
        app.status_message = "Ripping in progress... (55.0%)".to_string();

        app.cancel_ripping();

        assert!(!app.is_ripping);
        assert!(!app.detecting);
        assert_eq!(app.progress_percent, 0.0);
        assert_eq!(app.fps, "N/A");
        assert_eq!(app.speed, "N/A");
        assert_eq!(app.status_message, "Ripping process cancelled by user.");
    }

    #[test]
    fn test_process_events_ignores_late_progress_events_when_cancelled() {
        let mut app = DvdRipperApp::default();
        app.is_ripping = false;
        app.progress_percent = 0.0;
        app.fps = "N/A".to_string();
        app.speed = "N/A".to_string();

        let _ = app.event_tx.send(ProgressEvent::Progress {
            percent: 85.0,
            fps: "45.0".to_string(),
            speed: "2.0x".to_string(),
        });

        app.process_events();

        assert_eq!(app.progress_percent, 0.0);
        assert_eq!(app.fps, "N/A");
        assert_eq!(app.speed, "N/A");
    }

    #[test]
    fn test_process_events_handles_cancelled_error_event_cleanly() {
        let mut app = DvdRipperApp::default();
        app.is_ripping = true;
        app.progress_percent = 0.40;
        app.fps = "30.0".to_string();
        app.speed = "1.2x".to_string();

        let _ = app.event_tx.send(ProgressEvent::Error(
            "Ripping process cancelled by user.".to_string(),
        ));

        app.process_events();

        assert!(!app.is_ripping);
        assert_eq!(app.progress_percent, 0.0);
        assert_eq!(app.fps, "N/A");
        assert_eq!(app.speed, "N/A");
        assert_eq!(app.status_message, "Ripping process cancelled by user.");
    }

    #[test]
    fn test_gui_default_out_dir_is_sensible() {
        let app = DvdRipperApp::default();
        assert!(!app.out_dir.is_empty());
        assert!(
            app.out_dir.contains("DVD Rips")
                || app.out_dir.contains("Videos")
                || std::path::Path::new(&app.out_dir).is_absolute()
        );
    }

    #[test]
    fn test_gui_mode_change_preserves_custom_out_dir() {
        let mut app = DvdRipperApp::default();
        app.out_dir = "D:\\MyCustomRips".to_string();

        app.is_tv_mode = true;
        assert_eq!(app.out_dir, "D:\\MyCustomRips");

        app.is_tv_mode = false;
        assert_eq!(app.out_dir, "D:\\MyCustomRips");
    }

    #[test]
    fn test_active_tab_labels_and_switching() {
        let mut app = DvdRipperApp::default();
        assert_eq!(app.active_tab, ActiveTab::Rip);

        app.active_tab = ActiveTab::TvSeries;
        assert_eq!(app.active_tab.label(), "📺 TV Box Sets");

        app.active_tab = ActiveTab::Benchmark;
        assert_eq!(app.active_tab.label(), "⚡ Benchmark");

        app.active_tab = ActiveTab::History;
        assert_eq!(app.active_tab.label(), "📜 History");

        app.active_tab = ActiveTab::Settings;
        assert_eq!(app.active_tab.label(), "⚙️ Settings");
    }

    #[test]
    fn test_preflight_validation_guard() {
        use crate::gui::components::disk_guard::validate_preflight_checks;

        // Missing drive
        let err1 = validate_preflight_checks("", false, false, "Inception", "C:\\Out");
        assert!(err1.is_err());

        // Missing title in movie mode
        let err2 = validate_preflight_checks("D:\\", false, false, "", "C:\\Out");
        assert!(err2.is_err());

        // ISO mode does not require movie title
        let ok_iso = validate_preflight_checks("D:\\", true, false, "", "C:\\Out");
        assert!(ok_iso.is_ok());

        // TV mode requires show name
        let err_tv = validate_preflight_checks("D:\\", false, true, "", "C:\\Out");
        assert!(err_tv.is_err());

        // Valid movie
        let ok_movie = validate_preflight_checks("D:\\", false, false, "Inception", "C:\\Out");
        assert!(ok_movie.is_ok());
    }

    #[test]
    fn test_render_ui_across_all_tabs_and_modals() {
        let ctx = egui::Context::default();

        for tab in ActiveTab::ALL {
            let mut app = DvdRipperApp::default();
            app.active_tab = tab;
            app.is_ripping = false;
            app.detecting = false;
            app.show_about_modal = true;
            app.show_help_modal = true;
            app.show_confirm_cancel = true;
            app.show_confirm_clear = true;
            app.history = vec![crate::domain::entities::RipRecord::new(
                "Test", "Movie", "out.mp4", "Success",
            )];

            let _ = ctx.run(Default::default(), |ctx| {
                app.render_ui(ctx);
            });
        }

        // Test busy ripping state
        let mut busy_app = DvdRipperApp::default();
        busy_app.is_ripping = true;
        busy_app.status_message = "Error: optical drive disc read failed".to_string();
        let _ = ctx.run(Default::default(), |ctx| {
            busy_app.render_ui(ctx);
        });

        // Test empty drive state
        let mut empty_app = DvdRipperApp::default();
        empty_app.input_drive.clear();
        let _ = ctx.run(Default::default(), |ctx| {
            empty_app.render_ui(ctx);
        });
    }

    #[test]
    fn test_render_ui_cancel_button_and_disabled_state_when_ripping() {
        let ctx = egui::Context::default();

        for tab in ActiveTab::ALL {
            let mut app = DvdRipperApp::default();
            app.active_tab = tab;
            app.is_ripping = true;
            app.progress_percent = 0.42;
            app.film_name = "Firefly".to_string();

            let _ = ctx.run(Default::default(), |ctx| {
                app.render_ui(ctx);
            });

            assert!(app.is_ripping);
        }
    }

    #[test]
    fn test_build_viewport_from_config_restores_position_and_size() {
        let cfg = crate::config::AppConfig {
            window_pos_x: Some(240.0),
            window_pos_y: Some(120.0),
            window_width: Some(1120.0),
            window_height: Some(980.0),
            window_maximized: Some(true),
            ..Default::default()
        };
        let vp = build_viewport_from_config(&cfg);
        assert_eq!(vp.position, Some(egui::pos2(240.0, 120.0)));
        assert_eq!(vp.inner_size, Some(egui::vec2(1120.0, 980.0)));
        assert_eq!(vp.maximized, Some(true));

        // Out-of-bounds / minimized coordinates fall back to safe defaults
        let invalid_cfg = crate::config::AppConfig {
            window_pos_x: Some(-32000.0),
            window_pos_y: Some(-32000.0),
            window_width: Some(200.0),
            window_height: Some(200.0),
            ..Default::default()
        };
        let vp_fallback = build_viewport_from_config(&invalid_cfg);
        assert_eq!(vp_fallback.position, None);
        assert_eq!(vp_fallback.inner_size, Some(egui::vec2(860.0, 660.0)));
    }

    #[test]
    fn test_bluray_detection_switches_incompatible_dvd_transcoder() {
        let mut app = DvdRipperApp::default();
        app.engine = "ffmpeg".to_string();

        // Inserting a Blu-ray with AACS must auto-switch away from DVD-only ffmpeg
        let _ = app.event_tx.send(ProgressEvent::DiscFormatDetected {
            format: crate::domain::entities::disc::OpticalDiscFormat::BluRay,
            volume_label: Some("DUNE_PART_TWO".to_string()),
            drive_path: "D:\\".to_string(),
            is_encrypted: true,
        });
        app.process_events();

        assert_eq!(
            app.detected_disc_format,
            crate::domain::entities::disc::OpticalDiscFormat::BluRay
        );
        assert!(app.disc_is_encrypted);
        assert_eq!(app.detected_volume_label.as_deref(), Some("DUNE_PART_TWO"));
        assert_eq!(app.engine, "auto");
        assert!(app.engine_switch_notice.is_some());

        // Switching to native on unencrypted Blu-ray also auto-switches to auto
        app.engine = "native".to_string();
        app.apply_detected_disc_format(
            crate::domain::entities::disc::OpticalDiscFormat::BluRay,
            Some("HOME_BD".to_string()),
            "D:\\".to_string(),
            false,
        );
        assert_eq!(app.engine, "auto");

        // Selecting MakeMKV on Blu-ray is preserved
        app.engine = "makemkv+ffmpeg".to_string();
        app.engine_switch_notice = None;
        app.apply_detected_disc_format(
            crate::domain::entities::disc::OpticalDiscFormat::BluRay,
            Some("DUNE_PART_TWO".to_string()),
            "D:\\".to_string(),
            true,
        );
        assert_eq!(app.engine, "makemkv+ffmpeg");
        assert!(app.engine_switch_notice.is_none());

        // Inserting a DVD-Video preserves DVD engines such as native and ffmpeg
        app.engine = "native".to_string();
        app.apply_detected_disc_format(
            crate::domain::entities::disc::OpticalDiscFormat::DvdVideo,
            Some("THE_MATRIX".to_string()),
            "D:\\".to_string(),
            false,
        );
        assert_eq!(
            app.detected_disc_format,
            crate::domain::entities::disc::OpticalDiscFormat::DvdVideo
        );
        assert_eq!(app.engine, "native");
    }

    #[test]
    fn test_render_ui_distinguishes_dvd_and_bluray_across_tabs() {
        let ctx = egui::Context::default();
        for (format, encrypted, label) in [
            (
                crate::domain::entities::disc::OpticalDiscFormat::DvdVideo,
                false,
                Some("ALIENS_DVD"),
            ),
            (
                crate::domain::entities::disc::OpticalDiscFormat::BluRay,
                false,
                Some("HOME_BDMV"),
            ),
            (
                crate::domain::entities::disc::OpticalDiscFormat::BluRay,
                true,
                Some("BLADE_RUNNER_BD"),
            ),
            (
                crate::domain::entities::disc::OpticalDiscFormat::AudioCd,
                false,
                Some("AUDIO_CD"),
            ),
        ] {
            for tab in [
                ActiveTab::Rip,
                ActiveTab::TvSeries,
                ActiveTab::Benchmark,
                ActiveTab::Settings,
            ] {
                let mut app = DvdRipperApp::default();
                app.active_tab = tab;
                app.simple_mode = false;
                app.apply_detected_disc_format(
                    format,
                    label.map(str::to_string),
                    "D:\\".to_string(),
                    encrypted,
                );
                let _ = ctx.run(Default::default(), |ctx| {
                    app.render_ui(ctx);
                });
            }
        }
    }

    #[test]
    fn test_error_event_sets_structured_recovery_and_severity() {
        let mut app = DvdRipperApp::default();
        app.is_ripping = true;
        app.active_operation = Some(ActiveOperation::Ripping);
        app.status_severity = StatusSeverity::Busy;

        let _ = app.event_tx.send(ProgressEvent::Error(
            "Blu-ray AACS encrypted disc".to_string(),
        ));
        app.process_events();

        assert!(!app.is_ripping);
        assert_eq!(app.active_operation, None);
        assert_eq!(app.status_severity, StatusSeverity::Error);
        let err = app
            .last_error
            .as_ref()
            .expect("structured error must be set");
        assert_eq!(
            err.recovery_action,
            Some(RecoveryAction::SwitchEngineToAuto)
        );

        // Applying recovery action switches engine to auto and clears banner
        app.engine = "ffmpeg".to_string();
        app.apply_recovery_action(RecoveryAction::SwitchEngineToAuto);
        assert_eq!(app.engine, "auto");
        assert!(app.last_error.is_none());
        assert_eq!(app.status_severity, StatusSeverity::Info);
    }

    #[test]
    fn test_undo_settings_reset_and_modal_close_order() {
        let mut app = DvdRipperApp::default();
        app.codec = "hevc".to_string();
        app.min_free_gb = 25;

        let snap = app.capture_settings_snapshot();
        app.reset_to_defaults();
        assert_eq!(app.codec, "h264");
        app.undo_action = Some(UndoAction::ResetSettings(Box::new(snap)));
        assert!(app.perform_undo());
        assert_eq!(app.codec, "hevc");
        assert_eq!(app.min_free_gb, 25);
        assert!(app.undo_action.is_none());

        app.show_help_modal = true;
        app.show_confirm_reset_settings = true;
        assert!(app.has_open_modal());
        assert!(app.close_topmost_modal());
        assert!(!app.show_confirm_reset_settings);
        assert!(app.show_help_modal);
        assert!(app.close_topmost_modal());
        assert!(!app.has_open_modal());
    }

    #[test]
    fn test_keyboard_shortcuts_ctrl_tabs_and_modal_suppression() {
        let ctx = egui::Context::default();
        let mut app = DvdRipperApp::default();
        app.active_tab = ActiveTab::Rip;

        // Ctrl+3 switches to Queue tab
        let mut input = egui::RawInput::default();
        input.modifiers.ctrl = true;
        input.events.push(egui::Event::Key {
            key: egui::Key::Num3,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                ctrl: true,
                ..Default::default()
            },
        });
        let _ = ctx.run(input, |ctx| app.render_ui(ctx));
        assert_eq!(app.active_tab, ActiveTab::Queue);

        // When a modal is open, Ctrl+1 must NOT switch tabs
        app.show_help_modal = true;
        let mut input_modal = egui::RawInput::default();
        input_modal.modifiers.ctrl = true;
        input_modal.events.push(egui::Event::Key {
            key: egui::Key::Num1,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                ctrl: true,
                ..Default::default()
            },
        });
        let _ = ctx.run(input_modal, |ctx| app.render_ui(ctx));
        assert_eq!(app.active_tab, ActiveTab::Queue);

        // Escape closes the modal
        let mut input_esc = egui::RawInput::default();
        input_esc.events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        });
        let _ = ctx.run(input_esc, |ctx| app.render_ui(ctx));
        assert!(!app.show_help_modal);
    }
}
