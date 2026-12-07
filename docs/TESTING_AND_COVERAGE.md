# Testing, Benchmarking & Code Coverage Guide - `dvd-ripper`

`dvd-ripper` enforces automated testing across domain, application, infrastructure, and presentation layers. As of **v0.5.0**, the suite contains **477 passing automated tests** (`425` library unit tests, `4` installer binary tests, `25` integration/contract tests, and `23` doc-tests) plus **Criterion micro-benchmarks** in [`benches/benchmarks.rs`](../benches/benchmarks.rs), compiling cleanly under `cargo clippy --all-targets --all-features -- -D warnings`.

---

## 1. Test Suite Architecture

The test suite mirrors Clean Architecture boundaries so that domain and application tests run deterministically with zero external hardware or subprocess dependencies:

```mermaid
graph TD
    DomainTests["Pure Domain Unit Tests<br/>(Entities, Value Objects, Naming, Heuristics)"]
    AppTests["Application Use Case Tests<br/>(TestRipHarness: RipSingle, RipTvBatch, DumpIso, ExecuteRipPlan)"]
    EngineTests["Transcoder Engine Tests<br/>(Native IFO, HandBrake, MakeMKV, Registry, Fallback)"]
    InfraTests["Infrastructure Adapter Tests<br/>(FFmpeg, Optical, Storage/SHA-256, Post-Processors, MQTT, HTTP)"]
    PresentationTests["Presentation & Route Tests<br/>(REST API, SSE, GUI State, CLI Runner, Installer)"]
    IntegrationTests["Contract & Integration Tests<br/>(tests/lsp_contract_tests.rs, tests/cli_tests.rs, doc-tests)"]

    DomainTests -->|0ms external IO| FastExec["387 Automated Tests"]
    AppTests -->|In-memory Ports| FastExec
    EngineTests -->|Synthetic IFO / CLI Scaffolding| FastExec
    InfraTests -->|Ephemeral Sockets & TestTempDir| FastExec
    PresentationTests -->|Isolated ApplianceStateStore| FastExec
    IntegrationTests -->|LSP & Binary Verification| FastExec
```

### Verified Test Breakdown (`v0.5.0`)

| Test Target | Command | Count | Focus |
| :--- | :--- | :---: | :--- |
| Library Unit Tests | `cargo test --lib --all-features` | **425** | Domain entities/heuristics/naming, application use cases, engines, FFmpeg, optical IFO/ISO, storage/SHA-256, post-processors, REST API, daemon, GUI state/diagnostics/rendering |
| Installer Binary Tests | `cargo test --bin dvd-ripper-installer` | **4** | Cross-platform installer path resolution and behavior |
| API Integration Tests | `cargo test --test api_integration_tests` | **1** | End-to-end embedded HTTP server auth, security headers, CSRF, and route contracts |
| CLI Integration Tests | `cargo test --test cli_tests` | **5** | `--help`/`--version` for both binaries and graceful failure on nonexistent drives |
| Library API Tests | `cargo test --test library_api_tests` | **4** | Typed domain enums, `CancellationToken`, `prelude::*`, `VirtualOpticalDrive`, and `PipelineErrorPolicy` |
| LSP Contract Tests | `cargo test --test lsp_contract_tests` | **15** | Behavioral subtyping across `HistoryRepository`, `DiskSpaceGuard`, `TrayController`, `Transcoder`, `PostProcessor`, `OpticalDrive`, `IsoArchiver`, `HttpRouter`, `MetricsExporter`, `SseBroadcastEngine` |
| Rustdoc Doc-Tests | `cargo test --doc --all-features` | **23** | Verified compiling documentation examples across `lib.rs`, `prelude.rs`, use-case builders, `progress_parser.rs`, and `testing.rs` |
| **Total** | `cargo test --all-features` | **477** | Full workspace verification (~87% library line coverage) |

### Coverage Highlights by Module
- **`domain::heuristics::*`** (`cluster_detector`, `speedup`, `telecine`, `tv_detector`): **97% – 100%**
- **`domain::entities::*` & `domain::ports::*`**: **97% – 100%**
- **`infrastructure::ocr::clut_normalizer`** & **`infrastructure::engines::fallback`**: **100%**
- **`infrastructure::metadata::rosetta_registry`** & **`infrastructure::pipeline::stream_tee`**: **95%+**
- **`infrastructure::optical::ifo_parser`** & **`infrastructure::optical::scsi_controller`**: **90%+**
- **`infrastructure::engines::native_cell_extractor`** & **`infrastructure::ffmpeg::thumbnail`**: **85%+**

---

## 2. Running Tests

### 2.1 Full Test Suite
```bash
cargo test --all-features
```

### 2.2 Library Unit Tests Only
```bash
cargo test --lib --all-features
```

### 2.3 Running Specific Module Filters
```bash
# Domain heuristics & naming
cargo test --lib domain::heuristics
cargo test --lib domain::naming

# Application use cases (TestRipHarness)
cargo test --lib application::tests

# Optical IFO/ISO/drive analysis
cargo test --lib infrastructure::optical

# FFmpeg command builder, prober & zero-alloc progress parser
cargo test --lib infrastructure::ffmpeg

# REST API, auth & SSE routing
cargo test --lib api::tests
```

### 2.4 Binary, Contract & Documentation Tests
```bash
# Installer binary unit tests (4 tests)
cargo test --bin dvd-ripper-installer

# CLI binary integration tests (5 tests)
cargo test --test cli_tests

# Liskov Substitution Principle (LSP) contract tests (15 tests)
cargo test --test lsp_contract_tests

# Rustdoc examples (20 doc-tests)
cargo test --doc --all-features
```

---

## 3. Criterion Micro-Benchmarks

Performance-critical hot paths are tracked with [Criterion](https://github.com/bheisler/criterion.rs) in [`benches/benchmarks.rs`](../benches/benchmarks.rs):

| Benchmark Group | Benchmark Name | What It Measures |
| :--- | :--- | :--- |
| `ffmpeg_progress_parser` | `parse_ffmpeg_progress_line_str` | Allocating `String`-backed `FfmpegProgressMetrics` stderr parser |
| `ffmpeg_progress_parser` | `parse_ffmpeg_progress_bytes_zero_alloc` | Zero-allocation byte-slice `ProgressSlice<'a>` parser |
| *(top-level)* | `copy_sectors_with_progress_4mb` | 4 MiB sector-copy loop throughput in `iso_archiver::copy_sectors_with_progress` |
| `heuristics` | `cluster_detector_theatrical_ranking` | 100-title decoy-disc theatrical ranking (`rank_best_title_from_slice`) |
| `heuristics` | `tv_detector_episode_detection` | 100-title TV episode clustering (`detect_tv_episodes_from_titles`) |

Run benchmarks locally with:

```bash
# Run all Criterion benchmarks
cargo bench

# Run a single benchmark group
cargo bench ffmpeg_progress_parser
```

---

## 4. Measuring Code Coverage with `cargo-llvm-cov`

`dvd-ripper` supports LLVM source-based code coverage via `cargo-llvm-cov`:

```bash
# Prerequisites
cargo install cargo-llvm-cov
rustup component add llvm-tools-preview

# Console coverage summary
cargo llvm-cov --all-features --summary-only

# Interactive HTML coverage report (opens target/llvm-cov/html/index.html)
cargo llvm-cov --all-features --html --open
```

---

## 5. Key Mocking, Harness & Concurrency Guidelines

When developing new features or tests for `dvd-ripper`, follow these established patterns:

### 5.1 Application Use-Case Harness (`TestRipHarness`)
In [`src/application/tests.rs`](../src/application/tests.rs), `TestRipHarness` bundles `MockTranscoder`, `RecordingNotifier`, `FixedDiskSpaceGuard`, and `InMemoryHistoryRepository` with builder helpers (`.with_transcoder(...)`, `.with_available_gb(...)`) and factory methods (`.single_title()`, `.tv_batch()`, `.dump_iso()`) to eliminate boilerplate across use-case tests:

```rust
let h = TestRipHarness::new()
    .with_transcoder(MockTranscoder::with_sample_progress())
    .with_available_gb(100);
let use_case = h.single_title();
```

### 5.2 Concurrent-Safe Temporary Files (`TestTempDir` & `TestTempDir::file`)
Use [`TestTempDir`](../src/domain/ports/testing.rs#L449-L487) for all filesystem tests. It combines the process ID with a global atomic sequence counter so concurrent test threads never collide, provides `dir.file("child.mkv")` for concise child paths, and removes the entire tree automatically on `Drop`:

```rust
use dvd_ripper::domain::ports::testing::TestTempDir;

let dir = TestTempDir::new("checksum_test");
let media_file = dir.file("movie.mkv");
std::fs::write(&media_file, b"sample media bytes").unwrap();
// Automatically cleaned up when `dir` goes out of scope.
```

### 5.3 Fast In-Process HTTP Responders
External HTTP tests (Plex, Jellyfin, Emby, Webhooks) must never point at closed static ports (e.g. `127.0.0.1:9999`) that wait for TCP connection timeouts. Bind an ephemeral in-process `TcpListener`:

```rust
let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
let port = listener.local_addr().unwrap().port();
let server = std::thread::spawn(move || {
    if let Ok((mut stream, _)) = listener.accept() {
        use std::io::Write;
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
    }
});
```

### 5.4 Non-Blocking Script Fixtures on Windows
Never invoke `"powershell"` without a script file in unit tests, as it opens an interactive REPL that hangs test runners. Write a temporary `.bat` script inside `TestTempDir` with `@exit 0`:

```rust
let script_file = dir.file("test_hook.bat");
std::fs::write(&script_file, b"@exit 0\r\n").unwrap();
```

### 5.5 Avoiding Optical Drive Polling Delays
Probing non-existent drive letters with real `ffmpeg` can trigger Windows optical bus polling timeouts. Configure invalid binary names (e.g., `"nonexistent_ffmpeg"`) or inject `MockStreamProber` / `VirtualOpticalDrive` so failure paths execute instantaneously.

### 5.6 State Isolation via `ApplianceStateStore`
API and daemon tests instantiate isolated state via `ApplianceStateStore::new()` instead of mutating process-global state, allowing 100% parallel execution with no cross-test interference:

```rust
let store = ApplianceStateStore::new();
*store.api_key.lock().unwrap() = Some("secret".to_string());
```

### 5.7 Hardware Independence via `VirtualOpticalDrive`
Unit tests must never trigger physical tray ejection or raw optical I/O on the developer machine. Route optical drive interactions through [`VirtualOpticalDrive`](../src/domain/ports/testing.rs#L341-L440):

```rust
use dvd_ripper::prelude::*;

let drive = VirtualOpticalDrive::new("D:\\")
    .with_label("ALIENS")
    .with_titles(vec![DvdTitleInfo {
        title_num: 1,
        duration_secs: 8200.0,
    }]);
```
