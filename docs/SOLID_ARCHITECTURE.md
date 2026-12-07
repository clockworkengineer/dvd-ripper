# SOLID & Clean Architecture Specification - `dvd-ripper`

> **Document Version**: 1.1.0  
> **Status**: Active Architecture Standard  
> **Target Crate**: `dvd-ripper` (`v0.5.0`, Rust Edition 2024)

---

## 1. Architectural Vision & Principles

`dvd-ripper` is structured around **Clean Architecture** (Hexagonal / Ports & Adapters) combined with strict adherence to the **5 SOLID Principles**.

### High-Level Hexagonal Topology

```mermaid
graph TD
    subgraph UI_and_Entrypoints ["Delivery Mechanisms & Adapters (Driving)"]
        CLI["CLI (clap) - src/cli.rs & src/main.rs"]
        GUI["Desktop GUI (egui) - src/gui/ (Modular)"]
        API["Embedded REST API & SSE - src/api.rs"]
        Daemon["Drive Daemon - src/daemon.rs"]
    end

    subgraph Composition_Root ["Composition Root (src/lib.rs)"]
        AppInit["AppInitializer - src/lib.rs"]
        AppContainer["AppContainer (Arc<dyn Ports>) - src/lib.rs"]
    end

    subgraph Application_Layer ["Application Use Cases (src/application/)"]
        ExecPlan["ExecuteRipPlanUseCase"]
        ProbeDisc["ProbeDiscUseCase"]
        RipSingle["RipSingleTitleUseCase"]
        RipBatch["RipTvBatchUseCase"]
        DumpIso["DumpIsoUseCase"]
        DualOutput["DualOutputRipUseCase"]
        DrivePool["DrivePool"]
    end

    subgraph Domain_Layer ["Pure Domain Layer (src/domain/)"]
        Entities["Entities (Disc, Metadata, Job, Options, Error)"]
        Heuristics["Heuristics (PAL Speedup, Cluster Ranking, TV Detection, Telecine IVTC)"]
        Ports["Abstract Ports (Traits: Transcoder, OpticalDrive, Storage, etc.)"]
    end

    subgraph Infrastructure_Adapters ["Infrastructure Adapters (Driven - src/infrastructure/)"]
        EnginesAdapter["Transcoder Engines - src/infrastructure/engines/"]
        FFmpegAdapter["FFmpeg Command & Process - src/infrastructure/ffmpeg/"]
        OpticalAdapter["Optical Drive & ISO Archiver - src/infrastructure/optical/"]
        MetadataAdapter["TMDB / OMDb / TVMaze & Rosetta - src/infrastructure/metadata/"]
        StorageAdapter["Disk Guard, History, Queue, Hash - src/infrastructure/storage/"]
        PostProcAdapter["8-Stage PostProcessingPipeline - src/infrastructure/post_processors/"]
        NotifyAdapter["MQTT & Webhooks - src/infrastructure/notifications/"]
        OCRAdapter["Tesseract OCR & SRT - src/infrastructure/ocr/"]
        SystemAdapter["HTTP Pool, Dialogs & Monitor - src/infrastructure/system/"]
    end

    UI_and_Entrypoints --> AppContainer
    AppContainer --> Application_Layer
    Application_Layer --> Domain_Layer
    Infrastructure_Adapters -.->|Implements Ports| Ports
    Application_Layer -->|Calls Traits| Ports
```

The core tenet is the **Dependency Rule**: *dependencies must point inward toward the pure domain*. The domain layer has zero dependencies on external I/O, network sockets, process execution, or GUI frameworks.

---

## 2. Single Responsibility Principle (SRP)

*Every component must have one, and only one, reason to change.*

### 2.1 FFmpeg Pipeline Decomposition
FFmpeg execution concerns are decomposed into specialized modules under [`src/infrastructure/ffmpeg/`](../src/infrastructure/ffmpeg/mod.rs):
- **[`builder.rs`](../src/infrastructure/ffmpeg/builder.rs)**: Constructs the `std::process::Command` argument vector from encoding options, video filters, and container specs.
- **[`process_runner.rs`](../src/infrastructure/ffmpeg/process_runner.rs)**: Spawns child processes, drains pipes safely, enforces `ChildGuard` cleanup on drop, and observes cooperative cancellation tokens (`Arc<AtomicBool>`).
- **[`progress_parser.rs`](../src/infrastructure/ffmpeg/progress_parser.rs)**: Performs zero-allocation byte-slice parsing of FFmpeg stderr telemetry (`fps`, `speed`, `bitrate`, `time_secs`).
- **[`prober.rs`](../src/infrastructure/ffmpeg/prober.rs)** & **[`pipeline.rs`](../src/infrastructure/ffmpeg/pipeline.rs)**: Handles stream probing, crop detection, SSIM/PSNR Auto-CRF analysis, and filter graph composition.
- **[`transcoder.rs`](../src/infrastructure/ffmpeg/transcoder.rs)**: Orchestrates builder, runner, and parser to fulfill the domain's `Transcoder` port.

### 2.2 Application Bootstrapping
- **[`AppInitializer`](../src/lib.rs#L104-L116)** (in `src/lib.rs`): Isolated from runtime execution. Its only reason to change is configuration loading precedence (CLI flags vs TOML config file defaults).

### 2.3 Pure Domain Media Taxonomy & Path Containment Separation
- **[`src/domain/naming.rs`](../src/domain/naming.rs)**: Purely computes canonical Plex/Jellyfin/Emby folder structures, sibling folder conversions (`resolve_films_root_with_tv`, `resolve_tv_root_with_films`), and season/episode formatting with zero filesystem I/O.
- **[`src/domain/value_objects/sanitized_name.rs`](../src/domain/value_objects/sanitized_name.rs)**: Immutable `SanitizedName` value object and pure `sanitize_filename` function.
- **[`src/infrastructure/storage/output_paths.rs`](../src/infrastructure/storage/output_paths.rs)**: Separates impure filesystem collision suffixes (`--no-overwrite`), parent directory creation, and `ensure_path_contained` containment validation from pure domain naming.

### 2.4 Shared Lifecycle & Cross-Surface Rip Orchestration
- **[`RipLifecycleExecutor`](../src/application/lifecycle.rs)**: Single responsibility for disk-space checks, `RipStarted` notifications, elapsed timing, optional `.nfo` writing, history recording, and terminal notifications.
- **[`ExecuteRipPlanUseCase`](../src/application/execute_rip_plan.rs)**: Single responsibility for 3-way dispatch (ISO / TV / Movie) shared across CLI, GUI, REST API, and Daemon surfaces.

---

## 3. Open/Closed Principle (OCP)

*Software entities should be open for extension, but closed for modification.*

### 3.1 Video Codec Strategy Resolver
Instead of hardcoding codec names across command generation logic, codec resolution is abstracted behind [`VideoCodecResolver`](../src/domain/ports/transcoder.rs):

```rust
pub trait VideoCodecResolver: Send + Sync {
    fn resolve(&self, codec: &str) -> &'static str;
}
```

`DefaultVideoCodecResolver` maps `"hevc"`/`"h265"` -> `"libx265"`, `"av1"` -> `"libsvtav1"`, and defaults to `"libx264"`, while consumers can supply custom resolvers without modifying command builders.

### 3.2 Pluggable Heuristic & HTTP Router Extension Points
- **`ProbeDiscUseCase`** accepts custom `Arc<dyn TitleRankingStrategy>` (`ClusterTitleRankingStrategy`, `LongestTrackStrategy`) and `Arc<dyn EpisodeDetectionStrategy>` (`DurationClusteringTvStrategy`) via `.with_ranking_strategy(...)` and `.with_episode_strategy(...)`.
- **`PostProcessingPipeline`** composes any ordered list of `Arc<dyn PostProcessor>` stages (`artwork`, `nfo`, `checksum`, `audit_log`, `history_purge`, `script_hook`, `media_server`, `tray_eject`).
- **`HttpRouter`** in [`src/api.rs`](../src/api/mod.rs) registers extensible `Box<dyn HttpEndpoint>` handlers without modifying dispatch internals.
- **Video Filter Strategies** assemble modular FFmpeg filters (`bwdif`, `yadif`, `w3fdif`, `hqdn3d`, `crop`, `fieldmatch/decimate`, tonemapping).

---

## 4. Liskov Substitution Principle (LSP)

*Subtypes must be substitutable for their base types without altering program correctness.*

Behavioral subtyping is continuously enforced by **15 dedicated LSP contract tests** in [`tests/lsp_contract_tests.rs`](../tests/lsp_contract_tests.rs).

### 4.1 Optical Drive Abstraction (`OpticalDrive`)
- **[`PhysicalOpticalDrive`](../src/infrastructure/optical/windows.rs)**: Delegates to platform OS APIs (`SystemDiscInspector`, `SystemTrayController`, and `FfmpegMediaProber` / IFO parsing) on Windows, Linux, and macOS.
- **[`VirtualOpticalDrive`](../src/domain/ports/testing.rs)**: Fully programmable in-memory `OpticalDrive` test double returning deterministic labels, fingerprints, titles, protection reports, and eject counters.

Both implement the identical `OpticalDrive` supertrait (`DriveIdentity + TitleProber + ProtectionInspector + TrayOperator + Send + Sync`) and are interchangeable in `ProbeDiscUseCase::execute(&drive)`.

### 4.2 Storage & History Repositories (`HistoryRepository`)
- **[`JsonHistoryRepository`](../src/infrastructure/storage/json_history.rs)**: Persists records atomically to `ripping_history.json` (newest-first).
- **[`InMemoryHistoryRepository`](../src/domain/ports/testing.rs)**: Stores records in a thread-safe `Mutex<Vec<RipRecord>>` with identical newest-first ordering and clear semantics.

### 4.3 Engine Capability Contract (`Transcoder::capabilities`)
Every concrete `Transcoder` (`FfmpegTranscoder`, `NativeIfoTranscoder`, `HandBrakeTranscoder`, `MakeMkvTranscoder`, `MakeMkvFfmpegTranscoder`, `AutoFallbackTranscoder`, `MockTranscoder`) declares its `EngineCapabilities`. Engines without chapter-range extraction (`makemkv`, `makemkv+ffmpeg`) deterministically return `DvdError::UnsupportedCapability` when `transcode_chapter_range` is invoked with `Some((start, end))`, preserving strict LSP substitutability.

---

## 5. Interface Segregation Principle (ISP)

*Clients should not be forced to depend upon interfaces that they do not use.*

### 5.1 Granular Optical Drive Interfaces
In [`src/domain/ports/optical_drive.rs`](../src/domain/ports/optical_drive.rs), hardware operations are segregated into focused role traits:

```rust
use crate::domain::entities::disc::{DiscCopyProtectionReport, DvdTitleInfo};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// Hardware abstraction dedicated to optical drive discovery across operating systems.
pub trait DriveDetector: Send + Sync {
    fn detect_available_drives(&self) -> Vec<PathBuf>;
    fn auto_detect_primary(&self) -> Option<PathBuf>;
}

/// Hardware abstraction dedicated to querying optical volume labels, disc fingerprints, and copy protection.
pub trait DiscInspector: Send + Sync {
    fn read_volume_label(&self, drive_path: &Path) -> Option<String>;
    fn compute_fingerprint(&self, drive_path: &Path) -> String;
    fn inspect_protection(&self, drive_path: &Path) -> DiscCopyProtectionReport;
}

/// Hardware abstraction dedicated solely to optical tray ejection, tray closing, and drive spindown.
pub trait TrayController: Send + Sync {
    fn eject_tray(&self, drive_path: &Path) -> Result<()>;
    fn close_tray(&self, drive_path: &Path) -> Result<()>;
    fn spindown(&self, drive_path: &Path) -> Result<()>;
}
```

Similarly, the composite `OpticalDrive` trait is assembled from four single-role subtraits: `DriveIdentity`, `TitleProber`, `ProtectionInspector`, and `TrayOperator`. A component that only needs to eject a disc (such as `TrayEjectPostProcessor`) depends solely on `TrayController`.

### 5.2 Segregated CLI & Domain Specification Projections
In [`src/cli.rs`](../src/cli.rs), `Args` implements the segregated `EncodingOptionProvider` trait:

```rust
pub trait EncodingOptionProvider {
    fn build_encoding_options(&self) -> EncodingOptions;
}
```

Furthermore, `Args` converts cleanly via `From<&Args>` into focused domain value objects defined in [`src/domain/entities/options.rs`](../src/domain/entities/options.rs) (`VideoEncodingSpec`, `VideoFilterSpec`, `AudioEncodingSpec`, `SubtitleSpec`, `OutputNamingSpec`), `TranscodeOptions`, and `DiscOptions`. Downstream modules accept only the narrow spec slice they need instead of coupling to all 90+ CLI flags.

---

## 6. Dependency Inversion Principle (DIP)

*High-level modules should not depend upon low-level modules. Both should depend upon abstractions.*

### 6.1 Port Declarations in Domain
Use cases in `src/application/` never depend directly on OS APIs or HTTP clients. They interact through `Arc<dyn Port>` contracts defined in [`src/domain/ports/`](../src/domain/ports/mod.rs):
- `Transcoder`, `ProgressObserver`
- `DriveDetector`, `DiscInspector`, `TrayController`, `OpticalDrive`
- `MetadataProvider`, `TvSeriesMetadataProvider`, `DiscFingerprintRepository`
- `DiskSpaceGuard`, `HistoryRepository`, `JobQueueRepository`, `BoxSetRepository`
- `Notifier`, `PostProcessor`, `IsoArchiver`, `OcrProcessor`
- `AcousticSupervisor`, `DriveBenchmarkService`, `StreamProber`, `ThumbnailExtractor`, `VideoAnalyzer`
- `FileDialogService`, `RosettaStoneRegistry`

### 6.2 Composition Root (`AppContainer` in `src/lib.rs`)
Dependency wiring is centralized in [`src/lib.rs`](../src/lib.rs#L130-L459), exposing three construction paths (`build_production`, `build_from_args`, and the fluent `AppContainer::builder`):

```rust
pub struct AppContainer {
    pub transcoder: Arc<dyn Transcoder>,
    pub metadata_provider: Arc<dyn MetadataProvider>,
    pub tv_metadata_provider: Arc<dyn TvSeriesMetadataProvider>,
    pub fingerprint_repo: Arc<dyn DiscFingerprintRepository>,
    pub drive_detector: Arc<dyn DriveDetector>,
    pub disc_inspector: Arc<dyn DiscInspector>,
    pub tray_controller: Arc<dyn TrayController>,
    pub acoustic_supervisor: Arc<dyn AcousticSupervisor>,
    pub drive_benchmark: Arc<dyn DriveBenchmarkService>,
    pub thumbnail_extractor: Arc<dyn ThumbnailExtractor>,
    pub stream_prober: Arc<dyn StreamProber>,
    pub video_analyzer: Arc<dyn VideoAnalyzer>,
    pub iso_archiver: Arc<dyn IsoArchiver>,
    pub ocr_processor: Arc<dyn OcrProcessor>,
    pub notifier: Arc<dyn Notifier>,
    pub post_processor: Arc<dyn PostProcessor>,
    pub history_repo: Arc<dyn HistoryRepository>,
    pub job_queue_repo: Arc<dyn JobQueueRepository>,
    pub boxset_repo: Arc<dyn BoxSetRepository>,
    pub disk_guard: Arc<dyn DiskSpaceGuard>,
    pub dialog_service: Arc<dyn FileDialogService>,
    pub rosetta_registry: Arc<dyn RosettaStoneRegistry>,
}

impl AppContainer {
    pub fn build_production(ffmpeg_bin: &str) -> Self { /* ... */ }
    pub fn build_from_args(args: &Args) -> Self { /* ... */ }
    pub fn builder(ffmpeg_bin: &str) -> AppContainerBuilder { /* ... */ }
}
```

---

## 7. Domain Heuristics & Copy Protection Traps

Commercial DVDs frequently employ anti-copying schemes and regional timing differences. These algorithms are encapsulated as pure domain heuristics:

### 7.1 Duration Cluster Ranking & Decoy Scoring
Discs with copy-protection schemes (e.g., *John Wick: Chapter 3 – Parabellum*) generate up to 99 false titles with disordered chapter segments claiming near-identical durations.
- **Cluster Heuristic** ([`src/domain/heuristics/cluster_detector.rs`](../src/domain/heuristics/cluster_detector.rs)): Clusters titles matching theatrical runtime tolerances and combines `C_PBIT` structural cell-topology scoring (sector jumps, dummy cells, loops) to deterministically pick the authentic main feature and classify bonus extras (`--rip-extras`).

### 7.2 PAL Speedup Correction
European/Australian PAL DVDs run at 25 fps, whereas original theatrical films run at 24 fps (23.976 fps).
- **Speedup Heuristic** ([`src/domain/heuristics/speedup.rs`](../src/domain/heuristics/speedup.rs)): Accounts for the ~4.167% PAL runtime speedup when matching disc runtimes against online theatrical runtimes.

### 7.3 Multi-Episode TV Series Filtering
- **TV Detection Heuristic** ([`src/domain/heuristics/tv_detector.rs`](../src/domain/heuristics/tv_detector.rs)): Filters out short studio warnings/intros and monolithic "Play All" composite tracks (and supports chapter-based segmentation when all episodes live inside a single Play-All title).

### 7.4 Cadence-Aware 3:2 Pulldown IVTC Classification
- **Telecine Heuristic** ([`src/domain/heuristics/telecine.rs`](../src/domain/heuristics/telecine.rs)): Classifies stream metrics into 5 `VideoCadence` variants (`Progressive`, `SoftTelecine`, `HardTelecine`, `Interlaced`, `MixedCadence`) and recommends optimal FFmpeg filter graphs (`fieldmatch + decimate`).

---

## 8. Testability & Mock Architectures

With DIP in place, application use cases are tested completely in-memory using the reusable test doubles in [`src/domain/ports/testing.rs`](../src/domain/ports/testing.rs) — with zero subprocess spawning, zero real optical hardware, and zero network calls:

```rust
use std::sync::Arc;
use dvd_ripper::application::{RipTvBatchRequest, RipTvBatchUseCase};
use dvd_ripper::domain::entities::disc::TvEpisodeInfo;
use dvd_ripper::domain::ports::testing::{
    FixedDiskSpaceGuard, InMemoryBoxSetRepository, InMemoryHistoryRepository,
    MockStreamProber, MockTranscoder, MockTvSeriesMetadataProvider, RecordingNotifier,
    TestTempDir,
};

#[test]
fn test_rip_tv_batch_sequential_episodes() {
    let transcoder = Arc::new(MockTranscoder::new());
    let notifier = Arc::new(RecordingNotifier::new());
    let disk_guard = Arc::new(FixedDiskSpaceGuard::new(100));
    let history = Arc::new(InMemoryHistoryRepository::new());

    let use_case = RipTvBatchUseCase::new(
        transcoder,
        notifier,
        disk_guard,
        history.clone(),
    )
    .with_ports(
        Arc::new(MockTvSeriesMetadataProvider::default()),
        Arc::new(MockStreamProber::new()),
        Arc::new(InMemoryBoxSetRepository::new()),
    );

    let temp_dir = TestTempDir::new("tv_batch_doc");
    let episodes = vec![
        TvEpisodeInfo {
            title_num: 1,
            episode_num: 1,
            duration_secs: 2700.0,
            formatted_name: "Firefly - S01E01".to_string(),
        },
        TvEpisodeInfo {
            title_num: 2,
            episode_num: 2,
            duration_secs: 2700.0,
            formatted_name: "Firefly - S01E02".to_string(),
        },
        TvEpisodeInfo {
            title_num: 3,
            episode_num: 3,
            duration_secs: 2700.0,
            formatted_name: "Firefly - S01E03".to_string(),
        },
    ];

    let request = RipTvBatchRequest::builder("MOCK:\\", "Firefly", temp_dir.path())
        .season(1)
        .start_episode(1)
        .episodes(episodes)
        .min_free_gb(5)
        .build()
        .unwrap();

    let completed = use_case.execute(&request, None, None).unwrap();
    assert_eq!(completed, 3);
    assert_eq!(history.records().len(), 3);
}
```

The test suite validates:
1. **Cooperative cancellation propagation**: Cancellation tokens abort active transcoders cleanly and record `Cancelled` state.
2. **Sequential episode batch processing**: Episode numbers, TVMaze metadata lookup, and `BoxSetRepository` counters advance deterministically.
3. **Behavioral subtyping (LSP)**: Mock and production adapters satisfy identical port contracts across all 15 tests in [`tests/lsp_contract_tests.rs`](../tests/lsp_contract_tests.rs).
