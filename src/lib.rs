//! # DVD Ripper
//!
//! A high-performance, automated DVD backup and transcoding library written in Rust.
//!
//! DVD Ripper provides pure domain models, heuristics (automatic TV series episode detection,
//! telecine 3:2 pulldown detection, multi-angle parsing), port trait abstractions, and application
//! use cases for DVD ripping, 1:1 archival ISO dumping, and optical drive probing.
//!
//! ## Core Architecture
//!
//! Following Clean Architecture principles, `dvd-ripper` is structured into decoupled layers:
//! - [`domain`]: Pure business rules, entities ([`domain::entities`]), and port contracts ([`domain::ports`]).
//! - [`application`]: Orchestration use cases ([`application::RipSingleTitleUseCase`],
//!   [`application::RipTvBatchUseCase`], [`application::DumpIsoUseCase`], [`application::ProbeDiscUseCase`]).
//! - [`infrastructure`]: Adapters implementing domain ports for FFmpeg, optical drive OS APIs, and storage.
//! - [`prelude`]: Re-exports commonly used types, traits, and service containers.
//!
//! ## Feature Flags
//!
//! | Feature | Description | Default |
//! | :--- | :--- | :--- |
//! | `core` | Pure headless library core (domain, application, IFO/ISO/FFmpeg/local storage; zero `clap`/`reqwest`/`toml`/`eframe`). | No (opt-in via `default-features = false`) |
//! | `config` | Persistent TOML configuration file loader (`toml`). | via `cli` |
//! | `http` | Pooled TLS >= 1.2 blocking HTTP client (`reqwest`). | via `cli` |
//! | `online-metadata` | OMDb, TMDB, IMDb Suggest, and TVMaze metadata providers (`http`). | via `cli` |
//! | `http-notifications` | Webhook (Discord/Slack/Ntfy/Telegram) and Plex/Jellyfin/Emby triggers (`http`). | via `cli` |
//! | `api` | Embedded pure-`std` HTTP REST API, dashboard, OpenAPI, SSE, and Prometheus metrics. | via `cli` |
//! | `daemon` | Autonomous multi-drive appliance daemon (`api`, `config`). | via `cli` |
//! | `cli` | Command-line interface parser (`clap`), config, online metadata, notifications, and daemon. | Yes |
//! | `gui` | Portable native desktop graphical interface (`eframe`/`egui`, `image`, `rfd`). | Yes |
//! | `test-utils` | Exposes deterministic in-memory test doubles (`domain::ports::testing`) for downstream integration tests. | No |
//! | `full` | Enables all runtime features (`cli`, `gui`, `api`, `daemon`, `online-metadata`, `http-notifications`). | No |
//!
//! ## Quickstart Example
//!
//! ```no_run
//! use dvd_ripper::prelude::*;
//!
//! // 1. Construct application container
//! let container = AppContainer::build_production("ffmpeg");
//!
//! // 2. Build a rip request using the fluent builder
//! let request = RipSingleTitleRequest::builder("D:\\", 1, "C:\\Videos\\Movie.mp4")
//!     .display_title("Example Movie")
//!     .min_free_gb(10)
//!     .build()
//!     .expect("valid request configuration");
//!
//! // 3. Execute the single title use case
//! let use_case = container.rip_single_title_use_case();
//! let _ = use_case.execute(&request, None, None);
//! ```

#![warn(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]
#![allow(clippy::field_reassign_with_default)]

// Clean Architecture Core Layers
pub mod application;
#[cfg(feature = "config")]
pub mod config;
#[cfg(feature = "daemon")]
pub mod daemon;
pub mod domain;
pub mod infrastructure;
pub mod prelude;

// Optional Presentation Features
#[cfg(feature = "api")]
pub mod api;
pub mod cli;
/// Native desktop graphical user interface built with `egui` and `eframe`.
#[cfg(feature = "gui")]
pub mod gui;

use std::path::PathBuf;
use std::sync::Arc;

use crate::cli::Args;
use crate::domain::ports::acoustic_supervisor::AcousticSupervisor;
use crate::domain::ports::benchmark::DriveBenchmarkService;
use crate::domain::ports::dialogs::FileDialogService;
use crate::domain::ports::iso_archiver::IsoArchiver;
use crate::domain::ports::media_probe::{StreamProber, ThumbnailExtractor, VideoAnalyzer};
use crate::domain::ports::metadata::{
    DiscFingerprintRepository, MetadataProvider, TvSeriesMetadataProvider,
};
use crate::domain::ports::notification::Notifier;
use crate::domain::ports::ocr::OcrProcessor;
use crate::domain::ports::optical_drive::{DiscInspector, DriveDetector, TrayController};
use crate::domain::ports::post_processor::PostProcessor;
use crate::domain::ports::queue::{BoxSetRepository, JobQueueRepository};
use crate::domain::ports::rosetta::RosettaStoneRegistry;
use crate::domain::ports::storage::{DiskSpaceGuard, HistoryRepository};
use crate::domain::ports::transcoder::Transcoder;
use crate::infrastructure::optical::{detect_disc_format_and_encryption, normalize_dvd_path};

/// Single Responsibility (SRP/SOLID): Encapsulates application startup and configuration bootstrapping.
///
/// # Examples
///
/// ```
/// use dvd_ripper::AppInitializer;
/// use dvd_ripper::cli::Args;
///
/// let initializer = AppInitializer;
/// let mut args = Args::default();
/// let _cfg = initializer.bootstrap(&mut args);
/// ```
///
/// # Panics
/// Never panics under normal operation.
#[cfg(feature = "config")]
#[derive(Debug, Default)]
pub struct AppInitializer;

#[cfg(feature = "config")]
impl AppInitializer {
    /// Bootstraps configuration from optional file and applies CLI overrides.
    ///
    /// # Panics
    /// Never panics.
    pub fn bootstrap(&self, args: &mut Args) -> config::AppConfig {
        let app_cfg = config::load_config(args.config.as_deref());
        config::apply_config_defaults(args, &app_cfg);
        app_cfg
    }
}

/// Dependency Inversion (DIP/SOLID): Composition Root service container encapsulating production dependencies.
///
/// Holds thread-safe reference counted pointers to all domain ports.
///
/// # Examples
///
/// ```no_run
/// use dvd_ripper::AppContainer;
///
/// let container = AppContainer::build_production("ffmpeg");
/// let probe_uc = container.probe_disc_use_case();
/// ```
pub struct AppContainer {
    /// Video/audio transcoding and remuxing engine port.
    pub transcoder: Arc<dyn Transcoder>,
    /// Film and TV show metadata search and details provider port.
    pub metadata_provider: Arc<dyn MetadataProvider>,
    /// Episodic TV series catalog metadata provider port.
    pub tv_metadata_provider: Arc<dyn TvSeriesMetadataProvider>,
    /// Persistent offline disc fingerprint cache repository port.
    pub fingerprint_repo: Arc<dyn DiscFingerprintRepository>,
    /// Optical drive hardware detection port.
    pub drive_detector: Arc<dyn DriveDetector>,
    /// Disc volume label, fingerprint, and copy-protection inspection port.
    pub disc_inspector: Arc<dyn DiscInspector>,
    /// Optical drive tray ejection, loading, and spindown controller port.
    pub tray_controller: Arc<dyn TrayController>,
    /// Optical drive rotational speed and acoustic noise profile supervisor port.
    pub acoustic_supervisor: Arc<dyn AcousticSupervisor>,
    /// Optical drive read-throughput benchmarking service port.
    pub drive_benchmark: Arc<dyn DriveBenchmarkService>,
    /// Frame thumbnail extraction service port.
    pub thumbnail_extractor: Arc<dyn ThumbnailExtractor>,
    /// DVD title, chapter, audio, and subtitle stream probing port.
    pub stream_prober: Arc<dyn StreamProber>,
    /// Video analysis port for crop detection and telecine inspection.
    pub video_analyzer: Arc<dyn VideoAnalyzer>,
    /// Sector-by-sector 1:1 archival ISO disc imaging port.
    pub iso_archiver: Arc<dyn IsoArchiver>,
    /// Optical character recognition processor port for bitmap subtitles.
    pub ocr_processor: Arc<dyn OcrProcessor>,
    /// Outbound rip lifecycle notification dispatcher port.
    pub notifier: Arc<dyn Notifier>,
    /// Post-rip processing pipeline (NFO, checksums, scripts, media server scans, tray eject).
    pub post_processor: Arc<dyn PostProcessor>,
    /// Persistent rip history repository port.
    pub history_repo: Arc<dyn HistoryRepository>,
    /// Persistent background job queue repository port.
    pub job_queue_repo: Arc<dyn JobQueueRepository>,
    /// Multi-disc TV season box-set episode tracker repository port.
    pub boxset_repo: Arc<dyn BoxSetRepository>,
    /// Target filesystem free-space verification guard port.
    pub disk_guard: Arc<dyn DiskSpaceGuard>,
    /// Native OS file and directory picker dialog service port.
    pub dialog_service: Arc<dyn FileDialogService>,
    /// Offline Rosetta Stone canonical disc metadata and title registry port.
    pub rosetta_registry: Arc<dyn RosettaStoneRegistry>,
}

impl AppContainer {
    /// Constructs a production `AppContainer` with real OS and FFmpeg adapters.
    ///
    /// # Parameters
    /// - `ffmpeg_bin`: Path or command name for the FFmpeg binary.
    ///
    /// # Panics
    /// Never panics.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use dvd_ripper::AppContainer;
    /// let container = AppContainer::build_production("ffmpeg");
    /// ```
    pub fn build_production(ffmpeg_bin: &str) -> Self {
        let tray_controller: Arc<dyn TrayController> =
            Arc::new(crate::infrastructure::optical::SystemTrayController::new());
        let post_processor = Arc::new(
            crate::infrastructure::post_processors::PostProcessingPipeline::build_production(Some(
                tray_controller.clone(),
            )),
        );
        let media_prober = Arc::new(crate::infrastructure::ffmpeg::FfmpegMediaProber::new(
            ffmpeg_bin,
        ));

        Self {
            transcoder: Arc::new(crate::infrastructure::ffmpeg::FfmpegTranscoder::new(
                ffmpeg_bin,
            )),
            metadata_provider: Arc::new(
                crate::infrastructure::metadata::OmdbMetadataProvider::new(None),
            ),
            tv_metadata_provider: Arc::new(
                crate::infrastructure::metadata::TvmazeMetadataProvider::new(),
            ),
            fingerprint_repo: Arc::new(crate::infrastructure::metadata::DiskFingerprintCache::new()),
            drive_detector: Arc::new(crate::infrastructure::optical::SystemDriveDetector::new()),
            disc_inspector: Arc::new(crate::infrastructure::optical::SystemDiscInspector::new()),
            tray_controller,
            acoustic_supervisor: Arc::new(
                crate::infrastructure::optical::ScsiSpeedController::new(),
            ),
            drive_benchmark: Arc::new(
                crate::infrastructure::optical::FfmpegDriveBenchmarkService::new(ffmpeg_bin),
            ),
            thumbnail_extractor: media_prober.clone(),
            stream_prober: media_prober.clone(),
            video_analyzer: media_prober,
            iso_archiver: Arc::new(crate::infrastructure::optical::SystemIsoArchiver::new()),
            ocr_processor: Arc::new(crate::infrastructure::ocr::TesseractOcrService::default()),
            notifier: Arc::new(
                crate::infrastructure::notifications::CompositeNotifier::new(Vec::new()),
            ),
            post_processor,
            history_repo: Arc::new(crate::infrastructure::storage::JsonHistoryRepository::new()),
            job_queue_repo: Arc::new(crate::infrastructure::storage::FileJobQueueRepository::new()),
            boxset_repo: Arc::new(crate::infrastructure::storage::FileBoxSetEpisodeTracker::new()),
            disk_guard: Arc::new(crate::infrastructure::storage::SystemDiskSpaceGuard::new()),
            dialog_service: Arc::new(crate::infrastructure::system::NativeFileDialogService::new()),
            rosetta_registry: Arc::new(
                crate::infrastructure::metadata::LocalRosettaRegistry::with_storage(
                    crate::infrastructure::storage::get_app_data_dir()
                        .join("rosetta_registry.json"),
                ),
            ),
        }
    }

    /// Constructs an `AppContainer` configured with settings from CLI `Args`.
    ///
    /// # Panics
    /// Never panics.
    pub fn build_from_args(args: &Args) -> Self {
        let mut notifiers: Vec<Box<dyn crate::domain::ports::notification::Notifier>> = Vec::new();

        if let Some(ref webhook) = args.webhook_url
            && !webhook.trim().is_empty()
        {
            notifiers.push(Box::new(
                crate::infrastructure::notifications::WebhookNotifier::new(
                    webhook.trim(),
                    args.webhook_secret.clone(),
                ),
            ));
        }

        if let Some(ref mqtt) = args.mqtt_broker
            && !mqtt.trim().is_empty()
        {
            notifiers.push(Box::new(
                crate::infrastructure::notifications::MqttNotifier::new(mqtt.trim(), "dvd-ripper"),
            ));
        }

        let notifier =
            Arc::new(crate::infrastructure::notifications::CompositeNotifier::new(notifiers));

        let trans_options: crate::domain::ports::TranscodeOptions = args.into();
        let engine_cfg = crate::infrastructure::engines::EngineConfig::new(
            &args.ffmpeg,
            &args.makemkv,
            &args.handbrake,
        );
        let registry = crate::infrastructure::engines::TranscoderRegistry::default();
        let disc_path = normalize_dvd_path(&args.input);
        let (disc_format, is_encrypted) = detect_disc_format_and_encryption(&disc_path);

        let transcoder: Arc<dyn Transcoder> = registry
            .build_transcoder_for_disc(
                &args.engine,
                disc_format,
                is_encrypted,
                &engine_cfg,
                trans_options.clone(),
            )
            .map(|(t, _)| t)
            .unwrap_or_else(|_| {
                Arc::new(
                    crate::infrastructure::ffmpeg::FfmpegTranscoder::with_options(
                        &args.ffmpeg,
                        trans_options,
                    ),
                )
            });

        let mut builder = Self::builder(&args.ffmpeg)
            .with_transcoder(transcoder)
            .with_notifier(notifier);

        if !args.tesseract.trim().is_empty() {
            builder = builder.with_ocr_processor(Arc::new(
                crate::infrastructure::ocr::TesseractOcrService::new(args.tesseract.trim()),
            ));
        }

        builder.build()
    }

    /// Creates a new [`ExecuteRipPlanUseCase`](application::execute_rip_plan::ExecuteRipPlanUseCase)
    /// bound to this shared `AppContainer`.
    #[must_use]
    pub fn execute_rip_plan_use_case(
        self: &Arc<Self>,
    ) -> application::execute_rip_plan::ExecuteRipPlanUseCase {
        application::execute_rip_plan::ExecuteRipPlanUseCase::new(Arc::clone(self))
    }

    /// Creates a new [`RipSingleTitleUseCase`](application::rip_single_title::RipSingleTitleUseCase)
    /// using the container's registered services.
    #[must_use]
    pub fn rip_single_title_use_case(
        &self,
    ) -> application::rip_single_title::RipSingleTitleUseCase {
        application::rip_single_title::RipSingleTitleUseCase::new(
            self.transcoder.clone(),
            self.notifier.clone(),
            self.disk_guard.clone(),
            self.history_repo.clone(),
        )
    }

    /// Creates a new [`RipTvBatchUseCase`](application::rip_tv_batch::RipTvBatchUseCase)
    /// using the container's registered services.
    #[must_use]
    pub fn rip_tv_batch_use_case(&self) -> application::rip_tv_batch::RipTvBatchUseCase {
        application::rip_tv_batch::RipTvBatchUseCase::new(
            self.transcoder.clone(),
            self.notifier.clone(),
            self.disk_guard.clone(),
            self.history_repo.clone(),
        )
        .with_ports(
            self.tv_metadata_provider.clone(),
            self.stream_prober.clone(),
            self.boxset_repo.clone(),
        )
    }

    /// Creates a new [`ProbeDiscUseCase`](application::probe_disc::ProbeDiscUseCase)
    /// using the container's registered services.
    #[must_use]
    pub fn probe_disc_use_case(&self) -> application::probe_disc::ProbeDiscUseCase {
        application::probe_disc::ProbeDiscUseCase::new(Some(self.metadata_provider.clone()))
            .with_fingerprint_repo(self.fingerprint_repo.clone())
            .with_rosetta_registry(self.rosetta_registry.clone())
    }

    /// Creates a new [`DumpIsoUseCase`](application::dump_iso::DumpIsoUseCase)
    /// using the container's registered services.
    #[must_use]
    pub fn dump_iso_use_case(&self) -> application::dump_iso::DumpIsoUseCase {
        application::dump_iso::DumpIsoUseCase::with_archiver(
            self.iso_archiver.clone(),
            self.notifier.clone(),
            self.disk_guard.clone(),
            self.history_repo.clone(),
        )
    }

    /// Creates a new [`DualOutputRipUseCase`](application::dual_output_rip::DualOutputRipUseCase)
    /// for executing simultaneous single-pass Remux + Transcode streams.
    #[must_use]
    pub fn dual_output_rip_use_case(&self) -> application::dual_output_rip::DualOutputRipUseCase {
        application::dual_output_rip::DualOutputRipUseCase::new(
            self.transcoder.clone(),
            self.notifier.clone(),
            self.disk_guard.clone(),
            self.history_repo.clone(),
        )
    }

    /// Returns a fluent [`AppContainerBuilder`] configured for `ffmpeg_bin`,
    /// allowing library consumers to selectively override any domain port before
    /// default adapters are constructed lazily in [`AppContainerBuilder::build`].
    ///
    /// # Examples
    ///
    /// ```
    /// use dvd_ripper::AppContainer;
    ///
    /// let builder = AppContainer::builder("ffmpeg");
    /// let _ = builder;
    /// ```
    #[must_use]
    pub fn builder(ffmpeg_bin: &str) -> AppContainerBuilder {
        AppContainerBuilder::new(ffmpeg_bin)
    }
}

/// Fluent builder for [`AppContainer`] enabling selective port injection without boilerplate
/// or eager filesystem side effects.
///
/// Only ports that are not explicitly overridden are materialized with production defaults
/// when [`AppContainerBuilder::build`] is called. Overriding [`TrayController`] via
/// [`with_tray_controller`](Self::with_tray_controller) automatically propagates the custom
/// tray controller into the default [`PostProcessingPipeline`](crate::infrastructure::post_processors::PostProcessingPipeline).
pub struct AppContainerBuilder {
    ffmpeg_bin: String,
    transcoder: Option<Arc<dyn Transcoder>>,
    metadata_provider: Option<Arc<dyn MetadataProvider>>,
    tv_metadata_provider: Option<Arc<dyn TvSeriesMetadataProvider>>,
    fingerprint_repo: Option<Arc<dyn DiscFingerprintRepository>>,
    drive_detector: Option<Arc<dyn DriveDetector>>,
    disc_inspector: Option<Arc<dyn DiscInspector>>,
    tray_controller: Option<Arc<dyn TrayController>>,
    acoustic_supervisor: Option<Arc<dyn AcousticSupervisor>>,
    drive_benchmark: Option<Arc<dyn DriveBenchmarkService>>,
    thumbnail_extractor: Option<Arc<dyn ThumbnailExtractor>>,
    stream_prober: Option<Arc<dyn StreamProber>>,
    video_analyzer: Option<Arc<dyn VideoAnalyzer>>,
    iso_archiver: Option<Arc<dyn IsoArchiver>>,
    ocr_processor: Option<Arc<dyn OcrProcessor>>,
    notifier: Option<Arc<dyn Notifier>>,
    post_processor: Option<Arc<dyn PostProcessor>>,
    history_repo: Option<Arc<dyn HistoryRepository>>,
    job_queue_repo: Option<Arc<dyn JobQueueRepository>>,
    boxset_repo: Option<Arc<dyn BoxSetRepository>>,
    disk_guard: Option<Arc<dyn DiskSpaceGuard>>,
    dialog_service: Option<Arc<dyn FileDialogService>>,
    rosetta_registry: Option<Arc<dyn RosettaStoneRegistry>>,
}

impl AppContainerBuilder {
    /// Initializes a lazy builder targeting `ffmpeg_bin`.
    #[must_use]
    pub fn new(ffmpeg_bin: &str) -> Self {
        Self {
            ffmpeg_bin: ffmpeg_bin.to_string(),
            transcoder: None,
            metadata_provider: None,
            tv_metadata_provider: None,
            fingerprint_repo: None,
            drive_detector: None,
            disc_inspector: None,
            tray_controller: None,
            acoustic_supervisor: None,
            drive_benchmark: None,
            thumbnail_extractor: None,
            stream_prober: None,
            video_analyzer: None,
            iso_archiver: None,
            ocr_processor: None,
            notifier: None,
            post_processor: None,
            history_repo: None,
            job_queue_repo: None,
            boxset_repo: None,
            disk_guard: None,
            dialog_service: None,
            rosetta_registry: None,
        }
    }

    /// Overrides the [`Transcoder`] port implementation.
    #[must_use]
    pub fn with_transcoder(mut self, transcoder: Arc<dyn Transcoder>) -> Self {
        self.transcoder = Some(transcoder);
        self
    }

    /// Overrides the [`MetadataProvider`] port implementation.
    #[must_use]
    pub fn with_metadata_provider(mut self, provider: Arc<dyn MetadataProvider>) -> Self {
        self.metadata_provider = Some(provider);
        self
    }

    /// Overrides the [`TvSeriesMetadataProvider`] port implementation.
    #[must_use]
    pub fn with_tv_metadata_provider(
        mut self,
        provider: Arc<dyn TvSeriesMetadataProvider>,
    ) -> Self {
        self.tv_metadata_provider = Some(provider);
        self
    }

    /// Overrides the [`DiscFingerprintRepository`] port implementation.
    #[must_use]
    pub fn with_fingerprint_repo(mut self, repo: Arc<dyn DiscFingerprintRepository>) -> Self {
        self.fingerprint_repo = Some(repo);
        self
    }

    /// Overrides the [`DriveDetector`] port implementation.
    #[must_use]
    pub fn with_drive_detector(mut self, detector: Arc<dyn DriveDetector>) -> Self {
        self.drive_detector = Some(detector);
        self
    }

    /// Overrides the [`DiscInspector`] port implementation.
    #[must_use]
    pub fn with_disc_inspector(mut self, inspector: Arc<dyn DiscInspector>) -> Self {
        self.disc_inspector = Some(inspector);
        self
    }

    /// Overrides the [`TrayController`] port implementation.
    ///
    /// If [`with_post_processor`](Self::with_post_processor) is not also called,
    /// this controller is automatically wired into the default
    /// [`PostProcessingPipeline`](crate::infrastructure::post_processors::PostProcessingPipeline).
    #[must_use]
    pub fn with_tray_controller(mut self, controller: Arc<dyn TrayController>) -> Self {
        self.tray_controller = Some(controller);
        self
    }

    /// Overrides the [`AcousticSupervisor`] port implementation.
    #[must_use]
    pub fn with_acoustic_supervisor(mut self, supervisor: Arc<dyn AcousticSupervisor>) -> Self {
        self.acoustic_supervisor = Some(supervisor);
        self
    }

    /// Overrides the [`DriveBenchmarkService`] port implementation.
    #[must_use]
    pub fn with_drive_benchmark(mut self, benchmark: Arc<dyn DriveBenchmarkService>) -> Self {
        self.drive_benchmark = Some(benchmark);
        self
    }

    /// Overrides the [`ThumbnailExtractor`] port implementation.
    #[must_use]
    pub fn with_thumbnail_extractor(mut self, extractor: Arc<dyn ThumbnailExtractor>) -> Self {
        self.thumbnail_extractor = Some(extractor);
        self
    }

    /// Overrides the [`StreamProber`] port implementation.
    #[must_use]
    pub fn with_stream_prober(mut self, prober: Arc<dyn StreamProber>) -> Self {
        self.stream_prober = Some(prober);
        self
    }

    /// Overrides the [`VideoAnalyzer`] port implementation.
    #[must_use]
    pub fn with_video_analyzer(mut self, analyzer: Arc<dyn VideoAnalyzer>) -> Self {
        self.video_analyzer = Some(analyzer);
        self
    }

    /// Overrides the [`IsoArchiver`] port implementation.
    #[must_use]
    pub fn with_iso_archiver(mut self, archiver: Arc<dyn IsoArchiver>) -> Self {
        self.iso_archiver = Some(archiver);
        self
    }

    /// Overrides the [`OcrProcessor`] port implementation.
    #[must_use]
    pub fn with_ocr_processor(mut self, processor: Arc<dyn OcrProcessor>) -> Self {
        self.ocr_processor = Some(processor);
        self
    }

    /// Overrides the [`Notifier`] port implementation.
    #[must_use]
    pub fn with_notifier(mut self, notifier: Arc<dyn Notifier>) -> Self {
        self.notifier = Some(notifier);
        self
    }

    /// Overrides the [`PostProcessor`] port implementation.
    #[must_use]
    pub fn with_post_processor(mut self, processor: Arc<dyn PostProcessor>) -> Self {
        self.post_processor = Some(processor);
        self
    }

    /// Overrides the [`HistoryRepository`] port implementation.
    #[must_use]
    pub fn with_history_repo(mut self, repo: Arc<dyn HistoryRepository>) -> Self {
        self.history_repo = Some(repo);
        self
    }

    /// Overrides the [`JobQueueRepository`] port implementation.
    #[must_use]
    pub fn with_job_queue_repo(mut self, repo: Arc<dyn JobQueueRepository>) -> Self {
        self.job_queue_repo = Some(repo);
        self
    }

    /// Overrides the [`BoxSetRepository`] port implementation.
    #[must_use]
    pub fn with_boxset_repo(mut self, repo: Arc<dyn BoxSetRepository>) -> Self {
        self.boxset_repo = Some(repo);
        self
    }

    /// Overrides the [`DiskSpaceGuard`] port implementation.
    #[must_use]
    pub fn with_disk_guard(mut self, guard: Arc<dyn DiskSpaceGuard>) -> Self {
        self.disk_guard = Some(guard);
        self
    }

    /// Overrides the [`FileDialogService`] port implementation.
    #[must_use]
    pub fn with_dialog_service(mut self, service: Arc<dyn FileDialogService>) -> Self {
        self.dialog_service = Some(service);
        self
    }

    /// Overrides the [`RosettaStoneRegistry`] port implementation.
    #[must_use]
    pub fn with_rosetta_registry(mut self, registry: Arc<dyn RosettaStoneRegistry>) -> Self {
        self.rosetta_registry = Some(registry);
        self
    }

    /// Consumes the builder, lazily materializing production defaults only for ports
    /// that were not overridden, and returns the configured [`AppContainer`].
    #[must_use]
    pub fn build(self) -> AppContainer {
        let ffmpeg_bin = self.ffmpeg_bin.as_str();
        let tray_controller: Arc<dyn TrayController> = self.tray_controller.unwrap_or_else(|| {
            Arc::new(crate::infrastructure::optical::SystemTrayController::new())
        });
        let post_processor: Arc<dyn PostProcessor> = self.post_processor.unwrap_or_else(|| {
            Arc::new(
                crate::infrastructure::post_processors::PostProcessingPipeline::build_production(
                    Some(tray_controller.clone()),
                ),
            )
        });

        let needs_default_prober = self.thumbnail_extractor.is_none()
            || self.stream_prober.is_none()
            || self.video_analyzer.is_none();
        let default_prober = needs_default_prober.then(|| {
            Arc::new(crate::infrastructure::ffmpeg::FfmpegMediaProber::new(
                ffmpeg_bin,
            ))
        });

        AppContainer {
            transcoder: self.transcoder.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::ffmpeg::FfmpegTranscoder::new(
                    ffmpeg_bin,
                ))
            }),
            metadata_provider: self.metadata_provider.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::metadata::OmdbMetadataProvider::new(
                    None,
                ))
            }),
            tv_metadata_provider: self.tv_metadata_provider.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::metadata::TvmazeMetadataProvider::new())
            }),
            fingerprint_repo: self.fingerprint_repo.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::metadata::DiskFingerprintCache::new())
            }),
            drive_detector: self.drive_detector.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::optical::SystemDriveDetector::new())
            }),
            disc_inspector: self.disc_inspector.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::optical::SystemDiscInspector::new())
            }),
            tray_controller,
            acoustic_supervisor: self.acoustic_supervisor.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::optical::ScsiSpeedController::new())
            }),
            drive_benchmark: self.drive_benchmark.unwrap_or_else(|| {
                Arc::new(
                    crate::infrastructure::optical::FfmpegDriveBenchmarkService::new(ffmpeg_bin),
                )
            }),
            thumbnail_extractor: self
                .thumbnail_extractor
                .unwrap_or_else(|| default_prober.clone().expect("default_prober initialized")),
            stream_prober: self
                .stream_prober
                .unwrap_or_else(|| default_prober.clone().expect("default_prober initialized")),
            video_analyzer: self
                .video_analyzer
                .unwrap_or_else(|| default_prober.expect("default_prober initialized")),
            iso_archiver: self.iso_archiver.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::optical::SystemIsoArchiver::new())
            }),
            ocr_processor: self.ocr_processor.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::ocr::TesseractOcrService::default())
            }),
            notifier: self.notifier.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::notifications::CompositeNotifier::new(Vec::new()))
            }),
            post_processor,
            history_repo: self.history_repo.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::storage::JsonHistoryRepository::new())
            }),
            job_queue_repo: self.job_queue_repo.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::storage::FileJobQueueRepository::new())
            }),
            boxset_repo: self.boxset_repo.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::storage::FileBoxSetEpisodeTracker::new())
            }),
            disk_guard: self.disk_guard.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::storage::SystemDiskSpaceGuard::new())
            }),
            dialog_service: self.dialog_service.unwrap_or_else(|| {
                Arc::new(crate::infrastructure::system::NativeFileDialogService::new())
            }),
            rosetta_registry: self.rosetta_registry.unwrap_or_else(|| {
                Arc::new(
                    crate::infrastructure::metadata::LocalRosettaRegistry::with_storage(
                        crate::infrastructure::storage::get_app_data_dir()
                            .join("rosetta_registry.json"),
                    ),
                )
            }),
        }
    }
}

/// Dependency Inversion (DIP/SOLID): High-level trait abstraction for DVD path normalization.
pub trait PathResolver {
    /// Normalizes a raw path string into a canonical filesystem `PathBuf`.
    fn resolve_path(&self, raw_path: &str) -> PathBuf;
}

/// Default implementation of [`PathResolver`] handling Windows drive letters and Unix mount points.
///
/// # Examples
///
/// ```
/// use dvd_ripper::{DefaultPathResolver, PathResolver};
///
/// let resolver = DefaultPathResolver;
/// let path = resolver.resolve_path("D:");
/// assert!(!path.as_os_str().is_empty());
/// ```
#[derive(Debug, Default)]
pub struct DefaultPathResolver;

impl PathResolver for DefaultPathResolver {
    fn resolve_path(&self, raw_path: &str) -> PathBuf {
        normalize_dvd_path(raw_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_container_build_production_initializes_all_ports() {
        let container = AppContainer::build_production("ffmpeg");
        assert!(Arc::strong_count(&container.transcoder) >= 1);
        assert!(Arc::strong_count(&container.metadata_provider) >= 1);
        assert!(Arc::strong_count(&container.tv_metadata_provider) >= 1);
        assert!(Arc::strong_count(&container.drive_detector) >= 1);
        assert!(Arc::strong_count(&container.disc_inspector) >= 1);
        assert!(Arc::strong_count(&container.tray_controller) >= 1);
        assert!(Arc::strong_count(&container.acoustic_supervisor) >= 1);
        assert!(Arc::strong_count(&container.drive_benchmark) >= 1);
        assert!(Arc::strong_count(&container.thumbnail_extractor) >= 1);
        assert!(Arc::strong_count(&container.ocr_processor) >= 1);
        assert!(Arc::strong_count(&container.post_processor) >= 1);
        assert!(Arc::strong_count(&container.notifier) >= 1);
        assert!(Arc::strong_count(&container.history_repo) >= 1);
        assert!(Arc::strong_count(&container.disk_guard) >= 1);
        assert!(Arc::strong_count(&container.rosetta_registry) >= 1);
        assert!(Arc::strong_count(&container.dialog_service) >= 1);
    }

    #[test]
    fn test_app_container_build_from_args() {
        let args = Args::default();
        let container = AppContainer::build_from_args(&args);
        let _single_uc = container.rip_single_title_use_case();
        let _tv_uc = container.rip_tv_batch_use_case();
        let _probe_uc = container.probe_disc_use_case();
        let _iso_uc = container.dump_iso_use_case();
    }
}
