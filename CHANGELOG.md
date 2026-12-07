# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.0] - 2026-12-07

### Added
- **Jakob Nielsen's 10 Usability Heuristics UI Refactor & Compact Layout**:
  - Added typed status severity, active operation tracking, and plain-language error diagnostics (`src/gui/diagnostics.rs`) with an inline **Error Recovery Banner** (one-click fixes + collapsible technical details) and busy spinner feedback.
  - Added single-step **Undo (`Ctrl+Z`)** and inline Undo banner for queue removals, queue clears, and factory settings resets, plus confirmation modals with backdrop scrim (`render_modal_scrim`) for Clear Queue and Reset Defaults.
  - Extended pre-flight validation (`validate_rip_preflight_ext`) for free disk space, release year (`1888..=2100`), and chapter range (`start <= end`) across Rip and TV tabs; guarded `Enter` against text-field and modal triggers; added `Ctrl+1..6`, `F5`, `Ctrl+Q`, `Ctrl+Z`, `Ctrl+Shift+A`, and context-aware `Ctrl+F`.
  - Persisted `simple_mode`, `recent_out_dirs`, and `recent_searches` in `config.toml`; upgraded `❓ Help (F1)` to a searchable modal (always accessible while ripping) and `ℹ️ About` with live external tool detection and `📋 Copy Diagnostics`.
  - Upgraded the embedded Web Dashboard (`src/api/dashboard.rs`): replaced all blocking `alert()`/`confirm()` calls with non-blocking toasts and in-page modals, added SSE/Polling/Offline connection health badge, Job Queue card, History filter + Clear History, `/docs` link, collapsible Quick Help (`/` shortcut), and plain-language drive error callouts.
  - Compacted all 6 desktop GUI tabs with tighter spacing, full-width cards (`theme::compact_card`), and Progress & Telemetry placed directly below tab content to eliminate empty vertical gaps.
- **Expanded Unit Test Coverage**: Raised suite to **477 automated tests** (`425` library unit tests, `4` installer binary tests, `25` integration/contract tests, and `23` doc-tests).
- **7-Phase Deep Security, DoS & Deployment Hardening**:
  - **Outbound Network, SSRF, DNS Rebinding, HMAC & MQTT**: Hardened `src/infrastructure/system/http.rs` against non-standard IPv4 encodings (integer/hex/octal/short-form), WHATWG backslash authority bypasses, IPv6 zone-IDs, trailing-dot cloud metadata hostnames (`metadata.google.internal`, AWS IPv6 `fd00:ec2::254`, Alibaba `100.100.100.200`), and DNS rebinding via `validate_resolved_http_url`. Replaced plaintext `X-Webhook-Secret` header with RFC 2104 HMAC-SHA256 `X-Hub-Signature-256` signatures (`src/infrastructure/storage/hash.rs`), and hardened MQTT broker IP checks, IPv6 addresses, wildcard stripping, and payload caps.
  - **Embedded REST API Hardening (`src/api/mod.rs`)**: Added HTTP request-smuggling rejection (`Transfer-Encoding` -> `501`, duplicate/invalid `Content-Length` -> `400`, header NUL check), 10s wall-clock Slowloris deadline (`408`), per-IP failed-auth rate limiter (`429`), dedicated concurrency slots for SSE (`8`), thumbnails (`2`), and benchmarks (`1`), restricted `?api_key=` to SSE `/api/events` only (supporting `Authorization: Bearer` & `X-API-Key`), required auth on `/api/openapi.json`, minimized `/api/health` to `{"status":"healthy"}`, enforced `Sec-Fetch-Site: cross-site` & `Referer` CSRF protection, validated `drive`/numeric/batch bounds, and redacted raw 500 errors.
  - **Subprocess Timeouts, Line-Buffer Caps & Argument Safety**: Added `run_command_with_timeout` (`4 MiB` bounded pipe capture) and `validate_local_media_input_path` (blocking FFmpeg URI protocols like `http://`, `concat:`, `pipe:`, `crypto:`) across FFmpeg probing, cropdetect, Auto-CRF, thumbnails, preview clips, IVTC, benchmarks, Tesseract OCR, subtitle extraction, script hooks, and ISO archiving; capped subprocess stderr/stdout line buffers to 64 KiB; sanitized HandBrake/FFmpeg CLI paths and `AppConfig::sanitize_bounds()`.
  - **Filesystem Caps, Secret Zeroization & Audited `unsafe` FFI**: Added `read_file_capped`/`read_to_string_capped` across JSON state, TOML config (with Unix `0o077` permission warning), IFO tables (`4 MiB` cap + clamped BCD nibbles), and thumbnails; removed implicit CWD history hijacking; switched MakeMKV staging dirs to exclusive `0o700` creation; added symlink refusal (`O_NOFOLLOW`) to log appends; made Windows `disk_guard` fail closed; added pure-`std` volatile `Drop` zeroization to `SecretString`; removed fixed-buffer truncation in `get_volume_label`; documented every `unsafe` block with `// SAFETY:`.
  - **Installer, OS Openers, Bounded Collections & Deployment**: Reordered `dvd-ripper-installer` binary resolution away from CWD with atomic staged upgrades, symlink guards, expanded shell-path checks, and absolute Linux admin paths; added allowlist-based `is_safe_openable_file_path` blocking executables/scripts/URIs in `open_file_in_default_app`; bounded `DrivePool` (`64`), `SessionDiscCache` (`128`), `JsonHistoryRepository` (`5,000`), `JobQueue` (`500`), `DiskFingerprintCache` (`10,000`), and GUI thumbnails (`32`); eliminated remaining non-test `.expect()` calls; enabled `overflow-checks = true` in `[profile.release]`; hardened `Dockerfile` (`rust:1.88`, `--features cli`, unprivileged `dvdripper` user, `HEALTHCHECK`), `docker-compose.yml` (loopback bind, `read_only`, `cap_drop: [ALL]`, resource limits), `contrib/dvd-ripper.service` (unprivileged user + full systemd sandboxing), and `.github/workflows/ci.yml` (`permissions: contents: read` + `security-hardening` job).
- **10-Attribute Software Library Quality Refactor**:
  - **Security & Secret Hygiene**: Added `SecretString` redacting value object, redacting `Debug` implementations across config/CLI/metadata/notifiers, pure-`std` SSRF URL authority validator (`SsrfPolicy::{AllowPrivateLan, PublicInternetOnly}`), no-redirect TLS >= 1.2 HTTP client with capped response reads, header-based `X-Plex-Token`/`X-Emby-Token` auth, fail-closed `ensure_path_contained` blocking `\\.\` device paths and NTFS ADS, exclusive `TempResource::create_exclusive` (`0o600`), loopback-only REST API default (`127.0.0.1:8080`, `--api-bind`, `--allow-unauthenticated-lan`), CSRF cross-origin POST guard, CSP/Referrer-Policy/nosniff headers, XSS-escaped dashboard, and self-contained local `/docs` viewer.
  - **Idiomatic Rust Library API**: Added `CancellationToken`, `DvdResult<T>`, `#[non_exhaustive]` on `DvdError` (with `Io`, `Config`, `SecurityViolation`, `Subprocess`, `From<std::io::Error>`), `NoopProgressObserver`/`FnProgressObserver`, 9 strongly-typed `#[non_exhaustive]` domain enums (`VideoCodec`, `TranscodeProfile`, `HwAccel`, `TonemapCurve`, `DeinterlaceAlgorithm`, `AudioDownmix`, `SubtitleFormat`, `ContainerFormat`, `RipEngine`), expanded `prelude::*`, lazy 22-port `AppContainerBuilder`, `AppContainer::execute_rip_plan_use_case`, and `PipelineErrorPolicy::{BestEffortLog, CollectErrors, FailFast}`.
  - **Real Cargo Feature Gating & Minimal Core**: Removed `chrono` in favor of pure-`std` `domain::time`; made `clap`, `reqwest`, and `toml` optional behind granular features (`core`, `config`, `http`, `online-metadata`, `http-notifications`, `api`, `daemon`, `cli`, `gui`, `test-utils`, `full`), cutting `--features core` to 29 crates total (82% reduction) with MSRV `1.88`.
  - **Comprehensive Rustdoc, Test Doubles & CI**: Enabled `#![warn(missing_docs)]` and `#![deny(rustdoc::broken_intra_doc_links)]` across the entire library crate (0 warnings under `RUSTDOCFLAGS="-D warnings"`), added 8 missing port mocks (`MockDriveDetector`, `MockAcousticSupervisor`, `MockDriveBenchmarkService`, `MockThumbnailExtractor`, `MockVideoAnalyzer`, `MockFileDialogService`, `InMemoryRosettaRegistry`, `MockVideoCodecResolver`), added `tests/library_api_tests.rs` and `tests/api_integration_tests.rs`, expanded Criterion benchmarks (`benches/benchmarks.rs`), and hardened `.github/workflows/ci.yml` (417 automated tests passing offline).
- **Blu-ray (`BDMV` / AACS) & Multi-Format Optical Disc Support**:
  - Automatic optical format detection (`OpticalDiscFormat`: DVD-Video `VIDEO_TS`, Blu-ray `BDMV` + `/AACS` encryption detection, and Audio CD `CDDA`).
  - MakeMKV robot-mode title probing (`probe_disc_titles`) filtering `.mpls` playlists from duplicate `.m2ts` streams, plus `TranscoderRegistry::build_transcoder_for_disc` format-aware engine cascades.
  - Format-aware Desktop GUI disc pills, callout banners, and dynamic engine chip bar (`src/gui/components/engine_selector.rs`) that automatically disables incompatible engines and prevents accidental DVD-only failures on Blu-ray discs.
- **Zero-Dependency FIPS 180-4 SHA-256 Checksums**:
  - Replaced placeholder checksums with pure-Rust NIST-verified `Sha256` (`src/infrastructure/storage/hash.rs`) writing `<video>.<ext>.sha256` sidecars via `ChecksumPostProcessor`.
- **Unified Cross-Surface Rip Orchestration & Canonical Defaults**:
  - Introduced `ExecuteRipPlanUseCase` (`src/application/execute_rip_plan.rs`) and promoted `RipLifecycleExecutor` (`src/application/lifecycle.rs`) to unify ISO, TV batch, single TV episode, and movie execution across CLI, Daemon, REST API, and Desktop GUI.
  - Added `src/domain/defaults.rs` as the single source of truth for CLI, TOML config, domain specs, and GUI defaults.
  - Added typed `ProgressEvent` variants (`DetectionFailed`, `BenchmarkFailed`, `AutoCrfReady`) and background async Auto-CRF probing in `GuiApplicationController`.
  - Added `NotificationEvent::DiscDetected` routed through `AppContainer.notifier`.
- **Comprehensive Documentation Expansion**:
  - Added 9 new documentation guides including a central hub (`docs/README.md`), `MIGRATION_GUIDE.md`, `BLURAY_AND_OPTICAL_FORMATS.md`, `POST_PROCESSING_PIPELINE.md`, `METADATA_AND_DISC_CACHING.md`, `ISO_ARCHIVAL_AND_SECTOR_RESCUE.md`, `PRO_VIDEO_PIPELINE_AND_AUTO_CRF.md`, `NOTIFICATIONS_AND_SMART_HOME.md`, and `DOCKER_DEPLOYMENT.md`, and audited all 41 existing guides against the source code.

### Changed
- **8-Phase Repository-Wide DRY Refactor (`cb5f625`)**:
  - Extracted shared primitives into `src/infrastructure/storage/{fs_util,hash,boxset,job_queue,output_paths}.rs`, `src/infrastructure/system/{http,process,sync,win32}.rs`, `src/infrastructure/engines/process.rs`, `src/infrastructure/ffmpeg/prober.rs`, and `src/infrastructure/ocr/srt.rs`.
  - Unified binary IFO/PGC/BCD parsing in `ifo_parser.rs` (eliminating duplicated parsing in `native_cell_extractor.rs`) and consolidated engine aliases in `EngineDescriptor::aliases`.
  - Aliased `api::ApplianceStatusInfo` to `domain::entities::disc::DriveStatusInfo`, unified Prometheus metric snapshots with `/api/status`, and standardized `DualOutputRipUseCase::new` parameter ordering.
  - Refactored the Desktop GUI into `DiscFormatStyle`, shared `encoding_controls.rs` / `form_widgets.rs`, cached drive & disk-space polling off the UI render loop, and state-slice structs + typed `*TabAction` enums across all 6 tabs.
  - Centralized reusable mocks in `src/domain/ports/testing.rs` (`InMemoryFingerprintRepository`, `InMemoryBoxSetRepository`, `MockDiscInspector`, `RecordingPostProcessor`, `TestTempDir::file`), added `TranscodeJob::new` and `TestRipHarness`, and removed all stale `#[allow(dead_code)]` annotations.
  - Verified full suite: **387 automated tests** (`343` lib unit, `4` installer, `5` CLI integration, `15` LSP contract, `20` doc-tests) with 0 warnings across `core`, `clippy -D warnings`, `rustdoc`, and `bench --no-run`.

### Removed (Breaking for Legacy Root Imports)
- Hard-deleted all **9 deprecated legacy root facade modules** (`src/{dvd,ffmpeg,history,imdb,iso,mqtt,ocr,queue,utils}.rs`) and removed `#![allow(deprecated)]` from `src/lib.rs` (see `docs/MIGRATION_GUIDE.md`).
- Pruned 5 unused CLI `*Config` structs (`TranscodeConfig`, `AudioSubtitleConfig`, `StorageConfig`, `IntegrationConfig`, `TvModeConfig`) and dead internal API endpoint wrappers.

### Fixed
- Eliminated duplicate history recording, cover artwork writing, and tray ejection in the Desktop GUI; wired GUI `nfo` setting and subtitle OCR sidecars through `ExecuteRipPlanUseCase`.
- Fixed `apply_standard_transcode_encoding` skipping software codec selection when `hwaccel = "copy"` in Stage-2 MakeMKV+FFmpeg pipelines.
- Fixed GUI remaining stuck in busy state upon drive benchmark failure, fixed `"superfast"` speed preset drift between Rip and Settings tabs, and fixed History tab status coloring for `"Completed"` records.
- Fixed `Dockerfile` (Rust `1.85` for Edition 2024, positional `/dev/sr0`, `EXPOSE 8080`), `docker-compose.yml` port mapping, and `contrib/dvd-ripper.service` positional `/dev/sr0`.

## [0.4.0] - 2026-11-13

### Added
- **Configurable Media Taxonomies & Custom Subfolder Routing**:
  - Made Films and TV destination subfolders fully configurable via `--films-dir` and `--tv-dir` CLI flags, `films_dir` and `tv_dir` configuration settings, and the Desktop GUI Settings tab.
  - Sibling directory auto-resolution dynamically recognizes custom folder names (e.g. `Movies` and `Series`) without creating nested duplicate directories.
  - Added live dynamic destination path preview badge to Desktop GUI Rip tab.
  - Elevated path resolution and hierarchy formatting to pure domain logic (`src/domain/naming.rs`) conforming to Single Responsibility Principle.
- **7 Architectural Supremacy Pillars**:
  - **Optical Drive Acoustic & Thermal Supervisor**: Active SCSI speed negotiation (`IOCTL_CDROM_SET_SPEED`) with 3 profile tiers (`Silent` 4x whisper-quiet, `Balanced` 8x standard, `Turbo` 16x+ maximum) and laser focus-coil thermal rest intervals to prevent optical pickup burnout on damaged discs.
  - **Single-Pass Dual-Output Engine (`StreamTee`)**: Concurrent stream multiplexer writing both a bit-for-bit archival master (`.mkv`/`.iso`) and a lightweight transcoded streaming file (`.mp4`) simultaneously in a single read pass, cutting optical drive wear and laser exposure by 50%.
  - **Cadence-Aware 3:2 Pulldown IVTC Pipeline**: Algorithmic video cadence classification inspecting MPEG-2 Repeat First Field (`RFF`), Top Field First (`TFF`), and progressive sequence flags to perform lossless inverse telecine (`fieldmatch + decimate`), restoring native 23.976p film without cadence judder.
  - **Disc Rosetta Stone Registry**: Deterministic 128-bit optical volume fingerprinting (`compute_optical_rosetta_hash`) and offline canonical metadata store, instantly bypassing multi-hundred playlist decoy traps (Lionsgate, Disney) in 0.001 seconds without scanning.
  - **Autonomous Robotic Homelab Appliance**: Autonomous optical media arrival monitor (`PollingMediaMonitor`) detecting tray load transitions, triggering end-to-end rip/eject lifecycles, and dispatching rich Discord embed cards and Telegram HTML alerts with poster art and duration stats.
  - **Smart Subtitle Palette (CLUT) Normalizer & Text Cleaner**: Automatically detects corrupted, transparent, or low-contrast IFO Color Lookup Tables and normalizes them to broadcast-standard high contrast (`#FFFFFF` text, black border), while cleaning OCR scanning ambiguities (quotes, em-dashes, pronoun misreads).
  - **Universal Embedded Web Dashboard & Live Remote Controller**: Zero-dependency responsive mobile/desktop web console (`http://localhost:8080/dashboard`) with live Server-Sent Events (SSE) telemetry, one-click acoustic profile switching (`POST /api/acoustic`), tray ejection, and title candidate selection.
- **Full DRY Architectural Refactoring**:
  - Unified rip lifecycle recording and notification dispatch via extracted `record_and_notify_outcome`.
  - Consolidated duplicate traits (`HistoryStorage`, `MediaServerNotifierPort`) and standardized NFO generation across use cases.
- **Engineering Documentation & Theoretical Foundations**:
  - Published 4 new comprehensive engineering guides: `CUSTOM_MEDIA_TAXONOMY_AND_NAMING.md`, `MENCODER_AND_LEGACY_CODEC_STUDY.md`, `SECURITY_AND_PATH_TRAVERSAL.md`, and `CROSS_PLATFORM_OPTICAL_IO.md`.
  - Added comprehensive Settings Tab documentation to `GUI_GUIDE.md`.
- **Enterprise Test Expansion**:
  - Expanded test suite to **409 unit tests + 20 doc-tests** with 0 warnings under strict `-D warnings`.

## [0.3.0] - 2026-11-03

### Added
- **Multi-Drive Concurrent Watcher Pool**:
  - Concurrent multi-drive appliance monitoring and simultaneous ripping (`--drive-pool "D:,E:,F:"` or `/dev/sr0,/dev/sr1`).
  - Thread-safe `DrivePoolState` registry with independent per-drive progress tracking, cancellation tokens, and automated tray ejection.
  - Dedicated pool management REST endpoints (`GET /api/pool/status`, `GET /api/drives`, `POST /api/trigger`).
- **Prometheus Telemetry & Health Monitoring**:
  - Standard Prometheus exposition format endpoint (`GET /metrics`) exposing `dvd_ripper_completed_rips_total`, `dvd_ripper_failed_rips_total`, `dvd_ripper_active_jobs`, `dvd_ripper_queued_jobs`, and `dvd_ripper_progress_percent`.
  - Lightweight appliance health probe endpoint (`GET /api/health`).
- **Tesseract OCR Subtitle Extraction**:
  - Optical character recognition engine converting DVD `dvdsub` bitmap overlays into SubRip (`.srt`) sidecars (`--ocr`, `--ocr-lang`, `--tesseract`).
  - Prevents server-side video transcoding on Plex, Jellyfin, and Emby by delivering universal text subtitle streams.
- **REST API & Telemetry Expansion**:
  - Added REST endpoints: `/api/history` (structured ripping history), `/api/history/clear` (history reset), `/api/disc-cache` (inspect cached disc fingerprints), `/api/queue/batch` (batch queue operations), `/api/thumbnail` (frame preview extraction), and `/api/ws` (WebSocket live progress stream).
  - Extended `POST /api/rip` with sector ISO formatting options (`format: "iso"`), audio track selection, and custom transcoding profiles.
- **Enterprise Test Suite & Code Coverage**:
  - Expanded unit and integration test suite to **321 passing tests (0 failures)**.
  - Elevated overall workspace line coverage from **49.51% to 83.15%** (15,915 lines covered).
  - Added fast in-process HTTP mock socket responders, isolated test mutexes, and non-blocking process execution patterns.
- **Modular GUI Architecture**:
  - Refactored Desktop GUI into dedicated component and tab modules under `src/gui/` (`controller.rs`, `state.rs`, `theme.rs`, `components/`, `tabs/`).

### Fixed
- **Optical Drive Fingerprint Null Hash Collision**: Guarded empty/unmounted optical drive hash (`disc_08c643c98b44bb79`) against cache pollution across empty drive lookups.
- **Windows Process Execution Safety**: Eliminated interactive terminal hangs in background script execution by utilizing explicit batch script terminations.
- **Non-blocking Device Probing**: Replaced slow OS optical device timeouts on missing media paths with instantaneous mock validation.

## [0.2.0] - 2026-10-21

### Added
- **1:1 Archival ISO Mode**: Sector-by-sector raw optical disc imaging (`--iso`) across CLI, Desktop GUI, and Web REST API (`POST /api/rip` with `format: "iso"`), featuring real-time sector copy progress and cancellation support.
- **Clean Architecture & SOLID Unification**:
  - Domain entities (`FilmMetadata`, `RipRecord`, `DvdError`, `RipJob`, `OpticalMedia`) isolated in `src/domain/`.
  - Formal Ports & Adapters interfaces (`MetadataProvider`, `DriveDetector`, `Transcoder`, `Notifier`, `HistoryRepository`, `DiskSpaceGuard`).
  - Dynamic dependency injection container `AppContainer` wiring use case coordinators (`RipSingleTitleUseCase`, `RipTvBatchUseCase`, `ProbeDiscUseCase`) directly into CLI and GUI runtimes.
- **Automated Multi-OS CI/CD Pipeline**:
  - Matrix testing on Windows (`windows-latest`), Linux (`ubuntu-latest`), and macOS (`macos-latest`).
  - Enforcement of `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, headless `cargo clippy --no-default-features`, and `cargo test`.
  - Automated release pipeline cross-compiling release binaries for `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-apple-darwin`, and `aarch64-apple-darwin` with `SHA256SUMS.txt` cryptographic digests.
- **Integration Test Suite**: `tests/cli_tests.rs` covering `--help`, `--version`, and graceful error handling for missing drives across binaries.
- **Container Appliance & NAS Deployment**:
  - Multi-stage `Dockerfile` producing minimal Debian Bookworm runtime image for automated headless ripping on Unraid, TrueNAS, and Synology.
  - `docker-compose.yml` with `/dev/sr0` optical drive passthrough and persistent volume mappings.
- **Installer & PATH Scoping**:
  - Enhanced `dvd-ripper-installer` with system vs. user PATH scope selection on Windows (`Machine` registry scope when `--system` is specified).
  - Standalone Unix quick-installer script in `scripts/install.sh` for one-line deployment.
  - Debian package configuration (`cargo-deb`) in `Cargo.toml`.

### Fixed
- **Headless Build Orthogonality**: Gated GUI dependencies (`rfd::FileDialog`, `eframe`, `image`) behind `cfg(feature = "gui")` to guarantee clean compilation with `--no-default-features`.
- **PowerShell COM Quote Escaping**: Escaped single quotes in optical volume labels during Windows WMI/COM disc queries.
- **Linter & Warning Cleanliness**: Resolved all clippy warnings across all compilation targets and feature flags under `-D warnings`.
- **Repository Metadata**: Corrected repository and documentation URLs to `https://github.com/clockworkengineer/dvd-ripper`.

---

## [0.1.0] - 2026-10-14

### Added
- Native portable Desktop GUI built with `eframe` / `egui`.
- CLI engine utilizing FFmpeg `dvdvideo` demuxer.
- Automated OMDb and IMDb metadata fetching and cover artwork caching.
- Multi-episode TV series detection and TVMaze auto-naming.
- TV box set multi-disc tracking and cumulative episode numbering.
- Video deinterlacing (`bwdif`, `yadif`, `w3fdif`) and 3D spatial/temporal denoising (`hqdn3d`).
- Hardware accelerated transcoding (NVENC, QSV, VAAPI) for H.264, HEVC, and AV1.
- Embedded HTTP REST API and HTML5 live dashboard on port 8080.
- Telemetry notifiers: Webhook (JSON) and Home Assistant MQTT.
- On-the-fly subtitle OCR generating external SubRip (`.srt`) sidecars.
