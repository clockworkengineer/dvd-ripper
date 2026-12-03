# Single-Pass Dual-Output Engine (`StreamTee`) Guide - `dvd-ripper`

`dvd-ripper` provides a **Single-Pass Dual-Output Stream Tee** ([`src/infrastructure/pipeline/stream_tee.rs`](../src/infrastructure/pipeline/stream_tee.rs)) and application use case ([`src/application/dual_output_rip.rs`](../src/application/dual_output_rip.rs)) for writing two output targets from a single read pass over a file-backed source stream.

---

## 1. The Double-Read Problem

In traditional workflows where users want both a lossless archival copy and a compressed streaming copy, reading an optical disc twice doubles laser wear, spindle time, and wall-clock duration:

```mermaid
flowchart LR
    subgraph Conventional ["Conventional Workflow (2 Separate Reads)"]
        D1[Source Media] -->|Read 1| A1[Archival Copy]
        D1 -->|Read 2| A2[Streaming Copy]
    end
```

---

## 2. Synchronous `tee_stream` Architecture

[`tee_stream`](../src/infrastructure/pipeline/stream_tee.rs) replicates bytes from any `R: Read` source to two `W1: Write`, `W2: Write` sinks synchronously in a single tight loop:

```mermaid
flowchart LR
    Src["Source Reader (R: Read)"] -->|"128 KiB chunks (64 × 2048 B)"| Tee["tee_stream()"]
    Tee -->|"write_all(chunk)"| Sink1["Sink 1: remux_output_path"]
    Tee -->|"write_all(chunk)"| Sink2["Sink 2: transcode_output_path"]
```

### Actual Implementation Details
- **Chunk Size (`OPTICAL_TEE_CHUNK_SIZE`)**: `64 * 2048` bytes = **128 KiB**, aligned to standard 2048-byte optical sector boundaries.
- **Synchronous Execution (No Async Ring Buffer)**: Allocates a single 128 KiB `Vec<u8>` buffer on the calling thread, reads a chunk, writes it synchronously via `sink1.write_all(chunk)` followed by `sink2.write_all(chunk)`, and flushes both sinks at EOF. There is no background thread, lock-free ring buffer, or async channel overhead.
- **Cooperative Cancellation**: Checks `cancel_flag.load(Ordering::SeqCst)` before every `read()`, immediately returning `DvdError::Cancelled` when set.
- **Interrupted Read Handling**: Automatically retries `std::io::ErrorKind::Interrupted` (`EINTR`) without aborting.
- **Return Value**: Returns `Result<(u64, u64)>` containing `(total_bytes_sink1, total_bytes_sink2)`.

---

## 3. Application Use Case (`DualOutputRipUseCase`)

[`DualOutputRipUseCase`](../src/application/dual_output_rip.rs) wraps dual-output execution inside `RipLifecycleExecutor` (`media_type: "Dual-Output (Remux + Transcode)"`):

1. **Dual Disk-Space Pre-Check**: Checks `min_free_gb` against both `request.transcode_output_path` and `request.remux_output_path` (`extra_space_check_paths`).
2. **Parent Directory Creation**: Calls `ensure_parent_dir` for both `remux_output_path` and `transcode_output_path`.
3. **Source-Dependent Execution Branch**:
   - **File-backed source (`request.source_dvd.is_file()`)** — e.g., an `.iso`, `.vob`, or pre-extracted stream file: Opens `request.source_dvd`, creates both `request.remux_output_path` and `request.transcode_output_path`, and replicates the byte stream in one pass via `tee_stream`.
   - **Directory / Optical Drive source (`!request.source_dvd.is_file()`)**: Falls back to running `self.transcoder.transcode(&job, observer, cancel_flag)` targeting `request.transcode_output_path`.
4. **Unified Lifecycle**: Records the completed/failed job in `HistoryRepository`, writes an NFO sidecar if `request.metadata` is provided, and dispatches `Notifier` events.

### Request Struct (`DualOutputRipRequest`)
```rust
pub struct DualOutputRipRequest {
    pub source_dvd: PathBuf,
    pub title_number: u32,
    pub remux_output_path: PathBuf,
    pub transcode_output_path: PathBuf,
    pub display_title: String,
    pub expected_duration_secs: Option<f64>,
    pub metadata: Option<FilmMetadata>,
    pub transcode_options: TranscodeOptions,
    pub min_free_gb: u64,
}
```

---

## 4. Programmatic Library Usage & Current CLI/GUI Status

### Programmatic Usage (Library API)
`DualOutputRipUseCase` is wired on [`AppContainer::dual_output_rip_use_case()`](../src/lib.rs) for Rust library callers:

```rust
use std::path::PathBuf;
use dvd_ripper::application::dual_output_rip::DualOutputRipRequest;
use dvd_ripper::domain::ports::TranscodeOptions;
use dvd_ripper::AppContainer;

fn run_dual_output() -> anyhow::Result<()> {
    let container = AppContainer::builder("ffmpeg").build();
    let use_case = container.dual_output_rip_use_case();

    let request = DualOutputRipRequest {
        source_dvd: PathBuf::from("movie_source.iso"),
        title_number: 1,
        remux_output_path: PathBuf::from("out/The Matrix (1999) - Archival Master.iso"),
        transcode_output_path: PathBuf::from("out/The Matrix (1999) - Copy.iso"),
        display_title: "The Matrix (1999)".to_string(),
        expected_duration_secs: Some(8160.0),
        metadata: None,
        transcode_options: TranscodeOptions::default(),
        min_free_gb: 10,
    };

    use_case.execute(&request, None, None)
}
```

### CLI & Configuration Flag Status
- **CLI Flag**: `--dual-output` is defined in [`src/cli.rs`](../src/cli.rs) (invoked with positional `[INPUT]`, e.g., `dvd-ripper --cli D:\ --dual-output --out-dir "C:\Media" --codec hevc`).
- **TOML Config**: `dual_output = true` is supported in `dvd-ripper.toml` ([`src/config.rs`](../src/config.rs)) and merged into `Args`.
- **Current Wiring Note**: While `Args.dual_output` and `AppConfig.dual_output` are parsed and `AppContainer::dual_output_rip_use_case()` is available programmatically, the standard CLI runner and Desktop GUI currently execute `RipSingleTitleUseCase` / `ExecuteRipPlanUseCase` rather than automatically routing to `DualOutputRipUseCase`. There is no Dual-Output checkbox in the Desktop GUI.
