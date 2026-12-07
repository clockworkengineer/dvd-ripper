//! Unified cross-surface rip plan orchestration (DRY across CLI, REST API, Daemon, and GUI).
//!
//! Owns the canonical 3-way dispatch (1:1 ISO dump / TV batch / single title), output path
//! resolution, optional OCR subtitle sidecar processing, and post-processing pipeline execution.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Result, anyhow};

use crate::AppContainer;
use crate::application::dump_iso::DumpIsoRequest;
use crate::application::rip_single_title::{RipSingleTitleRequest, RipSingleTitleUseCase};
use crate::application::rip_tv_batch::{RipTvBatchRequest, RipTvBatchUseCase};
use crate::cli::Args;
use crate::domain::entities::disc::TvEpisodeInfo;
use crate::domain::entities::media::FilmMetadata;
use crate::domain::entities::options::OutputNamingSpec;
use crate::domain::ports::transcoder::{ProgressObserver, Transcoder};
use crate::infrastructure::storage::output_paths::{
    ensure_absolute_parent_dir, resolve_output_path, resolve_tv_output_path_with_title,
};

/// Parameter object describing a complete rip plan to execute across any presentation surface.
#[derive(Debug, Clone)]
pub struct RipPlanRequest {
    /// Effective rip, encoding, naming, and post-processing arguments.
    pub args: Args,
    /// Normalized path to the source optical drive or DVD directory.
    pub dvd_path: PathBuf,
    /// Resolved movie or TV series title, if identified.
    pub title_name: Option<String>,
    /// Resolved release year for the movie or TV series, if known.
    pub title_year: Option<u32>,
    /// Raw optical disc volume label, if readable.
    pub volume_label: Option<String>,
    /// Expected primary feature runtime in seconds, if known.
    pub expected_runtime_secs: Option<f64>,
    /// Optional poster artwork bytes forwarded to the post-processing pipeline.
    pub poster_bytes: Option<Vec<u8>>,
    /// Pre-detected TV episodes (e.g. from GUI discovery); if empty in `all_episodes` mode,
    /// episodes are probed automatically using `container.stream_prober`.
    pub detected_episodes: Vec<TvEpisodeInfo>,
    /// Optional fallback extension for TV batch rips when `args.mkv` is false (defaults to `"mp4"`).
    pub tv_batch_extension_override: Option<String>,
    /// Whether to run `container.post_processor` upon completion (default `true`).
    pub run_post_processor: bool,
    /// Whether to run subtitle OCR sidecar extraction for single-title rips (default `true`).
    pub run_ocr_sidecar: bool,
}

/// Result returned by [`ExecuteRipPlanUseCase::execute`].
#[derive(Debug, Clone)]
pub struct RipPlanOutcome {
    /// Path to the final media or ISO file produced by the rip plan, if any.
    pub last_output_file: Option<PathBuf>,
    /// Number of TV episodes successfully ripped (zero for movies and ISO dumps).
    pub ripped_episodes: usize,
}

/// Single-source-of-truth orchestrator for ISO, TV batch, single-episode TV, and single-movie rips.
pub struct ExecuteRipPlanUseCase {
    container: Arc<AppContainer>,
    transcoder_override: Option<Arc<dyn Transcoder>>,
}

impl ExecuteRipPlanUseCase {
    /// Creates a new [`ExecuteRipPlanUseCase`] bound to the given [`AppContainer`].
    pub fn new(container: Arc<AppContainer>) -> Self {
        Self {
            container,
            transcoder_override: None,
        }
    }

    /// Overrides the container's default [`Transcoder`] for this execution (e.g., disc-specific engine selection).
    pub fn with_transcoder_override(mut self, transcoder: Arc<dyn Transcoder>) -> Self {
        self.transcoder_override = Some(transcoder);
        self
    }

    fn effective_transcoder(&self) -> Arc<dyn Transcoder> {
        self.transcoder_override
            .clone()
            .unwrap_or_else(|| self.container.transcoder.clone())
    }

    fn single_title_use_case(&self) -> RipSingleTitleUseCase {
        RipSingleTitleUseCase::new(
            self.effective_transcoder(),
            self.container.notifier.clone(),
            self.container.disk_guard.clone(),
            self.container.history_repo.clone(),
        )
    }

    fn tv_batch_use_case(&self) -> RipTvBatchUseCase {
        RipTvBatchUseCase::new(
            self.effective_transcoder(),
            self.container.notifier.clone(),
            self.container.disk_guard.clone(),
            self.container.history_repo.clone(),
        )
        .with_ports(
            self.container.tv_metadata_provider.clone(),
            self.container.stream_prober.clone(),
            self.container.boxset_repo.clone(),
        )
    }

    fn emit_log(observer: Option<&dyn ProgressObserver>, msg: &str) {
        if let Some(obs) = observer {
            obs.on_log(msg);
        } else {
            println!("{}", msg);
        }
    }

    /// Executes the configured [`RipPlanRequest`], dispatching ISO / TV / Movie ripping,
    /// optional OCR sidecar generation, and the configured `PostProcessor` pipeline.
    pub fn execute(
        &self,
        request: &RipPlanRequest,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<RipPlanOutcome> {
        let mut args = request.args.clone();

        // Check disk space threshold guard via injected `DiskSpaceGuard` port with optional fallback directory
        let primary_out = PathBuf::from(&args.out_dir);
        let resolved_out_dir = match self
            .container
            .disk_guard
            .check_free_space(&primary_out, args.min_free_gb)
        {
            Ok(()) => primary_out,
            Err(primary_err) => {
                if let Some(fb) = args.fallback_out_dir.as_deref().map(Path::new)
                    && self
                        .container
                        .disk_guard
                        .check_free_space(fb, args.min_free_gb)
                        .is_ok()
                {
                    fb.to_path_buf()
                } else {
                    return Err(primary_err);
                }
            }
        };
        args.out_dir = resolved_out_dir.to_string_lossy().to_string();

        // Apply configured optical drive acoustic profile via injected `AcousticSupervisor` port
        if !args.acoustic_profile.trim().is_empty()
            && !args
                .acoustic_profile
                .eq_ignore_ascii_case(crate::domain::defaults::DEFAULT_ACOUSTIC_PROFILE)
        {
            let profile =
                crate::domain::ports::acoustic_supervisor::DriveAcousticProfile::parse_lossy(
                    &args.acoustic_profile,
                );
            let _ = self
                .container
                .acoustic_supervisor
                .apply_profile(&request.dvd_path, profile);
        }

        let naming_spec = OutputNamingSpec::from(&args);
        let mut last_output_file: Option<PathBuf> = None;
        let mut ripped_episodes = 0usize;

        if args.iso {
            let absolute_output =
                resolve_output_path(&args, request.title_name.as_deref(), request.title_year)?;
            Self::emit_log(
                observer,
                &format!(
                    "Archival ISO dump will be saved to: {}",
                    absolute_output.display()
                ),
            );
            let mut builder = DumpIsoRequest::builder(&request.dvd_path, &absolute_output)
                .min_free_gb(args.min_free_gb);
            if let Some(ref label) = request.volume_label {
                builder = builder.volume_label(label);
            }
            if let Some(ref title) = request.title_name {
                builder = builder.display_title(title);
            }
            let iso_req = builder.build()?;
            self.container
                .dump_iso_use_case()
                .execute(&iso_req, observer, cancel_flag)?;
            Self::emit_log(
                observer,
                "Successfully completed archival 1:1 ISO dump of disc!",
            );
            last_output_file = Some(absolute_output);
        } else if args.tv {
            let show_name = request.title_name.as_deref().unwrap_or("TV Show");

            if args.auto_boxset && args.start_episode == 1 {
                let next_ep = self
                    .container
                    .boxset_repo
                    .get_next_episode(show_name, args.season);
                if next_ep > 1 {
                    args.start_episode = next_ep;
                    Self::emit_log(
                        observer,
                        &format!(
                            "Auto BoxSet Mode: Automatically offset starting episode to S{:02}E{:02} for show '{}'.",
                            args.season, next_ep, show_name
                        ),
                    );
                }
            }

            if args.all_episodes {
                let episodes = if !request.detected_episodes.is_empty() {
                    request.detected_episodes.clone()
                } else {
                    let all_titles = self.container.stream_prober.probe_titles(&request.dvd_path);
                    crate::domain::heuristics::detect_tv_episodes_from_titles(
                        &all_titles,
                        show_name,
                        args.season,
                        args.start_episode,
                        None,
                    )
                };

                if episodes.is_empty() {
                    return Err(anyhow!("No valid TV episode titles found on DVD disc."));
                }

                Self::emit_log(
                    observer,
                    &format!(
                        "Batch ripping {} TV episodes for '{}' (Season {:02}, Start Episode #{})...",
                        episodes.len(),
                        show_name,
                        args.season,
                        args.start_episode
                    ),
                );

                let ext = if let Some(ref forced_ext) = request.tv_batch_extension_override {
                    forced_ext.as_str()
                } else if args.mkv || args.engine.eq_ignore_ascii_case("makemkv") {
                    "mkv"
                } else {
                    "mp4"
                };

                let mut req_builder =
                    RipTvBatchRequest::builder(&request.dvd_path, show_name, &args.out_dir)
                        .tv_dir(&args.tv_dir)
                        .season(args.season)
                        .start_episode(args.start_episode)
                        .episodes(episodes.clone())
                        .min_free_gb(args.min_free_gb)
                        .file_extension(ext)
                        .lookup_episode_titles(true)
                        .track_boxset(args.auto_boxset);

                if let Some(end_ep) = args.end_episode {
                    req_builder = req_builder.end_episode(end_ep);
                }
                if let Some(year) = request.title_year {
                    req_builder = req_builder.metadata(FilmMetadata {
                        title: show_name.to_string(),
                        year: Some(year),
                        is_series: true,
                        ..Default::default()
                    });
                }

                let batch_req = req_builder.build()?;
                ripped_episodes =
                    self.tv_batch_use_case()
                        .execute(&batch_req, observer, cancel_flag)?;
                Self::emit_log(
                    observer,
                    &format!(
                        "Successfully completed batch rip of {} episodes!",
                        ripped_episodes
                    ),
                );

                if let Some(last_ep) = episodes.last() {
                    let sample_path = crate::domain::naming::resolve_tv_episode_output_path(
                        &naming_spec,
                        show_name,
                        request.title_year,
                        args.season,
                        last_ep.episode_num,
                        None,
                    );
                    last_output_file = Some(ensure_absolute_parent_dir(sample_path, false)?);
                }
            } else {
                let ep_num = args.start_episode.max(1);
                let ep_title = self
                    .container
                    .tv_metadata_provider
                    .find_episode_title(show_name, args.season, ep_num)
                    .ok()
                    .flatten();
                let ep_output = resolve_tv_output_path_with_title(
                    &args,
                    Some(show_name),
                    request.title_year,
                    args.season,
                    ep_num,
                    ep_title.as_deref(),
                )?;
                Self::emit_log(
                    observer,
                    &format!("Output file will be saved to: {}", ep_output.display()),
                );

                let ep_name = crate::domain::naming::format_episode_name_with_title(
                    show_name,
                    args.season,
                    ep_num,
                    ep_title.as_deref(),
                );
                let mut req_builder =
                    RipSingleTitleRequest::builder(&request.dvd_path, args.title, &ep_output)
                        .display_title(&ep_name)
                        .min_free_gb(args.min_free_gb);
                if let Some(dur) = request.expected_runtime_secs {
                    req_builder = req_builder.expected_duration(dur);
                }
                let single_req = req_builder.build()?;
                self.single_title_use_case()
                    .execute(&single_req, observer, cancel_flag)?;
                if request.run_ocr_sidecar {
                    let _ = crate::infrastructure::ocr::process_subtitle_ocr_sidecar(
                        &args, &ep_output, &ep_name,
                    );
                }
                ripped_episodes = 1;
                last_output_file = Some(ep_output);
            }
        } else {
            let absolute_output =
                resolve_output_path(&args, request.title_name.as_deref(), request.title_year)?;
            Self::emit_log(
                observer,
                &format!(
                    "Output file will be saved to: {}",
                    absolute_output.display()
                ),
            );

            let display_title = request.title_name.as_deref().unwrap_or("Unknown DVD Title");
            let mut req_builder =
                RipSingleTitleRequest::builder(&request.dvd_path, args.title, &absolute_output)
                    .display_title(display_title)
                    .min_free_gb(args.min_free_gb);
            if let Some(dur) = request.expected_runtime_secs {
                req_builder = req_builder.expected_duration(dur);
            }
            let single_req = req_builder.build()?;
            self.single_title_use_case()
                .execute(&single_req, observer, cancel_flag)?;
            if request.run_ocr_sidecar {
                let _ = crate::infrastructure::ocr::process_subtitle_ocr_sidecar(
                    &args,
                    &absolute_output,
                    display_title,
                );
            }
            last_output_file = Some(absolute_output);
        }

        if request.run_post_processor {
            let post_title = request
                .title_name
                .clone()
                .unwrap_or_else(|| "DVD Rip".to_string());
            let post_context = args.to_post_process_context(
                last_output_file.clone(),
                &post_title,
                request.title_year,
                request.dvd_path.clone(),
                request.poster_bytes.clone(),
            );
            let _ = self.container.post_processor.process(&post_context);
        }

        Ok(RipPlanOutcome {
            last_output_file,
            ripped_episodes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entities::disc::DvdTitleInfo;
    use crate::domain::ports::acoustic_supervisor::DriveAcousticProfile;
    use crate::domain::ports::testing::{
        FixedDiskSpaceGuard, InMemoryBoxSetRepository, InMemoryFingerprintRepository,
        InMemoryHistoryRepository, InMemoryJobQueueRepository, InMemoryRosettaRegistry,
        MockAcousticSupervisor, MockDiscInspector, MockDriveBenchmarkService, MockDriveDetector,
        MockFileDialogService, MockIsoArchiver, MockMetadataProvider, MockStreamProber,
        MockThumbnailExtractor, MockTranscoder, MockTrayController, MockTvMetadataProvider,
        MockVideoAnalyzer, RecordingNotifier, RecordingPostProcessor, TestTempDir,
    };

    #[allow(clippy::type_complexity)]
    fn build_mock_container(
        free_gb: u64,
    ) -> (
        Arc<AppContainer>,
        Arc<MockTranscoder>,
        Arc<MockIsoArchiver>,
        Arc<MockAcousticSupervisor>,
        Arc<RecordingPostProcessor>,
    ) {
        let transcoder = Arc::new(MockTranscoder::new());
        let iso = Arc::new(MockIsoArchiver::new());
        let acoustic = Arc::new(MockAcousticSupervisor::new());
        let post = Arc::new(RecordingPostProcessor::new());
        let container = Arc::new(
            AppContainer::builder("ffmpeg")
                .with_transcoder(transcoder.clone())
                .with_metadata_provider(Arc::new(MockMetadataProvider::new()))
                .with_tv_metadata_provider(Arc::new(MockTvMetadataProvider::default()))
                .with_fingerprint_repo(Arc::new(InMemoryFingerprintRepository::new()))
                .with_drive_detector(Arc::new(MockDriveDetector::default()))
                .with_disc_inspector(Arc::new(MockDiscInspector::default()))
                .with_tray_controller(Arc::new(MockTrayController::new()))
                .with_acoustic_supervisor(acoustic.clone())
                .with_drive_benchmark(Arc::new(MockDriveBenchmarkService::new()))
                .with_thumbnail_extractor(Arc::new(MockThumbnailExtractor::new()))
                .with_stream_prober(Arc::new(MockStreamProber::new().with_titles(vec![
                    DvdTitleInfo {
                        title_num: 1,
                        duration_secs: 2600.0,
                    },
                    DvdTitleInfo {
                        title_num: 2,
                        duration_secs: 2650.0,
                    },
                ])))
                .with_video_analyzer(Arc::new(MockVideoAnalyzer::new()))
                .with_iso_archiver(iso.clone())
                .with_notifier(Arc::new(RecordingNotifier::new()))
                .with_post_processor(post.clone())
                .with_history_repo(Arc::new(InMemoryHistoryRepository::new()))
                .with_job_queue_repo(Arc::new(InMemoryJobQueueRepository::new()))
                .with_boxset_repo(Arc::new(InMemoryBoxSetRepository::new()))
                .with_disk_guard(Arc::new(FixedDiskSpaceGuard::new(free_gb)))
                .with_dialog_service(Arc::new(MockFileDialogService::new()))
                .with_rosetta_registry(Arc::new(InMemoryRosettaRegistry::new()))
                .build(),
        );
        (container, transcoder, iso, acoustic, post)
    }

    #[test]
    fn test_execute_rip_plan_movie_with_acoustic_and_post_processor() {
        let tmp = TestTempDir::new("rip_plan_movie");
        let (container, transcoder, _, acoustic, post) = build_mock_container(100);
        let uc = container.execute_rip_plan_use_case();

        let mut args = Args::default();
        args.out_dir = tmp.path().to_string_lossy().to_string();
        args.min_free_gb = 10;
        args.acoustic_profile = "silent".to_string();

        let req = RipPlanRequest {
            args,
            dvd_path: PathBuf::from("D:\\"),
            title_name: Some("Blade Runner".to_string()),
            title_year: Some(1982),
            volume_label: Some("BLADE_RUNNER".to_string()),
            expected_runtime_secs: Some(7020.0),
            poster_bytes: None,
            detected_episodes: vec![],
            tv_batch_extension_override: None,
            run_post_processor: true,
            run_ocr_sidecar: false,
        };

        let outcome = uc.execute(&req, None, None).unwrap();
        assert!(outcome.last_output_file.is_some());
        assert_eq!(transcoder.calls().len(), 1);
        assert_eq!(
            acoustic.applied_profiles(),
            vec![(PathBuf::from("D:\\"), DriveAcousticProfile::Silent)]
        );
        assert_eq!(post.recorded_titles(), vec!["Blade Runner".to_string()]);
    }

    #[test]
    fn test_execute_rip_plan_iso_and_tv_batch_and_disk_guard_error() {
        let tmp = TestTempDir::new("rip_plan_modes");
        let (container, transcoder, iso, _, _) = build_mock_container(100);
        let uc = container.execute_rip_plan_use_case();

        // 1. ISO mode
        let mut iso_args = Args::default();
        iso_args.out_dir = tmp.path().to_string_lossy().to_string();
        iso_args.iso = true;
        iso_args.min_free_gb = 5;
        let iso_req = RipPlanRequest {
            args: iso_args,
            dvd_path: PathBuf::from("D:\\"),
            title_name: Some("Archival Disc".to_string()),
            title_year: Some(2000),
            volume_label: Some("ARCHIVAL".to_string()),
            expected_runtime_secs: None,
            poster_bytes: None,
            detected_episodes: vec![],
            tv_batch_extension_override: None,
            run_post_processor: false,
            run_ocr_sidecar: false,
        };
        let iso_out = uc.execute(&iso_req, None, None).unwrap();
        assert!(iso_out.last_output_file.is_some());
        assert_eq!(iso.calls().len(), 1);

        // 2. TV batch mode
        let mut tv_args = Args::default();
        tv_args.out_dir = tmp.path().to_string_lossy().to_string();
        tv_args.tv = true;
        tv_args.all_episodes = true;
        tv_args.min_free_gb = 5;
        let tv_req = RipPlanRequest {
            args: tv_args,
            dvd_path: PathBuf::from("D:\\"),
            title_name: Some("Lost".to_string()),
            title_year: None,
            volume_label: None,
            expected_runtime_secs: None,
            poster_bytes: None,
            detected_episodes: vec![],
            tv_batch_extension_override: None,
            run_post_processor: false,
            run_ocr_sidecar: false,
        };
        let tv_out = uc.execute(&tv_req, None, None).unwrap();
        assert_eq!(tv_out.ripped_episodes, 2);
        assert_eq!(transcoder.calls().len(), 2);

        // 3. Disk space guard rejection
        let (low_container, _, _, _, _) = build_mock_container(1);
        let low_uc = low_container.execute_rip_plan_use_case();
        let mut low_args = Args::default();
        low_args.out_dir = tmp.path().to_string_lossy().to_string();
        low_args.min_free_gb = 50;
        let low_req = RipPlanRequest {
            args: low_args,
            dvd_path: PathBuf::from("D:\\"),
            title_name: Some("Too Big".to_string()),
            title_year: None,
            volume_label: None,
            expected_runtime_secs: None,
            poster_bytes: None,
            detected_episodes: vec![],
            tv_batch_extension_override: None,
            run_post_processor: false,
            run_ocr_sidecar: false,
        };
        assert!(low_uc.execute(&low_req, None, None).is_err());
    }

    #[test]
    fn test_execute_rip_plan_single_tv_episode_boxset_offset_and_fallback_dir() {
        use crate::domain::ports::queue::BoxSetRepository;
        use crate::domain::ports::storage::DiskSpaceGuard;
        use crate::domain::ports::transcoder::NoopProgressObserver;

        // Custom disk guard that rejects primary path but accepts fallback path
        struct PrimaryRejectingGuard(PathBuf);
        impl DiskSpaceGuard for PrimaryRejectingGuard {
            fn check_free_space(&self, path: &Path, _min_free_gb: u64) -> Result<()> {
                let canon_self = std::fs::canonicalize(&self.0).unwrap_or_else(|_| self.0.clone());
                let canon_path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                if path.starts_with(&self.0) || canon_path.starts_with(&canon_self) {
                    Err(anyhow!("primary disk full"))
                } else {
                    Ok(())
                }
            }
        }

        let tmp = TestTempDir::new("rip_plan_tv_single");
        let primary_dir = tmp.path().join("full_drive");
        let fallback_dir = tmp.path().join("spare_drive");
        std::fs::create_dir_all(&primary_dir).unwrap();
        std::fs::create_dir_all(&fallback_dir).unwrap();

        let boxset = Arc::new(InMemoryBoxSetRepository::new());
        boxset.record_episodes_ripped("The Office", 1, 3); // next episode becomes 4

        let override_tx = Arc::new(MockTranscoder::new());
        let tv_meta = Arc::new(MockTvMetadataProvider::default());
        let container = Arc::new(
            AppContainer::builder("ffmpeg")
                .with_transcoder(Arc::new(MockTranscoder::new()))
                .with_metadata_provider(Arc::new(MockMetadataProvider::new()))
                .with_tv_metadata_provider(tv_meta)
                .with_fingerprint_repo(Arc::new(InMemoryFingerprintRepository::new()))
                .with_drive_detector(Arc::new(MockDriveDetector::default()))
                .with_disc_inspector(Arc::new(MockDiscInspector::default()))
                .with_tray_controller(Arc::new(MockTrayController::new()))
                .with_acoustic_supervisor(Arc::new(MockAcousticSupervisor::new()))
                .with_drive_benchmark(Arc::new(MockDriveBenchmarkService::new()))
                .with_thumbnail_extractor(Arc::new(MockThumbnailExtractor::new()))
                .with_stream_prober(Arc::new(MockStreamProber::new()))
                .with_video_analyzer(Arc::new(MockVideoAnalyzer::new()))
                .with_iso_archiver(Arc::new(MockIsoArchiver::new()))
                .with_notifier(Arc::new(RecordingNotifier::new()))
                .with_post_processor(Arc::new(RecordingPostProcessor::new()))
                .with_history_repo(Arc::new(InMemoryHistoryRepository::new()))
                .with_job_queue_repo(Arc::new(InMemoryJobQueueRepository::new()))
                .with_boxset_repo(boxset)
                .with_disk_guard(Arc::new(PrimaryRejectingGuard(primary_dir.clone())))
                .with_dialog_service(Arc::new(MockFileDialogService::new()))
                .with_rosetta_registry(Arc::new(InMemoryRosettaRegistry::new()))
                .build(),
        );

        let uc =
            ExecuteRipPlanUseCase::new(container).with_transcoder_override(override_tx.clone());

        let mut args = Args::default();
        args.out_dir = primary_dir.to_string_lossy().to_string();
        args.fallback_out_dir = Some(fallback_dir.to_string_lossy().to_string());
        args.tv = true;
        args.all_episodes = false;
        args.auto_boxset = true;
        args.season = 1;
        args.start_episode = 1;
        args.title = 2;
        args.min_free_gb = 5;

        let req = RipPlanRequest {
            args,
            dvd_path: PathBuf::from("D:\\"),
            title_name: Some("The Office".to_string()),
            title_year: Some(2005),
            volume_label: None,
            expected_runtime_secs: Some(1320.0),
            poster_bytes: None,
            detected_episodes: vec![],
            tv_batch_extension_override: None,
            run_post_processor: false,
            run_ocr_sidecar: false,
        };

        let outcome = uc.execute(&req, Some(&NoopProgressObserver), None).unwrap();
        assert_eq!(outcome.ripped_episodes, 1);
        assert_eq!(override_tx.calls().len(), 1);
        let out_path = outcome.last_output_file.unwrap();
        let canonical_fallback =
            std::fs::canonicalize(&fallback_dir).unwrap_or_else(|_| fallback_dir.clone());
        let stripped_fallback = PathBuf::from(
            canonical_fallback
                .to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_string(),
        );
        assert!(
            out_path.starts_with(&fallback_dir)
                || out_path.starts_with(&canonical_fallback)
                || out_path.starts_with(&stripped_fallback),
            "expected '{}' to be under '{}' (or '{}')",
            out_path.display(),
            fallback_dir.display(),
            stripped_fallback.display()
        );
        assert!(out_path.to_string_lossy().contains("S01E04"));

        // Empty episode list in all_episodes mode returns descriptive error
        let mut empty_tv_args = Args::default();
        empty_tv_args.out_dir = fallback_dir.to_string_lossy().to_string();
        empty_tv_args.tv = true;
        empty_tv_args.all_episodes = true;
        let empty_req = RipPlanRequest {
            args: empty_tv_args,
            dvd_path: PathBuf::from("D:\\"),
            title_name: Some("Empty Show".to_string()),
            title_year: None,
            volume_label: None,
            expected_runtime_secs: None,
            poster_bytes: vec![].into(),
            detected_episodes: vec![],
            tv_batch_extension_override: Some("mkv".to_string()),
            run_post_processor: false,
            run_ocr_sidecar: false,
        };
        let err = uc.execute(&empty_req, None, None).unwrap_err();
        assert!(err.to_string().contains("No valid TV episode titles"));
    }
}
