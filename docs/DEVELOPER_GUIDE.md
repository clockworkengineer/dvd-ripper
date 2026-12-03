# Developer Onboarding & Architecture Guide - `dvd-ripper`

Welcome to the `dvd-ripper` developer documentation. This guide details the repository layout, compilation workflows, Clean Architecture boundaries, extending ports and adapters, writing in-memory mock tests, and coding conventions for `dvd-ripper` (`v0.4.0`, Rust Edition 2024).

---

## 1. Repository Layout & Crate Structure

The repository follows **Clean / Hexagonal Architecture** with distinct concentric layers:

```text
dvd-ripper/
├── Cargo.toml                        # Dual-crate config ([lib] + [[bin]]), features & benches
├── benches/
│   └── benchmarks.rs                 # Criterion micro-benchmarks (parser, sectors, heuristics)
├── tests/
│   ├── cli_tests.rs                  # 5 CLI & installer binary integration tests
│   └── lsp_contract_tests.rs         # 15 SOLID/LSP behavioral subtyping contract tests
├── src/
│   ├── lib.rs                        # Library root, feature gating & AppContainer Composition Root
│   ├── prelude.rs                    # External consumer prelude (`use dvd_ripper::prelude::*;`)
│   ├── main.rs                       # Binary entry point (GUI / CLI / Daemon dispatch)
│   ├── cli.rs                        # clap Args schema, EncodingOptions & EncodingOptionProvider
│   ├── config.rs                     # Flat TOML AppConfig (61 keys) & precedence merging
│   ├── api.rs                        # Embedded REST API, SSE (/api/events), OpenAPI & Prometheus
│   ├── daemon.rs                     # Headless multi-drive watcher daemon
│   ├── bin/
│   │   └── installer.rs              # Standalone cross-platform installer binary
│   │
│   ├── gui/                          # MODULAR DESKTOP GUI (eframe/egui, #[cfg(feature = "gui")])
│   │   ├── mod.rs                    # Frame lifecycle, shortcuts & viewport persistence
│   │   ├── controller.rs             # Background worker thread & RipTaskSpecification dispatcher
│   │   ├── state.rs                  # Reactive DvdRipperApp state container
│   │   ├── theme.rs                  # Catppuccin Mocha palette & disc-format styling
│   │   ├── components/               # dialogs, disk_guard, drive_selector, encoding_controls,
│   │   │                             # engine_selector, form_widgets, status_banner
│   │   └── tabs/                     # rip_tab, tv_tab, queue_tab, benchmark_tab, history_tab, settings_tab
│   │
│   ├── domain/                       # PURE DOMAIN LAYER (Zero external I/O or UI dependencies)
│   │   ├── defaults.rs               # Canonical default constants shared across all layers
│   │   ├── naming.rs                 # Pure Plex/Jellyfin/Emby taxonomy & sibling root math
│   │   ├── entities/                 # disc, error (DvdError), job, media, options (*Spec)
│   │   ├── value_objects/            # SanitizedName & pure sanitize_filename
│   │   ├── heuristics/               # cluster_detector, speedup, telecine, tv_detector
│   │   └── ports/                    # Abstract DIP traits & reusable in-memory testing doubles
│   │
│   ├── application/                  # APPLICATION LAYER (Orchestrates domain entities & ports)
│   │   ├── cli_runner.rs             # CliApplicationRunner & CliMetadataResolver
│   │   ├── execute_rip_plan.rs       # Unified 3-way ISO/TV/Movie orchestrator (ExecuteRipPlanUseCase)
│   │   ├── lifecycle.rs              # Shared RipLifecycleExecutor (guard, notify, NFO, history)
│   │   ├── probe_disc.rs             # ProbeDiscUseCase & SessionDiscCache
│   │   ├── rip_single_title.rs       # RipSingleTitleUseCase & fluent builder
│   │   ├── rip_tv_batch.rs           # RipTvBatchUseCase & fluent builder
│   │   ├── dump_iso.rs               # DumpIsoUseCase & fluent builder
│   │   ├── dual_output_rip.rs        # DualOutputRipUseCase (single-pass StreamTee)
│   │   ├── drive_pool.rs             # DrivePool concurrent multi-drive coordinator
│   │   └── tests.rs                  # In-memory use-case unit tests (TestRipHarness)
│   │
│   └── infrastructure/               # INFRASTRUCTURE ADAPTERS (Implements domain ports)
│       ├── engines/                  # registry, fallback, native_cell_extractor, handbrake,
│       │                             # makemkv, makemkv_ffmpeg, binary_resolver, process
│       ├── ffmpeg/                   # builder, disc_formats, ivtc_detector, pipeline, prober,
│       │                             # process_runner, progress_parser, thumbnail, transcoder
│       ├── optical/                  # platform/{windows,unix,macos}, disc_analysis, ifo_parser,
│       │                             # iso_archiver, scsi_controller, benchmark, windows
│       ├── metadata/                 # omdb (TMDB/OMDb/IMDb), tvmaze, cache, rosetta_registry
│       ├── storage/                  # disk_guard, fs_util, hash (FNV-1a/SHA-256), boxset,
│       │                             # job_queue, json_history, nfo_writer, output_paths, temp
│       ├── pipeline/                 # stream_tee (128 KB synchronous dual-sink multiplexer)
│       ├── post_processors/          # pipeline + 8 processors (artwork, nfo, checksum, audit_log,
│       │                             # history_purge, script_hook, media_server, tray_eject)
│       ├── notifications/            # composite, mqtt, webhook, rich_webhooks, media_servers
│       ├── ocr/                      # tesseract, srt, clut_normalizer
│       └── system/                   # http, file_dialog, media_monitor, process, sync, win32
├── docs/                             # Technical & user documentation manuals (50 guides)
└── contrib/                          # Systemd service unit & Linux udev rules
```

---

## 2. Building & Running

### 2.1 Build Application Binaries
```bash
# Debug build (dvd-ripper binary with default cli + gui features)
cargo build

# Release build with LTO and symbol stripping
cargo build --release

# Headless CLI/API build without desktop GUI dependencies
cargo build --release --no-default-features --features "cli,api"

# Build standalone cross-platform installer binary
cargo build --release --bin dvd-ripper-installer
```

### 2.2 Run Automated Test Suite
The workspace contains **387 automated tests** (`343` library unit tests, `4` installer binary tests, `5` CLI integration tests, `15` LSP contract tests, and `20` doc-tests) that execute deterministically in seconds:

```bash
cargo test --all-features
```

To run a specific module's tests:
```bash
cargo test domain::heuristics
cargo test application::tests
cargo test infrastructure::ffmpeg
cargo test --test lsp_contract_tests
```

---

## 3. Extending Functionality (Clean Architecture Workflow)

### 3.1 Adding a New Domain Heuristic
1. Add the pure heuristic algorithm in `src/domain/heuristics/<heuristic_name>.rs`.
2. Do not introduce network, filesystem, or subprocess dependencies in domain heuristics.
3. Write thorough unit tests validating boundary conditions (e.g., edge runtimes, floating-point tolerances).
4. Re-export the heuristic in [`src/domain/heuristics/mod.rs`](../src/domain/heuristics/mod.rs).

### 3.2 Adding a New Port (DIP Interface)
1. Define the trait contract inside `src/domain/ports/<port_name>.rs`.
2. Ensure trait bounds include `Send + Sync`.
3. Keep interfaces narrow according to the Interface Segregation Principle (ISP).
4. Export the trait in [`src/domain/ports/mod.rs`](../src/domain/ports/mod.rs) and add a reusable in-memory test double to [`src/domain/ports/testing.rs`](../src/domain/ports/testing.rs).

### 3.3 Adding a New Infrastructure Adapter
1. Create a concrete implementation in `src/infrastructure/<subsystem>/<adapter_name>.rs`.
2. Implement the corresponding domain port trait.
3. Map platform-specific or I/O failures cleanly into `DvdError` / `anyhow::Error`.
4. Wire the concrete adapter into `AppContainer::build_production()` (and add a `.with_<port>()` override on `AppContainerBuilder`) in [`src/lib.rs`](../src/lib.rs).
5. Add a behavioral subtyping test in [`tests/lsp_contract_tests.rs`](../tests/lsp_contract_tests.rs).

### 3.4 Adding a New Application Use Case
1. Create `src/application/<use_case_name>.rs`.
2. Define a typed request struct (`struct MyUseCaseRequest`) and optional fluent builder.
3. Inject required port traits via `Arc<dyn MyPort>` and reuse `RipLifecycleExecutor` where appropriate.
4. Implement `pub fn execute(&self, request: &MyUseCaseRequest, observer: Option<&dyn ProgressObserver>, cancel_flag: Option<Arc<AtomicBool>>) -> Result<...>`.
5. Export it in [`src/application/mod.rs`](../src/application/mod.rs) and [`src/prelude.rs`](../src/prelude.rs), and add in-memory tests in [`src/application/tests.rs`](../src/application/tests.rs).

---

## 4. Writing In-Memory Mock Tests

Because high-level application use cases depend strictly on domain ports, you can test ripping, cancellation, disk-space guards, and history persistence without launching FFmpeg or attaching a physical optical drive.

### Example Mock Test

```rust
use std::sync::Arc;
use dvd_ripper::application::{RipSingleTitleRequest, RipSingleTitleUseCase};
use dvd_ripper::domain::ports::testing::{
    FixedDiskSpaceGuard, InMemoryHistoryRepository, MockTranscoder,
    RecordingNotifier, RecordingProgressObserver,
};

#[test]
fn test_rip_single_title_success() {
    let transcoder = Arc::new(MockTranscoder::with_sample_progress());
    let notifier = Arc::new(RecordingNotifier::new());
    let disk_guard = Arc::new(FixedDiskSpaceGuard::new(100));
    let history = Arc::new(InMemoryHistoryRepository::new());

    let use_case = RipSingleTitleUseCase::new(
        transcoder.clone(),
        notifier.clone(),
        disk_guard,
        history.clone(),
    );

    let observer = RecordingProgressObserver::new();
    let req = RipSingleTitleRequest::builder("D:\\", 1, "Films/Test/Test.mp4")
        .display_title("Test Movie")
        .expected_duration(7200.0)
        .min_free_gb(10)
        .build()
        .unwrap();

    let result = use_case.execute(&req, Some(&observer), None);
    assert!(result.is_ok());
    assert_eq!(transcoder.calls(), vec!["Test Movie".to_string()]);
    assert_eq!(history.records().len(), 1);
    assert_eq!(observer.progress_updates().len(), 2);
}
```

---

## 5. Coding Standards & Conventions

1. **SOLID Adherence**:
   - Keep structs focused on single responsibilities.
   - Use domain port traits for abstract contracts; never bind application use cases directly to low-level OS or subprocess APIs.
2. **Formatting, Lints & Rustdoc**:
   - Run `cargo fmt --check` before committing.
   - Run `cargo clippy --all-targets --all-features -- -D warnings` and address all warnings.
   - Run `cargo doc --no-deps --all-features` to verify zero rustdoc warnings.
3. **Documentation Integrity**:
   - Use portable repository-relative markdown links (e.g., `[lib.rs](../src/lib.rs)` or `[ARCHITECTURE.md](ARCHITECTURE.md)`) — never machine-local absolute file URIs.
   - Document public APIs with rustdoc comments (`///` for items, `//!` for module roots) and runnable doc-tests where feasible.

---

## 6. Automated Testing, Benchmarks & Coverage

The workspace maintains **387 passing automated tests** (`343` lib unit, `4` installer, `5` CLI integration, `15` LSP contract, `20` doc-tests) plus Criterion micro-benchmarks:

```bash
# Run full test suite (unit, integration, LSP contracts, and doc-tests)
cargo test --all-features

# Run unit tests only
cargo test --lib --all-features

# Run Criterion benchmarks
cargo bench

# Run code coverage analysis (requires cargo-llvm-cov)
cargo llvm-cov --summary-only
```

For complete testing architecture, mocking recipes (`TestRipHarness`, `TestTempDir`, in-process TCP responders), and benchmark details, see:
- **[Testing, Mocking & Coverage Architecture](TESTING_AND_COVERAGE.md)**
