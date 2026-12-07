# System Architecture Guide - `dvd-ripper`

## 1. Overview

`dvd-ripper` (v0.5.0, Rust Edition 2024) is an automated DVD, Blu-ray (`BDMV`/AACS), and Audio CD backup and media processing appliance written in Rust. It features a **Clean Architecture** (Hexagonal / Ports & Adapters) design governed by the **SOLID Principles**, providing:
- A native desktop immediate-mode GUI powered by `eframe`/`egui` (`src/gui/`).
- A command-line interface (CLI) powered by `clap` (`src/cli.rs`, `src/application/cli_runner.rs`).
- An embedded HTTP REST API, OpenAPI v3 specification, Prometheus metrics exporter, and Server-Sent Events (SSE) server (`src/api.rs`).
- A multi-drive parallel watcher daemon (`src/daemon.rs`).
- Home Assistant MQTT 3.1.1 smart home integration and multi-service HTTP webhooks (`src/infrastructure/notifications/`).
- Disc fingerprinting, offline metadata caching, and local Rosetta Stone mapping (`src/infrastructure/metadata/`).
- An 8-stage post-processing pipeline including artwork, Kodi/Plex/Jellyfin `.nfo`, FIPS 180-4 SHA-256 checksums, JSON-Lines audit logs, history purge, custom script hooks, media server library scans, and tray ejection (`src/infrastructure/post_processors/`).
- Pure domain heuristics for PAL 25fps speedup, multi-title decoy loop detection, TV episode clustering, and 3:2 telecine cadence classification (`src/domain/heuristics/`).

For an in-depth breakdown of the 5 SOLID principles and design patterns applied in this codebase, see the dedicated companion specification:
- **[SOLID Architecture Specification](SOLID_ARCHITECTURE.md)**
- **[Legacy-to-Clean-Architecture Migration Guide](MIGRATION_GUIDE.md)**

---

## 2. Clean Architecture Layer Hierarchy

The codebase is organized into four concentric architectural layers centered around the library composition root in [`src/lib.rs`](../src/lib.rs):

```mermaid
graph TD
    subgraph UI_and_Presentation ["1. Presentation & Driving Layer"]
        CLI["CLI: src/cli.rs & src/main.rs"]
        GUI["Desktop GUI: src/gui/ (Modular)"]
        API["REST API, WS & SSE: src/api.rs"]
        Daemon["Watcher Daemon: src/daemon.rs"]
    end

    subgraph Composition_Root ["Composition Root (src/lib.rs)"]
        AppInit["AppInitializer: src/lib.rs"]
        AppContainer["AppContainer & AppContainerBuilder: src/lib.rs"]
    end

    subgraph Application_Layer ["2. Application Use Cases (src/application/)"]
        CliRunner["CliApplicationRunner"]
        ExecPlan["ExecuteRipPlanUseCase"]
        Lifecycle["RipLifecycleExecutor"]
        ProbeDisc["ProbeDiscUseCase"]
        RipSingle["RipSingleTitleUseCase"]
        RipBatch["RipTvBatchUseCase"]
        DumpIso["DumpIsoUseCase"]
        DualOutput["DualOutputRipUseCase (StreamTee)"]
        DrivePool["DrivePool"]
    end

    subgraph Domain_Layer ["3. Core Domain Layer (Pure Rust - src/domain/)"]
        Defaults["Defaults: src/domain/defaults.rs"]
        Entities["Entities: Disc, Metadata, Job, Options, Error"]
        ValueObjects["Value Objects: SanitizedName"]
        Naming["Naming: Plex/Jellyfin/Emby Taxonomy"]
        Heuristics["Heuristics: PAL Speedup, Cluster Ranking, TV Detection, Telecine IVTC"]
        Ports["Ports (Traits): Transcoder, Optical, Storage, Metadata, PostProcessor, etc."]
    end

    subgraph Infrastructure_Layer ["4. Infrastructure Adapters (Driven - src/infrastructure/)"]
        EnginesInfra["Engines: Native IFO, HandBrake, MakeMKV, MakeMKV+FFmpeg, Registry & Fallback"]
        PipelineInfra["Pipeline: StreamTee 128KB Dual-Output Multiplexer"]
        PostProcInfra["Post-Processors: 8-Stage PostProcessingPipeline"]
        FFmpegInfra["FFmpeg: Builder, Disc Formats, IVTC, Prober, Runner, Progress Parser"]
        OpticalInfra["Optical: Platform I/O, ISO-9660/IFO Parser, ISO Archiver, SCSI Controller"]
        MetadataInfra["Metadata: TMDB/OMDb/IMDb, TVMaze, Disc Cache & Rosetta Registry"]
        StorageInfra["Storage: Disk Guard, FS Util, Hash (SHA-256/FNV-1a), BoxSet, Queue, Output Paths"]
        NotifyInfra["Notifications: MQTT 3.1.1, Webhooks & Media Servers"]
        OCRInfra["OCR: Tesseract, SRT Builder & CLUT Normalizer"]
        SystemInfra["System: HTTP Pool, Media Monitor, File Dialogs, Process & Sync"]
    end

    UI_and_Presentation --> AppContainer
    AppContainer --> Application_Layer
    Application_Layer --> Domain_Layer
    Infrastructure_Layer -.->|Implements Ports| Domain_Layer
    Application_Layer -->|Dispatches via Ports| Domain_Layer
```

---

## 3. Module Responsibilities

### 3.1 Presentation, Library Root & Driving Adapters
- **[`src/lib.rs`](../src/lib.rs)**: Core library entry point, Cargo feature flag gating (`core`, `cli`, `gui`, `api`, `full`), Clean Architecture module declarations, and the Composition Root (`AppInitializer`, `AppContainer`, `AppContainerBuilder`, `PathResolver`, `DefaultPathResolver`).
- **[`src/main.rs`](../src/main.rs)**: Binary entry point dispatching desktop GUI (`#[cfg(feature = "gui")]`), CLI (`CliApplicationRunner`), or headless appliance daemon (`daemon::run_daemon`).
- **[`src/prelude.rs`](../src/prelude.rs)**: Convenient library prelude for external crate consumers (`use dvd_ripper::prelude::*;`).
- **[`src/cli.rs`](../src/cli.rs)**: Command-line argument schema (`Args`, positional `[INPUT]` with default `"auto"`), `EncodingOptions`, the segregated `EncodingOptionProvider` trait, and `From<&Args>` conversions into focused domain `*Spec` value objects (`VideoEncodingSpec`, `VideoFilterSpec`, `AudioEncodingSpec`, `SubtitleSpec`, `OutputNamingSpec`).
- **[`src/config.rs`](../src/config.rs)**: Flat TOML configuration parser (`AppConfig`, 61 keys) and default resolution precedence.
- **[`src/gui/`](../src/gui/mod.rs)**: Modular immediate-mode desktop GUI built with `eframe`/`egui` (`tabs/`, `components/`, `controller.rs`, `state.rs`, `theme.rs`). Features 6 tabs (`Rip`, `TV Box Sets`, `Job Queue`, `Benchmark`, `History`, `Settings`), disc-format-aware engine selection, Pro Video Pipeline controls, live telemetry, and cooperative cancellation.
- **[`src/api.rs`](../src/api/mod.rs)**: Embedded HTTP REST API server with `ApplianceStateStore`, connection rate-limiting (`MAX_CONCURRENT_API_CONNECTIONS = 32`), Slowloris read timeouts, length-hiding `constant_time_eq` Bearer/query-key authentication (`--api-key`), OpenAPI v3 JSON (`/api/openapi.json`), RapiDoc UI (`/docs`), Server-Sent Events live status stream (`/api/events`), Prometheus metrics (`/metrics`), and Web UI dashboard.
- **[`src/daemon.rs`](../src/daemon.rs)**: Headless multi-drive watcher daemon (`DaemonDriveWatcher`) that monitors optical drives, probes inserted DVD/Blu-ray/Audio CD discs, and coordinates ripping pipelines.

### 3.2 Application Use Cases (`src/application/`)
- **[`cli_runner.rs`](../src/application/cli_runner.rs)**: `CliApplicationRunner` and `CliMetadataResolver` driving non-interactive and interactive CLI sessions.
- **[`execute_rip_plan.rs`](../src/application/execute_rip_plan.rs)**: `ExecuteRipPlanUseCase` — unified cross-surface orchestrator (DRY across CLI, GUI, REST API, and Daemon) handling disk-space fallback, 3-way dispatch (ISO dump, TV batch/single episode, or Movie rip), optional OCR sidecar generation, and `PostProcessingPipeline` execution.
- **[`lifecycle.rs`](../src/application/lifecycle.rs)**: `RipLifecycleExecutor` — shared lifecycle coordinator for disk-space guards, `RipStarted` notifications, execution timing, optional `.nfo` generation, `RipRecord` history persistence, and `RipSuccess`/`RipCancelled`/`RipFailed` notifications.
- **[`probe_disc.rs`](../src/application/probe_disc.rs)**: `ProbeDiscUseCase` and `SessionDiscCache` coordinating optical drive inspection, fingerprint cache lookup, online metadata resolution, theatrical title ranking, and TV episode detection.
- **[`rip_single_title.rs`](../src/application/rip_single_title.rs)**: `RipSingleTitleUseCase` and fluent `RipSingleTitleRequestBuilder` orchestrating single movie/episode transcoding (with optional chapter ranges).
- **[`rip_tv_batch.rs`](../src/application/rip_tv_batch.rs)**: `RipTvBatchUseCase` and `RipTvBatchRequestBuilder` orchestrating multi-episode TV batch extraction, TVMaze episode titles, monolithic Play-All chapter segmentation, inter-episode drive settle delays, and cumulative box-set tracking.
- **[`dump_iso.rs`](../src/application/dump_iso.rs)**: `DumpIsoUseCase` and `DumpIsoRequestBuilder` for bit-exact 1:1 sector-by-sector archival ISO imaging.
- **[`dual_output_rip.rs`](../src/application/dual_output_rip.rs)**: `DualOutputRipUseCase` for simultaneous single-pass dual-output extraction (`StreamTee` for file sources, transcoder dispatch for optical directories).
- **[`drive_pool.rs`](../src/application/drive_pool.rs)**: `DrivePool` managing concurrent multi-drive status snapshots and per-drive atomic cancellation tokens.

### 3.3 Domain Layer (`src/domain/`)
- **[`defaults.rs`](../src/domain/defaults.rs)**: Single source of truth for canonical default constants shared across CLI, config, GUI, and domain ports.
- **[`entities/`](../src/domain/entities/mod.rs)**: Core data models (`disc.rs`, `error.rs` with 8-variant `DvdError`, `job.rs`, `media.rs`, `options.rs` with segregated `*Spec` structs).
- **[`value_objects/`](../src/domain/value_objects/mod.rs)**: Immutable validated value objects (`SanitizedName` and pure `sanitize_filename`).
- **[`naming.rs`](../src/domain/naming.rs)**: Pure domain Plex/Jellyfin/Emby naming taxonomy, sibling folder routing math, and episode/folder stem formatting.
- **[`heuristics/`](../src/domain/heuristics/mod.rs)**:
  - [`speedup.rs`](../src/domain/heuristics/speedup.rs): PAL 25fps vs 23.976fps runtime adjustment (~4% duration discrepancy resolution).
  - [`cluster_detector.rs`](../src/domain/heuristics/cluster_detector.rs): Title duration clustering, `C_PBIT` decoy scoring, bonus-extra classification, and deterministic theatrical title ranking.
  - [`tv_detector.rs`](../src/domain/heuristics/tv_detector.rs): Studio-intro/Play-All filtering and chapter-based episode segmentation.
  - [`telecine.rs`](../src/domain/heuristics/telecine.rs): `CadenceAnalyzer` classifying 5 `VideoCadence` states (`Progressive`, `SoftTelecine`, `HardTelecine`, `Interlaced`, `MixedCadence`) and recommending IVTC filter graphs.
- **[`ports/`](../src/domain/ports/mod.rs)**: Abstract `Send + Sync` trait interfaces (`Transcoder`, `DriveDetector`, `DiscInspector`, `TrayController`, `OpticalDrive`, `MetadataProvider`, `TvSeriesMetadataProvider`, `DiscFingerprintRepository`, `HistoryRepository`, `JobQueueRepository`, `BoxSetRepository`, `DiskSpaceGuard`, `Notifier`, `PostProcessor`, `IsoArchiver`, `OcrProcessor`, `AcousticSupervisor`, `DriveBenchmarkService`, `StreamProber`, `ThumbnailExtractor`, `VideoAnalyzer`, `FileDialogService`, `RosettaStoneRegistry`) plus reusable in-memory test doubles in [`testing.rs`](../src/domain/ports/testing.rs).

### 3.4 Infrastructure Adapters (`src/infrastructure/`)
- **[`engines/`](../src/infrastructure/engines/mod.rs)**:
  - `registry.rs`: Format-aware `TranscoderRegistry` routing 5 concrete engines (`ffmpeg`, `native`, `handbrake`, `makemkv`, `makemkv+ffmpeg`) plus `auto` cascade across DVD, Blu-ray (`BDMV`), and Audio CD (`CDDA`).
  - `native_cell_extractor.rs`: Pure Rust 2048-byte sector Program Chain (`VTS_PGCITI` / `C_PBIT`) extractor with `.BUP` backup support, fault-tolerant sector stepping, and an 8-chunk circuit breaker.
  - `handbrake.rs`: `HandBrakeTranscoder` (`HandBrakeCLI` / `libdvdnav`).
  - `makemkv.rs` & `makemkv_ffmpeg.rs`: `MakeMkvTranscoder` (`makemkvcon` robot mode + Blu-ray `.mpls` probing) and two-stage `MakeMkvFfmpegTranscoder`.
  - `fallback.rs`: `AutoFallbackTranscoder` priority cascade orchestrator.
  - `binary_resolver.rs` & `process.rs`: Cross-platform external binary discovery (`ExternalBinarySpec`), supervised line streaming (`run_supervised_process_lines`), and intermediate FFmpeg Stage-2 command building.
- **[`ffmpeg/`](../src/infrastructure/ffmpeg/mod.rs)**: Modular FFmpeg command builder (`builder.rs`), Blu-ray/Audio CD format helpers (`disc_formats.rs`), IVTC detector (`ivtc_detector.rs`), filter pipeline (`pipeline.rs`), stream/SSIM/PSNR/crop prober (`prober.rs`), supervised runner (`process_runner.rs` with `ChildGuard`), zero-allocation progress parser (`progress_parser.rs`), thumbnail/preview generator (`thumbnail.rs`), and `FfmpegTranscoder` (`transcoder.rs`).
- **[`optical/`](../src/infrastructure/optical/mod.rs)**: Platform optical I/O (`platform/{windows,unix,macos}.rs`), disc format/AACS/volume/fingerprint analysis (`disc_analysis.rs`), binary `ifo_parser.rs`, 2-pass sector-rescuing `iso_archiver.rs` (`.iso.map`), `scsi_controller.rs`, `benchmark.rs`, and `PhysicalOpticalDrive` (`windows.rs`).
- **[`metadata/`](../src/infrastructure/metadata/mod.rs)**: TMDB/OMDb/IMDb waterfall (`omdb.rs`), TVMaze episode fetcher (`tvmaze.rs`), persistent offline `disc_cache.json` (`cache.rs`), and local Rosetta Stone Registry (`rosetta_registry.rs`).
- **[`storage/`](../src/infrastructure/storage/mod.rs)**: `disk_guard.rs`, shared filesystem/atomic-write/path-containment helpers (`fs_util.rs`), FNV-1a and FIPS 180-4 `Sha256` (`hash.rs`), `boxset.rs`, `job_queue.rs`, `json_history.rs`, `nfo_writer.rs`, `output_paths.rs` (`resolve_output_path`, `resolve_tv_output_path_with_title`), and RAII `TempResource` (`temp.rs`).
- **[`pipeline/`](../src/infrastructure/pipeline/mod.rs)**: Synchronous 128 KB `stream_tee.rs` multiplexer used by `DualOutputRipUseCase`.
- **[`post_processors/`](../src/infrastructure/post_processors/mod.rs)**: Composite `PostProcessingPipeline` (`pipeline.rs`) orchestrating 8 processors: `artwork.rs`, `nfo.rs`, `checksum.rs`, `audit_log.rs`, `history_purge.rs`, `script_hook.rs`, `media_server.rs`, and `tray_eject.rs`. See [Post-Processing Pipeline](POST_PROCESSING_PIPELINE.md).
- **[`notifications/`](../src/infrastructure/notifications/mod.rs)**: `CompositeNotifier`, MQTT 3.1.1 (`mqtt.rs`), standard and rich webhooks (`webhook.rs`, `rich_webhooks.rs`), and Plex/Jellyfin/Emby library scan triggers (`media_servers.rs`).
- **[`ocr/`](../src/infrastructure/ocr/mod.rs)**: `TesseractOcrService` (`tesseract.rs`), VobSub-to-SRT orchestration (`srt.rs`), and `clut_normalizer.rs`.
- **[`system/`](../src/infrastructure/system/mod.rs)**: Pooled HTTP client and URL validator (`http.rs`), native file dialogs (`file_dialog.rs`), media monitor (`media_monitor.rs`), subprocess helpers (`process.rs`), poison-resilient mutex utilities (`sync.rs`), and Win32 UTF-16 helpers (`win32.rs`).

---

## 4. Media Output Organization & Domain Naming

Output paths are separated into media-server-compliant hierarchies computed by pure domain naming logic ([`src/domain/naming.rs`](../src/domain/naming.rs)) and validated with filesystem containment checks in [`src/infrastructure/storage/output_paths.rs`](../src/infrastructure/storage/output_paths.rs):
- **Films**: `<out_dir>/<films_dir>/<Movie Title (Year)>/<Movie Title (Year)>.<ext>` (default subfolder: `Films`)
- **TV Series**: `<out_dir>/<tv_dir>/<Show Name (Year)>/Season <SS>/<Show Name - S<SS>E<EE>>.<ext>` (default subfolder: `TV`)

### Sibling Root Auto-Resolution & Custom Taxonomies
The path resolution engine (`resolve_films_root_with_tv`, `resolve_tv_root_with_films`, `resolve_films_root_custom`, `resolve_tv_root_custom`) handles custom destination directories and user-defined subfolder names:
- If `out_dir` ends in the TV subfolder (`TV`, `Series`, `TV Shows`), films are automatically routed into the configured films folder under the common parent directory.
- If `out_dir` ends in the films subfolder (`Films`, `Movies`, `Cinema`), TV series are automatically routed into the configured TV folder under the common parent directory.
- Redundant nesting (such as `Movies/Movies` or `Films/Films`) is prevented systematically.

For full details, see [Media Organization](MEDIA_ORGANIZATION.md) and [Custom Media Taxonomy & Naming](CUSTOM_MEDIA_TAXONOMY_AND_NAMING.md).

---

## 5. Testing & Verification

The codebase contains **387 automated tests** (`343` library unit tests, `4` installer binary tests, `5` CLI integration tests, `15` LSP architectural contract tests, and `20` doc-tests) plus 4 Criterion benchmark targets in [`benches/benchmarks.rs`](../benches/benchmarks.rs):
- Pure domain heuristic validation (PAL speedup, cluster ranking, TV episode clustering, telecine cadence).
- In-memory mock tests for application use cases (`RipSingleTitleUseCase`, `RipTvBatchUseCase`, `DumpIsoUseCase`, `ProbeDiscUseCase`, `ExecuteRipPlanUseCase`, `DualOutputRipUseCase`).
- Reusable test doubles in [`src/domain/ports/testing.rs`](../src/domain/ports/testing.rs) (`VirtualOpticalDrive`, `InMemoryHistoryRepository`, `InMemoryJobQueueRepository`, `InMemoryBoxSetRepository`, `InMemoryFingerprintRepository`, `RecordingNotifier`, `FixedDiskSpaceGuard`, `RecordingProgressObserver`, `MockTranscoder`, `MockIsoArchiver`, `MockTrayController`, `TestTempDir`).
- Liskov Substitution Principle (LSP) architectural contract tests in [`tests/lsp_contract_tests.rs`](../tests/lsp_contract_tests.rs).
- Cooperative cancellation propagation, `ChildGuard` process teardown, engine fallback cascades, FIPS 180-4 SHA-256 NIST vectors, path traversal containment, and HTTP security validation.

Execute the test suite and benchmarks locally with:

```bash
cargo test --all-features
cargo bench
```

---

## 6. Full Documentation Index

All **50 technical and user guides** (covering Getting Started, Optical Formats, Ripping Engines, Post-Processing, Automation & Appliance Mode, and Clean Architecture) are indexed centrally in the documentation hub:

- **[Documentation Hub (`docs/README.md`)](README.md)**
- **[Contributor Guide (`CONTRIBUTING.md`)](../CONTRIBUTING.md)**
