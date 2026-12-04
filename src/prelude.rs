//! # DVD Ripper Library Prelude
//!
//! Convenient re-exports of core domain entities, port traits, application use cases,
//! and composition root containers for external library consumers.
//!
//! ## Example
//!
//! ```no_run
//! use dvd_ripper::prelude::*;
//!
//! let container = AppContainer::build_production("ffmpeg");
//! let probe_uc = container.probe_disc_use_case();
//! ```

// Domain Core Primitives & Value Objects
pub use crate::domain::cancellation::CancellationToken;
pub use crate::domain::entities::error::DvdResult;
pub use crate::domain::entities::options::{
    AudioDownmix, AudioEncodingSpec, ContainerFormat, DeinterlaceAlgorithm, DiscSelectionSpec,
    HwAccel, OutputNamingSpec, RipEngine, SubtitleFormat, SubtitleSpec, TonemapCurve,
    TranscodeProfile, VideoCodec, VideoEncodingSpec, VideoFilterSpec,
};
pub use crate::domain::value_objects::{SanitizedName, SecretString, sanitize_filename};

// Domain Entities
pub use crate::domain::entities::{
    AudioStreamInfo, BoxSetRecord, Chapter, DiscCopyProtectionReport, DiscInfo, DiscOptions,
    DriveBenchmarkReport, DriveStatusInfo, DvdError, DvdSource, DvdTitleInfo, FilmMetadata,
    JobItem, JobStatus, MediaType, OpticalDiscFormat, ProgressEvent, RipProgress, RipRecord,
    SearchCandidate, SubtitleStreamInfo, TitleStreamDetails, TvEpisodeInfo, TvEpisodeMetadata,
};

// Domain Ports
pub use crate::domain::ports::{
    acoustic_supervisor::{AcousticSupervisor, DriveAcousticProfile},
    benchmark::DriveBenchmarkService,
    dialogs::FileDialogService,
    iso_archiver::IsoArchiver,
    media_probe::{StreamProber, ThumbnailExtractor, VideoAnalyzer},
    metadata::{DiscFingerprintRepository, MetadataProvider, TvSeriesMetadataProvider},
    notification::{NotificationEvent, Notifier},
    ocr::OcrProcessor,
    optical_drive::{
        DiscInspector, DriveDetector, DriveIdentity, OpticalDrive, ProtectionInspector,
        TitleProber, TrayController, TrayOperator,
    },
    post_processor::{PostProcessContext, PostProcessor},
    queue::{BoxSetRepository, JobQueueRepository},
    rosetta::{RosettaDiscEntry, RosettaEpisodeEntry, RosettaStoneRegistry},
    storage::{DiskSpaceGuard, HistoryRepository},
    transcoder::{
        DefaultVideoCodecResolver, EngineCapabilities, FnProgressObserver, NoopProgressObserver,
        ProgressObserver, TranscodeJob, TranscodeOptions, Transcoder, VideoCodecResolver,
    },
};

#[cfg(any(test, feature = "test-utils"))]
pub use crate::domain::ports::testing::{
    FixedDiskSpaceGuard, InMemoryBoxSetRepository, InMemoryFingerprintRepository,
    InMemoryHistoryRepository, InMemoryJobQueueRepository, InMemoryRosettaRegistry,
    MockAcousticSupervisor, MockDiscInspector, MockDriveBenchmarkService, MockDriveDetector,
    MockFileDialogService, MockIsoArchiver, MockMetadataProvider, MockStreamProber,
    MockThumbnailExtractor, MockTranscoder, MockTrayController, MockTvMetadataProvider,
    MockTvSeriesMetadataProvider, MockVideoAnalyzer, MockVideoCodecResolver, RecordedNotification,
    RecordingNotifier, RecordingPostProcessor, RecordingProgressObserver, TestTempDir,
    VirtualOpticalDrive,
};

// Heuristics Strategies (OCP)
pub use crate::domain::heuristics::{
    ClusterTitleRankingStrategy, DurationClusteringTvStrategy, EpisodeDetectionStrategy,
    LongestTrackStrategy, TitleRankingStrategy, TvDetectionConfig,
    telecine::{
        CadenceAnalyzer, FieldOrder, TelecineFilterRecommendation, TelecineMetrics, VideoCadence,
    },
};

// Application Use Cases & DTOs
pub use crate::application::{
    DiscProbeResult, DrivePool, DualOutputRipRequest, DualOutputRipUseCase, DumpIsoRequest,
    DumpIsoRequestBuilder, DumpIsoUseCase, ExecuteRipPlanUseCase, ProbeDiscUseCase, RipPlanOutcome,
    RipPlanRequest, RipSingleTitleRequest, RipSingleTitleRequestBuilder, RipSingleTitleUseCase,
    RipTvBatchRequest, RipTvBatchRequestBuilder, RipTvBatchUseCase, SessionDiscCache,
};

// Infrastructure Adapters (DIP)
pub use crate::infrastructure::{
    engines::{
        AutoFallbackTranscoder, HandBrakeTranscoder, MakeMkvFfmpegTranscoder, MakeMkvTranscoder,
        NativeIfoTranscoder,
    },
    ffmpeg::{FfmpegMediaProber, FfmpegTranscoder},
    metadata::{OmdbMetadataProvider, TvmazeMetadataProvider},
    optical::{
        FfmpegDriveBenchmarkService, PhysicalOpticalDrive, SystemDiscInspector,
        SystemDriveDetector, SystemTrayController,
    },
    post_processors::{PipelineErrorPolicy, PostProcessingPipeline},
    storage::{JsonHistoryRepository, SystemDiskSpaceGuard, TempResource},
    system::NativeFileDialogService,
};

// Application Container & Lifecycle
#[cfg(feature = "config")]
pub use crate::AppInitializer;
pub use crate::{AppContainer, AppContainerBuilder, DefaultPathResolver, PathResolver};

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn test_prelude_reexports() {
        let container = AppContainer::build_production("ffmpeg");
        assert!(Arc::strong_count(&container.transcoder) >= 1);

        let resolver = DefaultPathResolver;
        let p = resolver.resolve_path("D:\\");
        assert!(!p.as_os_str().is_empty());

        let _disc_opts = DiscOptions::default();
        let _trans_opts = TranscodeOptions::default();
        let _status = DriveStatusInfo::new("D:\\");
        let _codec_res = DefaultVideoCodecResolver;
    }

    #[test]
    fn test_app_container_builder_and_test_doubles() {
        let history_repo = Arc::new(InMemoryHistoryRepository::new());
        let notifier = Arc::new(RecordingNotifier::new());
        let disk_guard = Arc::new(FixedDiskSpaceGuard::new(250));

        let container = AppContainer::builder("ffmpeg")
            .with_history_repo(history_repo.clone())
            .with_notifier(notifier.clone())
            .with_disk_guard(disk_guard.clone())
            .build();

        container
            .history_repo
            .append_record(
                &RipRecord::new("Inception", "Movie", "/out/Inception.mkv", "Success"),
                None,
            )
            .unwrap();
        assert_eq!(history_repo.records().len(), 1);

        container
            .notifier
            .send(&NotificationEvent::RipStarted {
                title: "Inception",
                drive: "D:\\",
            })
            .unwrap();
        assert_eq!(notifier.events().len(), 1);
        assert_eq!(notifier.events()[0].kind, "RipStarted");

        assert!(
            container
                .disk_guard
                .check_free_space(std::path::Path::new("."), 100)
                .is_ok()
        );
        assert!(
            container
                .disk_guard
                .check_free_space(std::path::Path::new("."), 300)
                .is_err()
        );

        let observer = RecordingProgressObserver::new();
        observer.on_progress(42.5, "60.0", "2.4x");
        observer.on_log("frame=120");
        assert_eq!(observer.progress_updates().len(), 1);
        assert_eq!(observer.logs().len(), 1);
    }
}
