# DVD Ripper Documentation Hub

Welcome to the central documentation index for **`dvd-ripper`** (`v0.5.0`, Rust Edition 2024). All guides are organized by workflow and verified against the Clean Architecture source tree under [`../src/`](../src/).

---

## 1. Getting Started & Installation

| Guide | Summary |
|---|---|
| [Dependencies & Installation](DEPENDENCIES_INSTALLATION.md) | Installing FFmpeg (`dvdvideo` demuxer), `libdvdcss`, MakeMKV (`makemkvcon`), HandBrakeCLI, and Tesseract OCR across Windows, Linux, and macOS. |
| [Installer & Service Guide](INSTALLER_AND_SERVICE_GUIDE.md) | Using `dvd-ripper-installer`, `scripts/install.sh`, PATH scoping, shortcuts, and Linux `systemd`/`udev` integration. |
| [Configuration Reference](CONFIGURATION.md) | Complete TOML configuration reference (`dvd-ripper.toml` / `~/.dvd-ripper/config.toml`), precedence rules, and sample template [`../dvd-ripper.toml.example`](../dvd-ripper.toml.example). |
| [CLI User Manual](CLI_GUIDE.md) | Complete positional `[INPUT]` syntax, CLI flags, short options, aliases, and end-to-end command recipes. |
| [Desktop GUI Guide](GUI_GUIDE.md) | Portable `eframe`/`egui` desktop UI: 6 compact tabs, Simple/Advanced modes, Blu-ray format badges, engine chip bar, Pro Video Pipeline, keyboard shortcuts, and window persistence. |
| [GUI Diagnostics & Error Recovery](GUI_DIAGNOSTICS_AND_ERROR_RECOVERY.md) | Typed `StatusSeverity`/`ActiveOperation`, plain-language `translate_error_message` recovery banner, single-step Undo (`Ctrl+Z`), pre-flight validation, and compact layout tokens. |
| [Troubleshooting & Diagnostics](TROUBLESHOOTING.md) | Diagnosing RipLock, Blu-ray AACS restrictions, scratched discs, disk guards, and binary discovery. |

---

## 2. Optical Formats, Ripping Engines & Hardware

| Guide | Summary |
|---|---|
| [Blu-ray, Audio CD & Multi-Disc Formats](BLURAY_AND_OPTICAL_FORMATS.md) | `OpticalDiscFormat` detection (`VIDEO_TS`, `BDMV`/AACS, `CDDA`), MakeMKV `.mpls` probing, format-aware engine filtering, FLAC extraction + `.m3u8`, and multi-disc concatenation. |
| [Alternative Ripping Engines](RIPPING_ENGINES.md) | All 5 concrete engines (`ffmpeg`, `native`, `handbrake`, `makemkv`, `makemkv+ffmpeg`), aliases, and the format-aware `auto` fallback cascade. |
| [MakeMKV Robot-Mode Integration](MAKEMKV_INTEGRATION_GUIDE.md) | `makemkvcon -r` streaming, `PRGV` progress parsing, `ExternalBinarySpec`, Blu-ray `.mpls` discovery, and the two-stage MakeMKV + FFmpeg pipeline. |
| [1:1 Archival ISO Dumping & Sector Rescue](ISO_ARCHIVAL_AND_SECTOR_RESCUE.md) | Bit-exact ISO imaging (`--iso`), dynamic 64 KB–2 MB DMA, 2-pass `ddrescue`-style sector rescue, `.iso.map` sidecars, and directory-to-ISO fallback. |
| [Hardware Acceleration](HARDWARE_ACCELERATION.md) | GPU transcoding for H.264, HEVC, and AV1 across NVIDIA NVENC, Intel QSV, Linux VAAPI, and V4L2 M2M. |
| [Cross-Platform Optical I/O](CROSS_PLATFORM_OPTICAL_IO.md) | Platform adapters (`optical/platform/{windows,unix,macos}.rs`), Win32 `IOCTL_CDROM_SET_SPEED`, Linux `CDROM_SELECT_SPEED`, macOS `drutil`, and tray controls. |
| [Acoustic & Thermal Management](ACOUSTIC_AND_THERMAL_MANAGEMENT.md) | Spindle speed profiles (`silent` 4x, `balanced` 8x, `turbo` 16x), `ScsiSpeedController`, and thermal focus-coil rest calculations. |
| [Copy Protection & Bad Sectors](COPY_PROTECTION_AND_BAD_SECTORS.md) | CSS, Blu-ray AACS, Sony ARccOS / Disney decoy scoring, `.BUP` fallback, `--check-protection`, and drive speed benchmarks. |
| [Optical Disc Scratch & Error Recovery](OPTICAL_DISC_SCRATCH_AND_ERROR_RECOVERY.md) | Physical read failures, sector-level circuit breakers, consecutive error bailouts, and multi-engine fallback recovery. |
| [MEncoder & Legacy Codec Study](MENCODER_AND_LEGACY_CODEC_STUDY.md) | Historical evaluation of MEncoder vs. the modern 5-engine `Transcoder` architecture. |

---

## 3. Video/Audio Processing, Subtitles & Media Organization

| Guide | Summary |
|---|---|
| [Pro Video Pipeline & Auto-CRF](PRO_VIDEO_PIPELINE_AND_AUTO_CRF.md) | `FfmpegArgPipeline`, `--auto-crop`, `--tonemap`, `--target-size-mb`, chapter ranges/splitting, multi-angle, `--rip-extras` classification, 10s live preview, and SSIM/PSNR Auto-CRF. |
| [Telecine & IVTC Cadence](TELECINE_AND_IVTC_CADENCE.md) | 5-category `VideoCadence` classification (`RFF >= 30%`, `MixedCadence`), `CadenceAnalyzer`, and `--detelecine` / `--ivtc` filter pipeline. |
| [Single-Pass Dual-Output Stream Tee](DUAL_OUTPUT_STREAM_TEE.md) | Synchronous 128 KB `tee_stream` multiplexer and `DualOutputRipUseCase` API. |
| [Subtitle Extraction & OCR](OCR_SUBTITLES.md) | Tesseract OCR (`OcrProcessor` / `TesseractOcrService`), `infrastructure/ocr/srt.rs`, VobSub `.idx` timing, and `clut_normalizer.rs`. |
| [TV Series Box Set Guide](TV_BOXSET_GUIDE.md) | Multi-disc cumulative episode tracking (`--auto-boxset`, `boxsets.json`), `--end-episode`, TVMaze titles, and Play-All chapter segmentation. |
| [Metadata Resolution & Disc Caching](METADATA_AND_DISC_CACHING.md) | 4-tier metadata waterfall (Offline `disc_cache.json` → TMDB → OMDb → IMDb Suggest JSONP), TVMaze episode catalogs, and `SessionDiscCache`. |
| [Disc Rosetta Stone Registry](DISC_ROSETTA_STONE_REGISTRY.md) | Deterministic 128-bit interleaved FNV-1a fingerprinting (`rosetta_registry.json`) and canonical decoy-bypass records. |
| [Media Organization](MEDIA_ORGANIZATION.md) | Plex/Jellyfin/Emby folder hierarchy, sibling routing, `<video_stem>.nfo`, `cover.jpg`/`folder.jpg`, and `.eng.srt` sidecars. |
| [Custom Media Taxonomy & Naming](CUSTOM_MEDIA_TAXONOMY_AND_NAMING.md) | Custom `--films-dir` / `--tv-dir` naming math, `SanitizedName`, and `.<ext>.sha256` sidecars. |
| [Post-Processing Pipeline & Integrity](POST_PROCESSING_PIPELINE.md) | Fault-isolated 8-stage `PostProcessingPipeline`, zero-dependency FIPS 180-4 SHA-256 checksums, JSON-Lines audit logs, and `DVD_*` script hooks. |
| [Job Queue & Batch Processing](JOB_QUEUE_AND_BATCH_PROCESSING.md) | Persistent `job_queue.json`, Fast-Spool to SSD (`--spool`, `.spool/<job_id>/`), `📋 Job Queue` tab, and `/api/queue/*` endpoints. |
| [Ripping History & Logging](RIPPING_HISTORY_AND_LOGGING.md) | `ripping_history.json` (`RipRecord`), optional file logging, `--audit-log`, and `--auto-cleanup-days`. |

---

## 4. Appliance, Daemon, API & Integrations

| Guide | Summary |
|---|---|
| [Daemon Appliance Mode](DAEMON_APPLIANCE_MODE.md) | Headless `--daemon` watcher (`DaemonDriveWatcher`), controlled vs. `--auto-rip` workflows, and embedded web server. |
| [Multi-Drive Pool](MULTI_DRIVE_POOL.md) | Concurrent multi-drive orchestration (`--drive-pool` / `--drives`), `DrivePool`, and per-drive API status/cancellation. |
| [REST API Reference](API_REFERENCE.md) | Complete HTTP REST endpoints, loopback default, Bearer/`X-API-Key` auth (`constant_time_eq`), CSRF/smuggling/rate-limiting, `/api/events` SSE, `/api/openapi.json`, and self-contained `/docs`. |
| [Web Dashboard & Remote Control](WEB_DASHBOARD_AND_REMOTE_CONTROL.md) | Zero-dependency embedded HTML5 dashboard (`/` & `/dashboard`), non-blocking toasts & in-page modals, SSE/offline badge, Job Queue card, History filter, and acoustic controls. |
| [Notifications & Smart Home](NOTIFICATIONS_AND_SMART_HOME.md) | Unified reference for `CompositeNotifier`, Discord/Telegram/Slack/Ntfy/Gotify webhooks (HMAC-SHA256 `X-Hub-Signature-256`), and MQTT 3.1.1 / Home Assistant discovery. |
| [Media Server Integration](MEDIA_SERVER_INTEGRATION.md) | Automatic Plex, Jellyfin, and Emby library scan triggers, NFO metadata generation, and cover artwork. |
| [Prometheus & Health Monitoring](PROMETHEUS_AND_MONITORING.md) | `/metrics` exposition dictionary (5 core metrics), `/api/health`, Prometheus scrape config, and Grafana queries. |
| [Telemetry & Event Streams](TELEMETRY_AND_EVENT_STREAMS.md) | `ProgressObserver`, 18-variant `ProgressEvent`, `/api/events` SSE stream, and notification event flow. |
| [Docker & Container Deployment](DOCKER_DEPLOYMENT.md) | Multi-stage `Dockerfile` (Rust 1.88, unprivileged `dvdripper`), hardened `docker-compose.yml` (`read_only`, `cap_drop: [ALL]`), `/dev/sr0` passthrough, and Unraid/TrueNAS recipes. |

---

## 5. Architecture, Library SDK & Contributor Docs

| Guide | Summary |
|---|---|
| [System Architecture](ARCHITECTURE.md) | Clean/Hexagonal layers, `src/lib.rs` composition root, `ExecuteRipPlanUseCase`, `RipLifecycleExecutor`, threading model, and module map. |
| [SOLID Architecture](SOLID_ARCHITECTURE.md) | Concrete application of SRP, OCP, LSP, ISP, and DIP across domain ports, adapters, and `AppContainer`. |
| [Rust Library Developer Guide](LIBRARY_GUIDE.md) | Embedding `dvd-ripper` as a Rust crate via `prelude::*`, `AppContainerBuilder`, programmatic use cases, and `VirtualOpticalDrive`. |
| [Legacy-to-Clean-Architecture Migration Guide](MIGRATION_GUIDE.md) | Upgrading library code past `v0.4.0`: mapping the 9 removed root modules and consolidated APIs to canonical paths. |
| [Cargo Features & Packaging](CARGO_FEATURES_AND_PACKAGING.md) | Dual `[lib]` + `[[bin]]` layout, `default = ["cli", "gui"]`, headless builds (`--no-default-features --features core`), and `cargo-deb`. |
| [Release & Distribution Guide](RELEASE_AND_DISTRIBUTION_GUIDE.md) | Release profile (`lto = "fat"`, `overflow-checks = true`), Windows/Unix installer bundles + `.sha256`, GitHub Actions releases, and pre-release checklists. |
| [Developer Guide](DEVELOPER_GUIDE.md) | Contributor onboarding, repository layout, adding new use cases/adapters, and deterministic unit testing. |
| [Testing & Code Coverage](TESTING_AND_COVERAGE.md) | 477-test suite (`425` lib unit, `4` installer, `25` integration/contract, `23` doc-tests), `TestRipHarness`, `TestTempDir`, `cargo-llvm-cov`, and Criterion benchmarks. |
| [Domain Errors & Circuit Breakers](ERROR_HANDLING_AND_DOMAIN_ERRORS.md) | 12-variant `#[non_exhaustive]` `DvdError` enum, `DvdResult<T>`, `DvdError::is_cancelled`, sector-level bailouts, `ChildGuard`, and `TempResource`. |
| [Security & Path Traversal Prevention](SECURITY_AND_PATH_TRAVERSAL.md) | 4-stage `ensure_path_contained`, `\\.\` / ADS blocking, `is_safe_filename`, `read_file_capped`, `O_NOFOLLOW`, atomic writes, and FIPS 180-4 SHA-256. |
| [Security Hardening & Threat Model](SECURITY_HARDENING_AND_THREAT_MODEL.md) | SSRF & DNS rebinding defense, RFC 2104 HMAC-SHA256 webhooks, `SecretString` zeroization, HTTP smuggling/CSRF/rate-limiting, subprocess timeouts, and bounded collections. |
| [Zero-Allocation Stream Parsing](ZERO_ALLOCATION_STREAM_PARSING.md) | `&[u8]` byte-window FFmpeg progress parsing, binary IFO probing, and Criterion benchmarks. |
| [Software Library Quality Attributes](SOFTWARE_LIBRARY_ATTRIBUTES.md) | Concrete mapping of the 10 core library quality attributes (Security, Performance, Reliability, Portability, Testability, etc.). |
| [UI Usability Heuristics](UI_USABILITY_HEURISTICS.md) | Mapping Jakob Nielsen's 10 Usability Heuristics onto the 6-tab Desktop GUI and Web Dashboard. |
| [Contributing](../CONTRIBUTING.md) | Code of conduct, architectural boundaries, formatting/clippy standards, and PR checklist. |
| [Changelog](../CHANGELOG.md) | Release history and `[Unreleased]` changes. |
