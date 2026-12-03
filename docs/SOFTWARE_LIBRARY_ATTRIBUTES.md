# Software Library Quality Attributes - `dvd-ripper`

A production-grade software library is more than functional code; it is an artifact designed for others to use, understand, verify, and rely upon.

`dvd-ripper` (`v0.4.0`, Rust Edition 2024) is engineered around the **10 Software Library Quality Attributes**, ensuring reliability, safety, testability, and architectural maintainability.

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
- **Hexagonal Domain Ports**: Focused, single-responsibility traits in `crate::domain::ports`:
  - `Transcoder`: Abstraction for video encoding and remuxing engines (`capabilities`, `transcode`, `transcode_chapter_range`).
  - `ProgressObserver`: Decoupled event notification handler (`on_progress`, `on_log`, `on_title_start`, `on_title_complete`).
  - `HistoryRepository`: Ripping ledger persistence (`load_history`, `append_record`, `clear_history`).
  - `DiskSpaceGuard`: Storage pre-flight verification (`check_free_space`).
  - `Notifier`: Multi-channel telemetry dispatcher (`send`).
- **Strongly Typed Request & Option Models**: Fluent builders (`RipSingleTitleRequest::builder`, `RipTvBatchRequest::builder`, `DumpIsoRequest::builder`) and typed structs (`TranscodeJob`, `TranscodeOptions`, `RipPlanRequest`, `RipTaskSpecification`) prevent parameter confusion.

### Attribute 2: Comprehensive Documentation
- **Rustdoc Everywhere**: Public structs, enums, functions, and modules include Rustdoc comments with `# Parameters`, `# Errors`, `# Panics`, and **20 verified doc-tests**.
- **Markdown Manuals**: **50 specialized guides** indexed in [`docs/README.md`](README.md), covering CLI, GUI, Blu-ray/Audio CD, Ripping Engines, Post-Processing, REST API, Prometheus, Daemons, Hardware Acceleration, and Clean Architecture.
- **Architectural Diagrams**: Mermaid flowcharts, class diagrams, and layer topologies embedded across documentation.

### Attribute 3: High Reliability
- **Cooperative Cancellation Tokens**: Long-running operations accept `Option<Arc<AtomicBool>>` cancellation flags evaluated via the canonical `DvdError::is_cancelled` helper for immediate, non-blocking termination.
- **Child Process Lifecycle Guards**: External subprocesses (`ffmpeg`, `HandBrakeCLI`, `makemkvcon`) are wrapped in `ChildGuard` RAII handles that automatically terminate child processes on cancellation, error, or panic.
- **Atomic File Operations**: Configuration, history (`ripping_history.json`), cache (`disc_cache.json`), and box-set records (`boxsets.json`) are written via sibling temporary files (`.tmp_{pid}`) and atomic renames (`atomic_write_file`) to prevent partial writes.

### Attribute 4: Performance & Efficiency
- **Sub-10ms Binary IFO Probing**: [`ifo_parser`](../src/infrastructure/optical/ifo_parser.rs) reads optical disc structures (`VIDEO_TS.IFO`, `VTS_xx_0.IFO`, and `.BUP` backups) directly in pure Rust in under 10 milliseconds, avoiding multi-second FFmpeg subprocess startups.
- **Zero-Allocation Progress Parsing**: [`parse_ffmpeg_progress_bytes`](../src/infrastructure/ffmpeg/progress_parser.rs) parses raw stderr byte slices into borrowed `ProgressSlice<'a>` views with zero heap allocations, benchmarked with Criterion in [`benches/benchmarks.rs`](../benches/benchmarks.rs).
- **Buffered Sector Extraction**: 64 KiB chunked reads with 1 MiB buffered writes (`BufWriter`) in `NativeIfoTranscoder` and dynamic 64 KiB–2 MiB DMA buffers in `iso_archiver` maximize sequential optical throughput.

### Attribute 5: Maintainability
- **Clean Architecture & SOLID Compliance**: Strict dependency rule — `domain` has zero external I/O or UI dependencies; `infrastructure` implements `domain::ports`; `application` orchestrates use cases; presentation layers (`cli`, `gui`, `api`, `daemon`) invoke application use cases.
- **Single Composition Root**: [`AppContainer`](../src/lib.rs) wires concrete adapters to ports and exposes `build_production`, `build_from_args`, and `AppContainer::builder`.

### Attribute 6: Flexibility & Customization
- **Format-Aware Engine Registry & Cascade**: `TranscoderRegistry` and `AutoFallbackTranscoder` route across 5 concrete engines (`ffmpeg`, `native`, `handbrake`, `makemkv`, `makemkv+ffmpeg`) based on detected disc format (`DVD`, `Blu-ray`, `Audio CD`) and encryption state.
- **Pluggable Post-Processing Pipeline**: [`PostProcessingPipeline`](../src/infrastructure/post_processors/pipeline.rs) composes 8 independent `PostProcessor` stages (artwork, `.nfo`, FIPS 180-4 SHA-256 checksums, audit log, history purge, script hook, media server refresh, tray eject).

### Attribute 7: Strong Security
- **API Server & HTTP Hardening** ([`src/api.rs`](../src/api.rs)):
  - Max concurrent connection limit (`MAX_CONCURRENT_API_CONNECTIONS = 32`) returning HTTP `503 Service Unavailable` under saturation.
  - Strict socket read/write timeouts (`Duration::from_secs(10)`) and request/body size caps (`64 KB` headers / `1 MB` payload) preventing Slowloris and memory-exhaustion DoS attacks.
  - Zero-dependency length-hiding constant-time comparison (`api::constant_time_eq`) for API key Bearer/query token validation.
- **Outbound HTTP URL Validation** ([`src/infrastructure/system/http.rs`](../src/infrastructure/system/http.rs)):
  - `validate_safe_http_url` verifies all outbound webhook and media server URLs before dispatch, enforcing `http://` or `https://` schemes, a non-empty valid host authority, and rejecting ASCII control/CRLF injection bytes (`< 0x20` or `0x7F`). Private LAN and loopback hosts (e.g. `192.168.x.x`, `localhost`) are intentionally permitted so self-hosted Plex, Jellyfin, Emby, Ntfy, Gotify, and local webhook receivers work out of the box.
- **Path Traversal & Filename Guards** ([`src/infrastructure/storage/fs_util.rs`](../src/infrastructure/storage/fs_util.rs)):
  - `ensure_path_contained` enforces 4-stage directory containment with Windows `\\?\` verbatim-prefix normalization.
  - `is_safe_filename` and `sanitize_filename` strip illegal characters, null/control codes, traversal tokens, and Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`).
- **Command Injection Prevention**:
  - External tools (`ffmpeg`, `HandBrakeCLI`, `makemkvcon`, `tesseract`, post-scripts) are spawned via direct argument vectors (`std::process::Command::arg`) rather than shell string interpolation.
- **Zero-Dependency Cryptographic Integrity**:
  - Streaming FIPS 180-4 SHA-256 ([`src/infrastructure/storage/hash.rs`](../src/infrastructure/storage/hash.rs)) validated against NIST test vectors for `--checksum` sidecars.

### Attribute 8: High Testability
- **In-Memory Test Doubles**: Thread-safe test doubles in [`src/domain/ports/testing.rs`](../src/domain/ports/testing.rs) (`VirtualOpticalDrive`, `InMemoryHistoryRepository`, `InMemoryJobQueueRepository`, `InMemoryBoxSetRepository`, `InMemoryFingerprintRepository`, `RecordingNotifier`, `FixedDiskSpaceGuard`, `RecordingProgressObserver`, `MockTranscoder`, `MockIsoArchiver`, `MockTrayController`, `TestTempDir`).
- **Comprehensive Verification**: **387 automated tests** (`343` library unit tests, `4` installer binary tests, `5` CLI integration tests, `15` LSP architectural contract tests, and `20` doc-tests) executing deterministically without physical optical hardware or network access.

### Attribute 9: Compatibility & Portability
- **Multi-OS Support**: Windows, Linux, and macOS.
- **Universal Optical Source Abstraction**: `DvdSource` normalizes optical device paths (`/dev/sr0`, `\\.\D:`), Windows drive letters (`'D'`), directories, and `.iso` files across platforms.
- **Platform Optical I/O**: Dedicated platform adapters under [`src/infrastructure/optical/platform/`](../src/infrastructure/optical/platform/mod.rs) (`windows.rs`, `unix.rs`, `macos.rs`).

### Attribute 10: Low Dependency Footprint
- **Zero-Dependency Core Primitives**: Pure Rust standard library powers the embedded HTTP/SSE/OpenAPI/Prometheus server, constant-time token comparison, MQTT 3.1.1 packet encoder, binary DVD IFO/BUP parser, FNV-1a fingerprinting, and FIPS 180-4 SHA-256 hasher.
- **Optional Desktop GUI**: Heavy GUI crates (`eframe`, `image`, `rfd`) are gated strictly behind the `gui` feature. While [`Cargo.toml`](../Cargo.toml) sets `default = ["cli", "gui"]` for turnkey desktop installs, headless library and server builds can opt out cleanly via `default-features = false, features = ["core"]` or `features = ["cli", "api"]`.
