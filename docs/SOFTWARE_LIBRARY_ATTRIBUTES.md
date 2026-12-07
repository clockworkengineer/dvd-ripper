# Software Library Quality Attributes - `dvd-ripper`

A production-grade software library is more than functional code; it is an artifact designed for others to use, understand, verify, and rely upon.

`dvd-ripper` (`v0.5.0`, Rust Edition 2024, MSRV `1.88`) is engineered around the **10 Software Library Quality Attributes**, ensuring reliability, safety, testability, and architectural maintainability.

---

## 1. Quality Attributes Summary

```mermaid
graph LR
    subgraph Core_Attributes ["10 Quality Attributes"]
        A1["1. Intuitive API Design"]
        A2["2. Comprehensive Documentation"]
        A3["3. High Reliability"]
        A4["4. Performance & Efficiency"]
        A5["5. Maintainability"]
        A6["6. Flexibility & Customization"]
        A7["7. Strong Security"]
        A8["8. High Testability"]
        A9["9. Compatibility & Portability"]
        A10["10. Low Dependency Footprint"]
    end
```

---

## 2. Implementation in `dvd-ripper`

### Attribute 1: Intuitive API Design
- **Hexagonal Domain Ports**: Focused, single-responsibility traits in `crate::domain::ports` (`Transcoder`, `ProgressObserver`, `HistoryRepository`, `DiskSpaceGuard`, `Notifier`, `RosettaStoneRegistry`, `AcousticSupervisor`, `DriveDetector`, `DiscInspector`, `TrayController`, `PostProcessor`, `IsoArchiver`, `StreamProber`, `ThumbnailExtractor`, `VideoAnalyzer`, `OcrProcessor`, `FileDialogService`).
- **Idiomatic Ergonomics**:
  - `DvdResult<T> = Result<T, DvdError>` with `#[non_exhaustive]` on `DvdError` (`Io`, `Config`, `SecurityViolation`, `Subprocess`, `Cancelled`, `InsufficientDiskSpace`, etc.) and `From<std::io::Error>`.
  - `CancellationToken` (`src/domain/cancellation.rs`) providing an ergonomic, cloneable cooperative cancellation handle backed by `Arc<AtomicBool>`.
  - `NoopProgressObserver` and `FnProgressObserver` (`src/domain/ports/transcoder.rs`) for zero-boilerplate progress observation.
  - Closed, `#[non_exhaustive]` strongly-typed domain enums (`VideoCodec`, `TranscodeProfile`, `HwAccel`, `TonemapCurve`, `DeinterlaceAlgorithm`, `AudioDownmix`, `SubtitleFormat`, `ContainerFormat`, `RipEngine`, `OpticalDiscFormat`, `DvdSource`) implementing `Display`, `FromStr`, `Serialize`, and `Deserialize`.
  - Complete `#[must_use]` annotations on pure constructors, builders, and query methods, and comprehensive re-exports in [`src/prelude.rs`](../src/prelude.rs).

### Attribute 2: Comprehensive Documentation
- **Strict Rustdoc Gate**: `#![warn(missing_docs)]` and `#![deny(rustdoc::broken_intra_doc_links)]` enforced at the crate root, verified in CI with `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features` and `cargo test --doc --all-features`.
- **Markdown Manuals**: **50 specialized guides** indexed in [`docs/README.md`](README.md), covering CLI, GUI, Blu-ray/Audio CD, Ripping Engines, Post-Processing, REST API, Prometheus, Daemons, Hardware Acceleration, and Clean Architecture.
- **Architectural Diagrams**: Mermaid flowcharts, class diagrams, and layer topologies embedded across documentation.

### Attribute 3: High Reliability
- **Poison-Resilient Synchronization**: `MutexExt` and `RwLockExt` (`src/domain/sync.rs`) recover cleanly from poisoned locks across all registries, caches, and state stores without `.unwrap()` panics.
- **Overflow-Safe Binary Parsing**: Checked sector-to-byte arithmetic (`checked_mul`/`checked_add`) in `ifo_parser` and `native_cell_extractor`, UTF-8-safe SRT truncation, and real OS disk space probing via `libc::statvfs` on Unix and `GetDiskFreeSpaceExW` on Windows.
- **Child Process Lifecycle Guards & Watchdogs**: External subprocesses (`ffmpeg`, `HandBrakeCLI`, `makemkvcon`) use `ChildGuard` RAII handles plus 100ms cancellation watchdogs (`mpsc::recv_timeout`), and isolated per-job MakeMKV staging directories.
- **Thread-Safe Atomic File Persistence**: `atomic_write_file` and `atomic_write_private_file` use unique per-call temp files (`.{name}.{pid}.{seq}.tmp`), `sync_all()`, private `0o600`/`0o700` Unix permissions for config/secrets, and strict JSON loading with automatic corrupt-file backups.

### Attribute 4: Performance & Efficiency
- **Cached Sub-10ms Binary IFO Probing**: [`ifo_parser`](../src/infrastructure/optical/ifo_parser.rs) caches `VTS_xx_0.IFO` reads per title-set in a `HashMap`, eliminating redundant reads on 99-title discs.
- **Zero-Allocation Single-Pass Progress Parsing**: [`parse_ffmpeg_progress_bytes`](../src/infrastructure/ffmpeg/progress_parser.rs) scans raw stderr byte slices in a single linear pass with zero heap allocations.
- **Sequential Chunked Sector Recovery**: [`iso_archiver::rescue_sectors_with_progress`](../src/infrastructure/optical/iso_archiver.rs) reads sequentially in 256 KiB chunks without per-sector seeks (eliminating 512× read amplification), stepping down to 2048 B sectors only on read errors.
- **Responsive Desktop GUI**: Busy progress repaints are throttled to 10 Hz (`request_repaint_after(100ms)`), corrupt poster/thumbnail images fail once without 60 FPS decode retries, and rip-completion fingerprint caching / tray ejection run off the UI thread.
- **Criterion Benchmarks**: [`benches/benchmarks.rs`](../benches/benchmarks.rs) benchmarks progress parsing, 4 MiB sector copy & rescue, `tee_stream`, FIPS 180-4 `Sha256`, `fnv1a_64`/`fnv1a_128_interleaved_hex`, `sanitize_filename`, `escape_json_str`, `CadenceAnalyzer`, and binary IFO parsing.

### Attribute 5: Maintainability
- **Clean Architecture & SOLID Compliance**: Strict dependency rule — `domain` depends only on `std`/`anyhow`/`serde` (no `infrastructure`, `api`, or `chrono`); `infrastructure` implements `domain::ports` without coupling to `crate::api`; `application` orchestrates use cases via injected ports (`disk_guard`, `acoustic_supervisor`, `rosetta_registry`).
- **Modular API & Pure-`std` UTC Time**: Split `src/api/` into `mod.rs`, `dashboard.rs`, and `openapi.rs`; pure-`std` Howard Hinnant UTC calendar math in `src/domain/time.rs` replaces `chrono`.
- **Single Lazy Composition Root**: [`AppContainer`](../src/lib.rs) and lazy [`AppContainerBuilder`](../src/lib.rs) expose overrides for all 22 domain ports without eager disk I/O.

### Attribute 6: Flexibility & Customization
- **Format-Aware Engine Registry & Cascade**: `TranscoderRegistry` preserves custom registered engine IDs and `AutoFallbackTranscoder` aggregates capabilities dynamically across wrapped engines.
- **Pluggable Post-Processing & FFmpeg Pipelines**: [`PostProcessingPipeline`](../src/infrastructure/post_processors/pipeline.rs) supports `PipelineErrorPolicy::{BestEffortLog, CollectErrors, FailFast}`, `insert_before`, and `stage_count`; [`FfmpegCommandBuilder`](../src/infrastructure/ffmpeg/builder.rs) accepts custom `FfmpegArgPipeline` and `VideoCodecResolver` instances and wires `--hwaccel-fallback` software retry cleanly.

### Attribute 7: Strong Security
- **Secret Hygiene**: `SecretString` redacts secrets in `Debug`/`Display`; redacting `Debug` implementations on `AppConfig`, `Args`, `EncodingOptions`, `PostProcessContext`, `OmdbMetadataProvider`, and notifiers; no hardcoded API keys (`TMDB_API_KEY`/`OMDB_API_KEY`/`DVD_RIPPER_*` env vars); media server tokens sent via `X-Plex-Token`/`X-Emby-Token` headers rather than URL query strings.
- **API Server Hardening** ([`src/api/`](../src/api/mod.rs)):
  - Loopback-only default bind (`127.0.0.1:8080`); non-loopback binds refuse unauthenticated startup unless `--allow-unauthenticated-lan` is passed.
  - RAII `ConnectionGuard` connection slot limiting (`32` max), 10s socket timeouts, 64 KB header / 1 MB body caps, header-only auth parsing (blocking body-line spoofing), constant-time `api::constant_time_eq`, auth on `/api/status`, `/metrics`, and `/docs`, cross-origin POST CSRF blocking, strict CSP/Referrer-Policy/nosniff headers, XSS-escaped dashboard, and self-contained local `/docs` viewer (zero CDN scripts).
- **SSRF & Injection Defense**:
  - `validate_safe_http_url_with_policy` (`AllowPrivateLan` / `PublicInternetOnly`) blocks link-local cloud metadata (`169.254.0.0/16`, `fe80::/10`, `metadata.google.internal`) and URL userinfo; `shared_no_redirect_http_client()` disables redirects and enforces TLS >= 1.2 with response byte caps.
  - Fail-closed `ensure_path_contained` rejects `..`, `\\.\` device paths, and NTFS Alternate Data Streams (`:`); `TempResource::create_exclusive()` uses `O_CREAT|O_EXCL` (`0o600`); FFmpeg filter/lang allowlists and `sanitize_cli_path_arg` prevent argument/filtergraph injection; implicit CWD `./dvd-ripper.toml` autoloading is disabled.

### Attribute 8: High Testability
- **Complete In-Memory Test Doubles** (`feature = "test-utils"`): Every domain port has a deterministic, thread-safe mock in [`src/domain/ports/testing.rs`](../src/domain/ports/testing.rs) (`VirtualOpticalDrive`, `InMemoryHistoryRepository`, `InMemoryJobQueueRepository`, `InMemoryBoxSetRepository`, `InMemoryFingerprintRepository`, `InMemoryRosettaRegistry`, `RecordingNotifier`, `FixedDiskSpaceGuard`, `RecordingProgressObserver`, `RecordingPostProcessor`, `MockTranscoder`, `MockIsoArchiver`, `MockTrayController`, `MockDiscInspector`, `MockDriveDetector`, `MockAcousticSupervisor`, `MockDriveBenchmarkService`, `MockThumbnailExtractor`, `MockStreamProber`, `MockVideoAnalyzer`, `MockFileDialogService`, `MockMetadataProvider`, `MockTvMetadataProvider`, `MockVideoCodecResolver`, `TestTempDir`).
- **Offline, Hermetic Test Suites**: Unit tests, external-consumer library API integration tests (`tests/library_api_tests.rs`), loopback REST API security integration tests (`tests/api_integration_tests.rs`), CLI tests, LSP contract tests, and Rustdoc doctests all execute deterministically offline with zero host mutations.

### Attribute 9: Compatibility & Portability
- **Multi-OS Support**: Windows, Linux, and macOS (verified in CI across all 3 platforms).
- **Platform Optical I/O**: Dedicated adapters under [`src/infrastructure/optical/platform/`](../src/infrastructure/optical/platform/mod.rs) — Win32 Storage IOCTLs (`IOCTL_STORAGE_EJECT_MEDIA` / `IOCTL_STORAGE_LOAD_MEDIA`), Linux symlink-deduplicated `/dev/sr*` + `CDROM_SELECT_SPEED` (150 KB/s CD 1x units) + non-locking spindown, and macOS `drutil list` + `/Volumes/*` inspection.
- **OS-Native App Data Paths**: Respects `$XDG_DATA_HOME`/`$XDG_CONFIG_HOME`/`$XDG_VIDEOS_DIR` (Linux), `~/Library/Application Support/dvd-ripper` (macOS), and `%LOCALAPPDATA%\dvd-ripper` (Windows) with seamless read-fallback to existing `~/.dvd-ripper` directories.

### Attribute 10: Low Dependency Footprint
- **Real Cargo Feature Gating**: `clap`, `reqwest`, `toml`, `eframe`, `image`, and `rfd` are strictly optional; `chrono` was removed entirely in favor of pure-`std` `domain::time`.
- **Ultra-Lean Core Build**: `--lib --no-default-features --features core` compiles only **29 crates total** (82% reduction vs. 158 previously) with **zero** `reqwest`, `tokio`, `hyper`, `clap`, `toml`, `chrono`, `eframe`, `rfd`, or `image` dependencies — enforced automatically in CI on Rust MSRV `1.88`.
