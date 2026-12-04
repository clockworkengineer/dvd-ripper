//! Single Responsibility (SRP/SOLID): GUI task controller managing background worker threads and task orchestration.

use anyhow::Result;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use crate::AppContainer;
use crate::application::execute_rip_plan::{ExecuteRipPlanUseCase, RipPlanRequest};
use crate::cli::{Args, EncodingOptions};
use crate::domain::entities::disc::TvEpisodeInfo;
use crate::domain::entities::job::{ProgressEvent, RipRecord};
use crate::infrastructure::ffmpeg::detect_tv_episodes;

/// Specification parameters required to start a background ripping process.
#[derive(Debug, Clone)]
pub struct RipTaskSpecification {
    /// Optical drive path, mount point, or source ISO/directory path.
    pub drive: String,
    /// Root destination directory for ripped media output.
    pub out_dir: String,
    /// Subdirectory name under `out_dir` used for movie outputs.
    pub films_dir: String,
    /// Subdirectory name under `out_dir` used for TV series outputs.
    pub tv_dir: String,
    /// Whether to perform a 1:1 raw ISO disc dump instead of title extraction.
    pub is_iso: bool,
    /// Whether the rip targets TV series episodes rather than a single movie.
    pub is_tv: bool,
    /// Whether to batch-rip all detected episodes on a TV series disc.
    pub all_episodes: bool,
    /// Whether to re-encode video streams rather than performing a stream copy.
    pub transcode: bool,
    /// Optional user-provided or detected movie/show title.
    pub film_name: Option<String>,
    /// Optional release year associated with the title.
    pub film_year: Option<u32>,
    /// Season number used for TV episode naming and folder organization.
    pub season: u32,
    /// Starting episode number assigned to the first detected TV episode on the disc.
    pub start_episode: u32,
    /// Disc title number to extract (`0` lets the engine auto-select the main feature).
    pub title_number: u32,
    /// Encoder speed preset name (e.g., `"fast"`, `"medium"`, `"slow"`).
    pub preset: String,
    /// Selected ripping/transcoding engine identifier (e.g., `"auto"`, `"ffmpeg"`, `"handbrake"`, `"makemkv"`).
    pub engine: String,
    /// Path or executable name for `HandBrakeCLI`.
    pub handbrake_path: String,
    /// Path or executable name for `makemkvcon`.
    pub makemkv_path: String,
    /// Path or executable name for `ffmpeg`.
    pub ffmpeg_path: String,
    /// Optional expected title runtime in seconds, used for progress and ETA estimation.
    pub expected_runtime_secs: Option<f64>,
    /// Pre-scanned list of TV episodes to rip in batch mode.
    pub detected_episodes: Vec<TvEpisodeInfo>,
    /// Optional poster artwork image bytes to save alongside the ripped output.
    pub poster_bytes: Option<Vec<u8>>,
    /// Detailed codec, filter, audio, subtitle, and chapter encoding options.
    pub encoding_options: EncodingOptions,
    /// Whether to suppress automatic optical tray ejection after ripping completes.
    pub no_eject: bool,
    /// Whether to generate a media-server `.nfo` metadata sidecar file.
    pub nfo: bool,
}

/// Extracts a preview JPEG frame for `title_num` and emits [`ProgressEvent::TitleThumbnailReady`].
fn extract_and_emit_thumbnail(
    container: &AppContainer,
    tx: &Sender<ProgressEvent>,
    dvd_path: &Path,
    title_num: u32,
    prefix: &str,
    log_on_failure: bool,
) {
    let temp_thumb = crate::infrastructure::storage::TempResource::new(
        &format!("{}_{}", prefix, title_num),
        "jpg",
    );
    if container
        .thumbnail_extractor
        .extract_thumbnail(dvd_path, title_num, 120.0, temp_thumb.path())
        .is_ok()
        && let Ok(bytes) = crate::infrastructure::storage::fs_util::read_file_capped(
            temp_thumb.path(),
            10 * 1024 * 1024,
        )
    {
        let _ = tx.send(ProgressEvent::TitleThumbnailReady {
            title_num,
            image_bytes: bytes,
        });
    } else if log_on_failure {
        let _ = tx.send(ProgressEvent::Log(format!(
            "Thumbnail snapshot extraction failed for Title #{}",
            title_num
        )));
    }
}

/// Probes the optical drive format, AACS encryption state, and volume label, emitting
/// `ProgressEvent::DiscFormatDetected` on `tx`.
fn probe_and_emit_disc_format(
    tx: &Sender<ProgressEvent>,
    container: &AppContainer,
    dvd_path: &Path,
    read_label_when_absent: bool,
) -> (
    crate::domain::entities::disc::OpticalDiscFormat,
    bool,
    Option<String>,
) {
    let format = crate::infrastructure::optical::detect_optical_disc_format(dvd_path);
    let is_encrypted =
        format.is_bluray() && crate::infrastructure::optical::detect_bluray_aacs(dvd_path);
    let volume_label = if read_label_when_absent || format.is_present() {
        container.disc_inspector.read_volume_label(dvd_path)
    } else {
        None
    };
    let _ = tx.send(ProgressEvent::DiscFormatDetected {
        format,
        volume_label: volume_label.clone(),
        drive_path: dvd_path.to_string_lossy().to_string(),
        is_encrypted,
    });
    (format, is_encrypted, volume_label)
}

/// Emits either a clean user-cancellation error or the underlying rip error on `tx`.
fn send_rip_failure(
    tx: &Sender<ProgressEvent>,
    cancel_flag: &AtomicBool,
    err: impl std::fmt::Display,
) {
    let msg = if cancel_flag.load(Ordering::SeqCst) {
        "Ripping process cancelled by user.".to_string()
    } else {
        err.to_string()
    };
    let _ = tx.send(ProgressEvent::Error(msg));
}

/// Controller managing background worker threads and asynchronous progress dispatch for the desktop UI.
pub struct GuiApplicationController {
    container: Arc<AppContainer>,
    event_tx: Sender<ProgressEvent>,
    event_rx: Receiver<ProgressEvent>,
    cancel_flag: Option<Arc<AtomicBool>>,
    format_probe_in_flight: Arc<AtomicBool>,
}

impl GuiApplicationController {
    /// Creates a new `GuiApplicationController` wrapping the composition root container.
    pub fn new(container: Arc<AppContainer>) -> Self {
        let (event_tx, event_rx) = channel();
        Self {
            container,
            event_tx,
            event_rx,
            cancel_flag: None,
            format_probe_in_flight: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Probes the optical drive in the background to detect DVD-Video vs Blu-ray (`BDMV`) vs Audio CD
    /// without blocking the GUI render loop.
    pub fn probe_disc_format_async(&self, drive: &str) {
        if self
            .format_probe_in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let drive = drive.to_string();
        let tx = self.event_tx.clone();
        let container = self.container.clone();
        let in_flight = self.format_probe_in_flight.clone();

        thread::spawn(move || {
            let dvd_path = crate::infrastructure::optical::normalize_dvd_path(&drive);
            let _ = probe_and_emit_disc_format(&tx, &container, &dvd_path, false);
            in_flight.store(false, Ordering::SeqCst);
        });
    }

    /// Returns a shared reference to the inner `AppContainer`.
    pub fn container(&self) -> &Arc<AppContainer> {
        &self.container
    }

    /// Returns a cloned sender handle for dispatching progress events.
    pub fn event_tx(&self) -> Sender<ProgressEvent> {
        self.event_tx.clone()
    }

    /// Polls for the next pending event from the background thread channel.
    pub fn poll_event(&self) -> Option<ProgressEvent> {
        self.event_rx.try_recv().ok()
    }

    /// Requests cancellation of any actively executing background job.
    pub fn cancel(&mut self) {
        if let Some(flag) = &self.cancel_flag {
            flag.store(true, Ordering::SeqCst);
        }
        let _ = self.event_tx.send(ProgressEvent::Error(
            "Ripping process cancelled by user.".to_string(),
        ));
    }

    /// Opens an OS directory picker dialog.
    pub fn pick_folder(&self, starting_dir: Option<&Path>, title: &str) -> Option<PathBuf> {
        self.container
            .dialog_service
            .pick_folder(starting_dir, title)
    }

    /// Opens an OS file picker dialog.
    pub fn pick_file(
        &self,
        starting_dir: Option<&Path>,
        title: &str,
        filter_name: Option<&str>,
        extensions: Option<&[&str]>,
    ) -> Option<PathBuf> {
        self.container
            .dialog_service
            .pick_file(starting_dir, title, filter_name, extensions)
    }

    /// Opens the specified folder in the OS desktop file explorer.
    pub fn open_folder(&self, directory: &Path) {
        self.container.dialog_service.open_in_explorer(directory);
    }

    /// Opens the specified file using the OS desktop default application.
    pub fn open_file(&self, path: &Path) {
        self.container.dialog_service.open_file(path);
    }

    /// Loads history records via the container's history repository.
    pub fn load_history(&self, custom_path: Option<&Path>) -> Vec<RipRecord> {
        self.container.history_repo.load_history(custom_path)
    }

    /// Clears rip history records.
    pub fn clear_history(&self, custom_path: Option<&Path>) -> Result<()> {
        self.container.history_repo.clear_history(custom_path)
    }

    /// Launches a background worker to detect disc titles, volume labels, and film metadata.
    pub fn start_detection(&self, drive: &str, query_override: Option<String>) {
        let drive = drive.to_string();
        let tx = self.event_tx.clone();
        let container = self.container.clone();

        thread::spawn(move || {
            let dvd_path = crate::infrastructure::optical::normalize_dvd_path(&drive);
            let (disc_format, is_encrypted, volume_label) =
                probe_and_emit_disc_format(&tx, &container, &dvd_path, true);
            if disc_format.is_present() {
                let enc_note = if is_encrypted { " [AACS]" } else { "" };
                let _ = tx.send(ProgressEvent::Log(format!(
                    "Detected {}{} in '{}'",
                    disc_format.display_name(),
                    enc_note,
                    dvd_path.display()
                )));
            }

            let (best_title, best_dur) =
                crate::infrastructure::ffmpeg::detect_best_title_info("", &dvd_path, None);
            if best_title > 0 {
                let _ = tx.send(ProgressEvent::DetectedTitle {
                    title_num: best_title,
                    duration_secs: best_dur.unwrap_or(0.0),
                });
                let stream_details = container
                    .stream_prober
                    .probe_stream_details(&dvd_path, best_title);
                let _ = tx.send(ProgressEvent::TitleStreamsProbed(stream_details));

                if !disc_format.is_bluray() {
                    extract_and_emit_thumbnail(
                        &container,
                        &tx,
                        &dvd_path,
                        best_title,
                        "dvd_thumb_title",
                        false,
                    );
                }
            }

            if query_override.is_none() && volume_label.is_some() {
                let fp = container.disc_inspector.compute_fingerprint(&dvd_path);
                if let Some(cached_meta) = container.fingerprint_repo.lookup_fingerprint(&fp) {
                    let _ = tx.send(ProgressEvent::Log(format!(
                        "Instant offline fingerprint match: {}",
                        cached_meta.title
                    )));
                    let _ = tx.send(ProgressEvent::Metadata(cached_meta));
                    return;
                }
            }

            let search_term = query_override.or_else(|| {
                volume_label.as_ref().map(|l| {
                    crate::domain::naming::normalize_volume_label_title(
                        &crate::infrastructure::optical::clean_volume_label(l),
                    )
                })
            });

            if let Some(term) = search_term {
                let _ = tx.send(ProgressEvent::Log(format!(
                    "Searching metadata for '{}'...",
                    term
                )));
                let candidates = crate::infrastructure::metadata::fetch_search_candidates(&term);
                if candidates.len() > 1 {
                    let _ = tx.send(ProgressEvent::SearchResults(candidates));
                } else if let Ok(meta) = crate::infrastructure::metadata::lookup_film_details(&term)
                {
                    let fp = container.disc_inspector.compute_fingerprint(&dvd_path);
                    let cache = crate::infrastructure::metadata::DiskFingerprintCache::new();
                    let detected_season = volume_label
                        .as_ref()
                        .and_then(|vl| crate::domain::naming::extract_season_from_string(vl));
                    let entry = crate::infrastructure::metadata::CachedDiscEntry {
                        fingerprint: fp,
                        volume_label,
                        metadata: meta.clone(),
                        title_number: if best_title > 0 {
                            Some(best_title)
                        } else {
                            None
                        },
                        is_tv: meta.is_series,
                        season: detected_season,
                        cached_at: crate::domain::time::now_utc_rfc3339_str(),
                    };
                    let _ = cache.save_entry(&entry);
                    let _ = tx.send(ProgressEvent::Metadata(meta));
                } else {
                    let msg = format!("No metadata found for '{}'.", term);
                    let _ = tx.send(ProgressEvent::Log(msg.clone()));
                    let _ = tx.send(ProgressEvent::DetectionFailed(msg));
                }
            } else {
                let msg = "No DVD disc detected or volume label is empty. Insert a disc or enter title manually.".to_string();
                let _ = tx.send(ProgressEvent::Log(msg.clone()));
                let _ = tx.send(ProgressEvent::DetectionFailed(msg));
            }
        });
    }

    /// Queries OMDb/IMDb asynchronously for a specific IMDb title ID.
    pub fn start_search_lookup(&self, imdb_id: &str) {
        let id = imdb_id.to_string();
        let tx = self.event_tx.clone();

        thread::spawn(move || {
            if let Some(meta) = crate::infrastructure::metadata::lookup_omdb_by_id(&id) {
                let _ = tx.send(ProgressEvent::Metadata(meta));
            } else {
                let msg = "Failed to load details for selected title.".to_string();
                let _ = tx.send(ProgressEvent::Log(msg.clone()));
                let _ = tx.send(ProgressEvent::DetectionFailed(msg));
            }
        });
    }

    /// Scans the disc asynchronously for TV episode title tracks.
    pub fn start_tv_scan(&self, drive: &str, show_name: &str, season: u32, start_ep: u32) {
        let drive = drive.to_string();
        let show_name = show_name.to_string();
        let tx = self.event_tx.clone();
        let container = self.container.clone();

        thread::spawn(move || {
            let dvd_path = crate::infrastructure::optical::normalize_dvd_path(&drive);
            let (disc_format, _, _) = probe_and_emit_disc_format(&tx, &container, &dvd_path, true);
            let _ = tx.send(ProgressEvent::Log(format!(
                "Scanning {} in '{}' for TV episode titles...",
                disc_format.display_name(),
                dvd_path.display()
            )));
            let mut episodes =
                detect_tv_episodes("ffmpeg", &dvd_path, &show_name, season, start_ep, None);
            let _ = tx.send(ProgressEvent::Log(format!(
                "Discovered {} candidate TV episode titles.",
                episodes.len()
            )));

            // Fallback for monolithic "Play All" TV DVDs where all episodes are authored as chapters inside Title #1
            if episodes.len() <= 1 {
                let target_title = episodes.first().map(|e| e.title_num).unwrap_or(1);
                let details = container
                    .stream_prober
                    .probe_stream_details(&dvd_path, target_title);
                if details.chapters.len() >= 2 && details.duration_secs >= 2400.0 {
                    let spans = crate::domain::heuristics::detect_tv_episodes_from_chapters(
                        target_title,
                        &details.chapters,
                        &show_name,
                        season,
                        start_ep,
                        None,
                    );
                    if spans.len() > episodes.len() {
                        episodes = spans.into_iter().map(|s| s.episode).collect();
                    }
                }
            }

            if let Ok(tvmaze_eps) = container.tv_metadata_provider.fetch_episodes(&show_name) {
                for ep in &mut episodes {
                    if let Some(online_ep) = tvmaze_eps
                        .iter()
                        .find(|e| e.season == season && e.episode_num == ep.episode_num)
                    {
                        ep.formatted_name = format!(
                            "{} - S{:02}E{:02} - {}",
                            show_name, season, ep.episode_num, online_ep.title
                        );
                    }
                }
            }

            let _ = tx.send(ProgressEvent::TvEpisodesDetected(episodes));
        });
    }

    /// Extracts a preview thumbnail frame from the disc title asynchronously.
    pub fn start_thumbnail_preview(&self, drive: &str, title_num: u32) {
        let drive = drive.to_string();
        let tx = self.event_tx.clone();
        let container = self.container.clone();

        thread::spawn(move || {
            let dvd_path = crate::infrastructure::optical::normalize_dvd_path(&drive);
            extract_and_emit_thumbnail(
                &container,
                &tx,
                &dvd_path,
                title_num,
                "dvd_preview_thumb_title",
                true,
            );
        });
    }

    /// Probes optimal CRF for 98% SSIM perceptual quality asynchronously (off the UI thread).
    pub fn start_auto_crf(&self, drive: &str, title_num: u32, codec: &str) {
        let drive = drive.to_string();
        let codec = codec.to_string();
        let tx = self.event_tx.clone();
        let container = self.container.clone();

        thread::spawn(move || {
            let dvd_path = crate::infrastructure::optical::normalize_dvd_path(&drive);
            let (crf, mean_ssim) = container.video_analyzer.predict_optimal_crf(
                &dvd_path,
                title_num.max(1),
                &codec,
                0.98,
            );
            let _ = tx.send(ProgressEvent::AutoCrfReady { crf, mean_ssim });
        });
    }

    /// Generates a 10-second live encoded video preview clip asynchronously.
    pub fn start_preview_clip(&self, drive: &str, title_num: u32, args: Args) {
        let drive = drive.to_string();
        let tx = self.event_tx.clone();

        thread::spawn(move || {
            let dvd_path = crate::infrastructure::optical::normalize_dvd_path(&drive);
            let out_preview = std::env::temp_dir()
                .join(format!("dvd_ripper_preview_title_{}.mp4", title_num.max(1)));
            let _ = tx.send(ProgressEvent::Log(format!(
                "Generating 10-second live preview sample for Title #{}...",
                title_num.max(1)
            )));
            match crate::infrastructure::ffmpeg::generate_preview_clip(
                &args,
                &dvd_path,
                title_num.max(1),
                120.0,
                &out_preview,
            ) {
                Ok(path) => {
                    let _ = tx.send(ProgressEvent::PreviewClipReady(path));
                }
                Err(e) => {
                    let _ = tx.send(ProgressEvent::Log(format!(
                        "Preview clip generation failed: {}",
                        e
                    )));
                }
            }
        });
    }

    /// Runs a 10-second optical drive throughput benchmark asynchronously.
    pub fn start_benchmark(&self, drive: &str) {
        let drive = drive.to_string();
        let tx = self.event_tx.clone();
        let container = self.container.clone();

        thread::spawn(move || {
            let dvd_path = crate::infrastructure::optical::normalize_dvd_path(&drive);
            let _ = tx.send(ProgressEvent::Log(format!(
                "Starting 10-second optical benchmark on '{}'...",
                dvd_path.display()
            )));
            match container.drive_benchmark.benchmark(&dvd_path, 10) {
                Ok(report) => {
                    let _ = tx.send(ProgressEvent::BenchmarkFinished(report));
                }
                Err(e) => {
                    let msg = format!("Benchmark failed: {}", e);
                    let _ = tx.send(ProgressEvent::Log(msg.clone()));
                    let _ = tx.send(ProgressEvent::BenchmarkFailed(msg));
                }
            }
        });
    }

    /// Orchestrates and spawns the background ripping process based on the provided specification.
    pub fn start_ripping(&mut self, spec: RipTaskSpecification) {
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(cancel_flag.clone());

        let tx = self.event_tx.clone();
        let container = self.container.clone();

        thread::spawn(move || {
            let dvd_path = crate::infrastructure::optical::normalize_dvd_path(&spec.drive);
            let mut base_args = Args {
                input: spec.drive.clone(),
                out_dir: spec.out_dir.clone(),
                films_dir: spec.films_dir.clone(),
                tv_dir: spec.tv_dir.clone(),
                ffmpeg: spec.ffmpeg_path.clone(),
                handbrake: spec.handbrake_path.clone(),
                makemkv: spec.makemkv_path.clone(),
                engine: spec.engine.clone(),
                transcode: spec.transcode,
                preset: spec.preset.clone(),
                no_eject: spec.no_eject,
                nfo: spec.nfo,
                iso: spec.is_iso,
                tv: spec.is_tv,
                all_episodes: spec.all_episodes,
                season: spec.season,
                start_episode: spec.start_episode,
                title: spec.title_number.max(1),
                ..Default::default()
            };
            base_args.apply_encoding_options(spec.encoding_options.clone());

            base_args.transcode = crate::cli::resolve_effective_transcode(
                spec.transcode,
                &spec.engine,
                &spec.encoding_options.profile,
                &spec.encoding_options.codec,
            );

            if spec.engine.eq_ignore_ascii_case("makemkv") {
                base_args.mkv = true;
            }

            let trans_options: crate::domain::ports::TranscodeOptions = (&base_args).into();
            let engine_cfg = crate::infrastructure::engines::EngineConfig::new(
                &spec.ffmpeg_path,
                &spec.makemkv_path,
                &spec.handbrake_path,
            );
            let registry = crate::infrastructure::engines::TranscoderRegistry::default();
            let disc_format = crate::infrastructure::optical::detect_optical_disc_format(&dvd_path);
            let is_encrypted = disc_format.is_bluray()
                && crate::infrastructure::optical::detect_bluray_aacs(&dvd_path);

            if !spec.is_iso
                && !spec.engine.eq_ignore_ascii_case("auto")
                && let Some(reason) = crate::infrastructure::engines::engine_incompatibility_reason(
                    &spec.engine,
                    disc_format,
                    is_encrypted,
                )
            {
                let _ = tx.send(ProgressEvent::Error(format!(
                    "Incompatible transcoder '{}' for {}: {}",
                    spec.engine,
                    disc_format.display_name(),
                    reason
                )));
                return;
            }

            let task_transcoder: Arc<dyn crate::domain::ports::transcoder::Transcoder> =
                if spec.is_iso {
                    Arc::new(crate::infrastructure::ffmpeg::FfmpegTranscoder::with_args(
                        &spec.ffmpeg_path,
                        base_args.clone(),
                    ))
                } else {
                    match registry.build_transcoder_for_disc(
                        &spec.engine,
                        disc_format,
                        is_encrypted,
                        &engine_cfg,
                        trans_options,
                    ) {
                        Ok((transcoder, selected_names)) => {
                            if spec.engine.eq_ignore_ascii_case("auto") && disc_format.is_bluray() {
                                let _ = tx.send(ProgressEvent::Log(format!(
                                    "[Blu-ray Auto Pipeline] Selected relevant engines: {}",
                                    selected_names.join(" -> ")
                                )));
                            }
                            transcoder
                        }
                        Err(e) => {
                            let _ = tx.send(ProgressEvent::Error(e.to_string()));
                            return;
                        }
                    }
                };

            let observer = super::state::GuiProgressObserver { tx: tx.clone() };
            let plan_request = RipPlanRequest {
                args: base_args,
                dvd_path,
                title_name: spec.film_name,
                title_year: spec.film_year,
                volume_label: None,
                expected_runtime_secs: spec.expected_runtime_secs,
                poster_bytes: spec.poster_bytes,
                detected_episodes: spec.detected_episodes,
                tv_batch_extension_override: None,
                run_post_processor: true,
                run_ocr_sidecar: true,
            };

            let plan_uc =
                ExecuteRipPlanUseCase::new(container).with_transcoder_override(task_transcoder);

            match plan_uc.execute(&plan_request, Some(&observer), Some(cancel_flag.clone())) {
                Ok(outcome) => {
                    let saved_path = outcome.last_output_file.unwrap_or_else(|| {
                        if spec.is_tv {
                            crate::domain::naming::resolve_tv_root_custom(
                                &spec.out_dir,
                                &spec.tv_dir,
                            )
                        } else {
                            crate::domain::naming::resolve_films_root_custom(
                                &spec.out_dir,
                                &spec.films_dir,
                            )
                        }
                    });
                    let _ = tx.send(ProgressEvent::Success(saved_path));
                }
                Err(e) => {
                    send_rip_failure(&tx, &cancel_flag, e);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_spec(drive: &str, engine: &str) -> RipTaskSpecification {
        RipTaskSpecification {
            drive: drive.to_string(),
            out_dir: "C:\\Out".to_string(),
            films_dir: "Films".to_string(),
            tv_dir: "TV".to_string(),
            is_iso: false,
            is_tv: false,
            all_episodes: false,
            transcode: true,
            film_name: Some("The Matrix".to_string()),
            film_year: Some(1999),
            season: 1,
            start_episode: 1,
            title_number: 1,
            preset: "fast".to_string(),
            engine: engine.to_string(),
            handbrake_path: "HandBrakeCLI".to_string(),
            makemkv_path: "makemkvcon".to_string(),
            ffmpeg_path: "ffmpeg".to_string(),
            expected_runtime_secs: None,
            detected_episodes: Vec::new(),
            poster_bytes: None,
            encoding_options: crate::cli::EncodingOptions::default(),
            no_eject: false,
            nfo: false,
        }
    }

    #[test]
    fn test_gui_controller_lifecycle_and_channel() {
        let container = Arc::new(AppContainer::build_production("ffmpeg"));
        let mut controller = GuiApplicationController::new(container.clone());

        assert!(Arc::ptr_eq(controller.container(), &container));

        let tx = controller.event_tx();
        let _ = tx.send(ProgressEvent::Log("Test log".to_string()));

        let ev = controller.poll_event();
        assert!(matches!(ev, Some(ProgressEvent::Log(_))));

        // Cancellation
        controller.cancel();
        let cancel_ev = controller.poll_event();
        assert!(matches!(cancel_ev, Some(ProgressEvent::Error(_))));

        // Folder methods
        controller.open_folder(Path::new("dummy_nonexistent"));

        // History methods
        let history = controller.load_history(None);
        assert_eq!(history.len(), controller.load_history(None).len());
        let _ = controller.clear_history(None);
    }

    #[test]
    fn test_rip_task_specification_clone_and_debug() {
        let mut spec = sample_spec("D:\\", "auto");
        spec.preset = "slow".to_string();
        spec.expected_runtime_secs = Some(8160.0);

        let cloned = spec.clone();
        assert_eq!(spec.drive, cloned.drive);
        assert_eq!(format!("{:?}", spec), format!("{:?}", cloned));
    }

    #[test]
    fn test_gui_controller_async_detection_and_lookups() {
        let container = Arc::new(AppContainer::build_production("ffmpeg"));
        let controller = GuiApplicationController::new(container);

        controller.start_detection("Z:\\NonExistentDrive", None);
        controller.start_search_lookup("tt0000000_fake");
        controller.start_tv_scan("Z:\\NonExistentDrive", "FakeShow", 1, 1);
        controller.start_thumbnail_preview("Z:\\NonExistentDrive", 1);
        controller.start_benchmark("Z:\\NonExistentDrive");

        // Wait a short moment for background threads to emit events
        std::thread::sleep(std::time::Duration::from_millis(150));

        // Poll whatever events were emitted
        while let Some(_event) = controller.poll_event() {}
    }

    #[test]
    fn test_gui_controller_start_ripping_iso_fails_gracefully() {
        let container = Arc::new(AppContainer::build_production("ffmpeg"));
        let mut controller = GuiApplicationController::new(container);

        let mut spec = sample_spec("Z:\\NonExistentDrive", "auto");
        spec.is_iso = true;
        spec.transcode = false;
        spec.film_name = Some("Test ISO".to_string());
        spec.film_year = None;

        controller.start_ripping(spec);

        std::thread::sleep(std::time::Duration::from_millis(150));
        while let Some(_ev) = controller.poll_event() {}
    }

    #[test]
    fn test_gui_controller_start_ripping_titles_and_engines_fail_gracefully() {
        let container = Arc::new(AppContainer::build_production("ffmpeg"));
        let mut controller = GuiApplicationController::new(container);

        // 1. Movie rip with HandBrake engine
        let mut spec_hb = sample_spec("Z:\\NonExistentDrive", "handbrake");
        spec_hb.film_name = Some("HandBrake Movie".to_string());
        spec_hb.film_year = Some(2020);
        spec_hb.expected_runtime_secs = Some(3600.0);
        controller.start_ripping(spec_hb);

        // 2. TV rip with MakeMKV engine
        let mut spec_mmkv = sample_spec("Z:\\NonExistentDrive", "makemkv");
        spec_mmkv.is_tv = true;
        spec_mmkv.all_episodes = true;
        spec_mmkv.transcode = false;
        spec_mmkv.film_name = Some("Show Name".to_string());
        spec_mmkv.film_year = None;
        spec_mmkv.detected_episodes = vec![crate::domain::entities::disc::TvEpisodeInfo {
            title_num: 1,
            episode_num: 1,
            duration_secs: 2700.0,
            formatted_name: "Pilot".to_string(),
        }];
        controller.start_ripping(spec_mmkv);

        // 3. Native IFO engine
        let mut spec_native = sample_spec("Z:\\NonExistentDrive", "native");
        spec_native.transcode = false;
        spec_native.film_name = Some("Native Movie".to_string());
        spec_native.film_year = None;
        controller.start_ripping(spec_native);

        std::thread::sleep(std::time::Duration::from_millis(200));
        while let Some(_ev) = controller.poll_event() {}
    }

    #[test]
    fn test_probe_and_emit_disc_format_dvd_and_bluray_aacs() {
        use crate::domain::ports::testing::TestTempDir;

        let container = AppContainer::build_production("ffmpeg");

        // 1. DVD-Video directory
        let dvd_dir = TestTempDir::new("ctrl_probe_dvd");
        std::fs::create_dir_all(dvd_dir.path().join("VIDEO_TS")).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let (fmt, encrypted, _) =
            probe_and_emit_disc_format(&tx, &container, dvd_dir.path(), false);
        assert_eq!(
            fmt,
            crate::domain::entities::disc::OpticalDiscFormat::DvdVideo
        );
        assert!(!encrypted);
        match rx.try_recv().unwrap() {
            ProgressEvent::DiscFormatDetected {
                format,
                is_encrypted,
                ..
            } => {
                assert_eq!(
                    format,
                    crate::domain::entities::disc::OpticalDiscFormat::DvdVideo
                );
                assert!(!is_encrypted);
            }
            other => panic!("Unexpected event: {:?}", other),
        }

        // 2. AACS-encrypted Blu-ray directory
        let bd_dir = TestTempDir::new("ctrl_probe_bd");
        std::fs::create_dir_all(bd_dir.path().join("BDMV")).unwrap();
        std::fs::create_dir_all(bd_dir.path().join("AACS")).unwrap();
        let (tx2, rx2) = std::sync::mpsc::channel();
        let (fmt2, encrypted2, _) =
            probe_and_emit_disc_format(&tx2, &container, bd_dir.path(), false);
        assert_eq!(
            fmt2,
            crate::domain::entities::disc::OpticalDiscFormat::BluRay
        );
        assert!(encrypted2);
        match rx2.try_recv().unwrap() {
            ProgressEvent::DiscFormatDetected {
                format,
                is_encrypted,
                ..
            } => {
                assert_eq!(
                    format,
                    crate::domain::entities::disc::OpticalDiscFormat::BluRay
                );
                assert!(is_encrypted);
            }
            other => panic!("Unexpected event: {:?}", other),
        }
    }

    #[test]
    fn test_send_rip_failure_cancelled_vs_error() {
        let (tx, rx) = std::sync::mpsc::channel();

        let not_cancelled = AtomicBool::new(false);
        send_rip_failure(&tx, &not_cancelled, "FFmpeg exited with code 1");
        match rx.try_recv().unwrap() {
            ProgressEvent::Error(msg) => assert_eq!(msg, "FFmpeg exited with code 1"),
            other => panic!("Unexpected event: {:?}", other),
        }

        let cancelled = AtomicBool::new(true);
        send_rip_failure(&tx, &cancelled, "broken pipe");
        match rx.try_recv().unwrap() {
            ProgressEvent::Error(msg) => {
                assert_eq!(msg, "Ripping process cancelled by user.");
            }
            other => panic!("Unexpected event: {:?}", other),
        }
    }
}
