# Rust Library Crate Developer Guide - `dvd-ripper`

`dvd-ripper` (`v0.4.0`, Rust Edition 2024) is designed as a modular Rust library adhering to **Clean Architecture** and **SOLID Principles**. It allows external Rust applications, background services, and automated media pipelines to inspect optical media, execute transcoding engines, query metadata, and orchestrate batch ripping workflows programmatically.

---

## 1. Adding `dvd-ripper` as a Dependency

Add `dvd-ripper` to your `Cargo.toml`:

```toml
[dependencies]
# Headless library & CLI/API usage without desktop GUI crates (recommended for servers)
dvd-ripper = { version = "0.4.0", default-features = false, features = ["cli", "api"] }

# Minimal headless library (omits eframe/image/rfd desktop GUI dependencies)
# dvd-ripper = { version = "0.4.0", default-features = false, features = ["core"] }

# Full desktop distribution including the native immediate-mode GUI
# dvd-ripper = { version = "0.4.0", features = ["full"] }
```

### Cargo Feature Flags

In [`Cargo.toml`](../Cargo.toml), only the `gui` feature gates optional third-party crates (`eframe`, `image`, `rfd`). The `core`, `cli`, and `api` features act as logical marker flags (`[]`), and `full` is a convenience bundle:

| Feature | Definition in `Cargo.toml` | Description | Default |
| :--- | :--- | :--- | :---: |
| `cli` | `[]` | Logical feature marker for CLI parsing (`clap`) and CLI runner utilities. | **Yes** (in `default`) |
| `gui` | `["dep:eframe", "dep:image", "dep:rfd"]` | Compiles `dvd_ripper::gui` and pulls in the native desktop GUI crates (`eframe`, `image`, `rfd`). | **Yes** (in `default`) |
| `core` | `[]` | Logical marker for headless library builds when paired with `default-features = false`. | No |
| `api` | `[]` | Logical marker for the embedded zero-dep HTTP REST API, SSE stream (`/api/events`), and Prometheus `/metrics` module. | No |
| `full` | `["cli", "gui", "api"]` | Convenience bundle enabling all features. | No |

---

## 2. The Library Prelude

The [`prelude`](../src/prelude.rs) module re-exports commonly used domain entities, port traits, heuristics, application use cases, infrastructure adapters, and reusable in-memory test doubles:

```rust
use dvd_ripper::prelude::*;
```

### Exported Types Overview

- **Domain Entities**: `BoxSetRecord`, `Chapter`, `DiscCopyProtectionReport`, `DiscInfo`, `DiscOptions`, `DriveBenchmarkReport`, `DriveStatusInfo`, `DvdError`, `DvdSource`, `DvdTitleInfo`, `FilmMetadata`, `JobItem`, `JobStatus`, `MediaType`, `ProgressEvent`, `RipProgress`, `RipRecord`, `SearchCandidate`, `TvEpisodeInfo`, `TvEpisodeMetadata`.
- **Domain Ports**: `Transcoder`, `ProgressObserver`, `TranscodeJob`, `TranscodeOptions`, `OpticalDrive`, `DriveIdentity`, `TitleProber`, `ProtectionInspector`, `TrayOperator`, `DriveDetector`, `DiscInspector`, `TrayController`, `MetadataProvider`, `TvSeriesMetadataProvider`, `HistoryRepository`, `DiskSpaceGuard`, `Notifier`, `NotificationEvent`, `PostProcessor`, `PostProcessContext`, `OcrProcessor`, `AcousticSupervisor`, `DriveBenchmarkService`, `StreamProber`, `ThumbnailExtractor`, `FileDialogService`, `RosettaStoneRegistry`.
- **Application Use Cases**: `ProbeDiscUseCase`, `RipSingleTitleUseCase`, `RipTvBatchUseCase`, `DumpIsoUseCase`, `DualOutputRipUseCase`, `DrivePool` (plus `ExecuteRipPlanUseCase` in `dvd_ripper::application`).
- **Infrastructure Adapters**: `FfmpegTranscoder`, `FfmpegMediaProber`, `NativeIfoTranscoder`, `HandBrakeTranscoder`, `MakeMkvTranscoder`, `MakeMkvFfmpegTranscoder`, `AutoFallbackTranscoder`, `PhysicalOpticalDrive`, `PostProcessingPipeline`, `JsonHistoryRepository`, `SystemDiskSpaceGuard`, `TempResource`.
- **Composition Root**: `AppContainer`, `AppContainerBuilder`, `AppInitializer`, `PathResolver`, `DefaultPathResolver`.
- **Test Doubles**: `VirtualOpticalDrive`, `InMemoryHistoryRepository`, `RecordingNotifier`, `FixedDiskSpaceGuard`, `RecordingProgressObserver`.

---

## 3. The Composition Root (`AppContainer`)

`AppContainer` (defined in [`src/lib.rs`](../src/lib.rs)) is the dependency injection composition root. It wires concrete infrastructure adapters to abstract domain ports and exposes factory methods for application use cases.

### 3.1 Quick Start: Production Container

```rust,no_run
use dvd_ripper::prelude::*;

fn main() -> anyhow::Result<()> {
    // Builds production container wired to the specified FFmpeg binary
    let container = AppContainer::build_production("ffmpeg");

    // Retrieve configured use-case instances
    let _probe_uc = container.probe_disc_use_case();
    let _rip_uc = container.rip_single_title_use_case();
    let _tv_uc = container.rip_tv_batch_use_case();
    let _iso_uc = container.dump_iso_use_case();
    let _dual_uc = container.dual_output_rip_use_case();

    Ok(())
}
```

### 3.2 Fluent Builder Configuration

Use `AppContainer::builder(ffmpeg_bin)` to override individual domain ports while inheriting production defaults for all other ports:

```rust,no_run
use dvd_ripper::prelude::*;
use std::sync::Arc;

fn main() -> anyhow::Result<()> {
    let container = AppContainer::builder("/usr/local/bin/ffmpeg")
        .with_disk_guard(Arc::new(FixedDiskSpaceGuard::new(50)))
        .with_history_repo(Arc::new(InMemoryHistoryRepository::new()))
        .with_notifier(Arc::new(RecordingNotifier::new()))
        .build();

    let _probe_uc = container.probe_disc_use_case();
    Ok(())
}
```

---

## 4. Programmatic Use Case Invocations

### 4.1 Probing Optical Discs (`ProbeDiscUseCase`)

Inspect optical disc volume labels, copy protection structures, title durations, and online metadata:

```rust,no_run
use dvd_ripper::prelude::*;

fn main() -> anyhow::Result<()> {
    let container = AppContainer::build_production("ffmpeg");
    let probe_uc = container.probe_disc_use_case();

    // Wrap physical drive (Windows "D:\" or Linux "/dev/sr0") with FFmpeg binary path
    let drive = PhysicalOpticalDrive::new("D:\\", "ffmpeg");

    let probe_result = probe_uc.execute(&drive)?;
    println!("Volume Label: {:?}", probe_result.disc_info.volume_label);
    println!("Primary Title: #{}", probe_result.primary_title_num);
    println!("Total Titles: {}", probe_result.disc_info.titles.len());

    Ok(())
}
```

### 4.2 Single Title Ripping (`RipSingleTitleUseCase`)

Execute single movie or documentary title extraction with optional `ProgressObserver` and `Arc<AtomicBool>` cancellation token:

```rust,no_run
use dvd_ripper::prelude::*;

fn main() -> anyhow::Result<()> {
    let container = AppContainer::build_production("ffmpeg");
    let rip_uc = container.rip_single_title_use_case();

    let request = RipSingleTitleRequest::builder(
        "D:\\",
        1,
        "C:\\Media\\DVD Rips\\Inception (2010)\\Inception (2010).mkv",
    )
    .display_title("Inception (2010)")
    .expected_duration(8880.0)
    .min_free_gb(10)
    .build()?;

    rip_uc.execute(&request, None, None)?;
    println!("Rip completed to: {}", request.output_path.display());
    Ok(())
}
```

### 4.3 Multi-Episode TV Series Batch Ripping (`RipTvBatchUseCase`)

Extract multiple TV episodes with optional TVMaze episode title lookup and cumulative box-set tracking:

```rust,no_run
use dvd_ripper::prelude::*;

fn main() -> anyhow::Result<()> {
    let container = AppContainer::build_production("ffmpeg");
    let batch_uc = container.rip_tv_batch_use_case();

    let episodes = vec![
        TvEpisodeInfo {
            title_num: 1,
            episode_num: 1,
            duration_secs: 3480.0,
            formatted_name: "Breaking Bad - S01E01".to_string(),
        },
        TvEpisodeInfo {
            title_num: 2,
            episode_num: 2,
            duration_secs: 2880.0,
            formatted_name: "Breaking Bad - S01E02".to_string(),
        },
    ];

    let request = RipTvBatchRequest::builder("D:\\", "Breaking Bad", "C:\\Media\\TV")
        .season(1)
        .start_episode(1)
        .episodes(episodes)
        .file_extension("mkv")
        .lookup_episode_titles(true)
        .track_boxset(true)
        .min_free_gb(20)
        .build()?;

    let completed = batch_uc.execute(&request, None, None)?;
    println!("Extracted {} TV episodes.", completed);
    Ok(())
}
```

### 4.4 Bit-Exact Archival ISO Dumping (`DumpIsoUseCase`)

Create 1:1 sector-by-sector archival ISO images and receive the total bytes written:

```rust,no_run
use dvd_ripper::prelude::*;

fn main() -> anyhow::Result<()> {
    let container = AppContainer::build_production("ffmpeg");
    let iso_uc = container.dump_iso_use_case();

    let request = DumpIsoRequest::builder("D:\\", "C:\\Backups\\Disc.iso")
        .volume_label("MY_ARCHIVE_DISC")
        .min_free_gb(10)
        .build()?;

    let bytes_written = iso_uc.execute(&request, None, None)?;
    println!("ISO created successfully ({} bytes).", bytes_written);
    Ok(())
}
```

### 4.5 Unified Cross-Surface Orchestration (`ExecuteRipPlanUseCase`)

To run the full production pipeline — disk-space fallback checking, automatic ISO / TV batch / Movie 3-way dispatch, output path sanitization/containment, optional OCR sidecar generation, and the 8-stage `PostProcessingPipeline` — use [`ExecuteRipPlanUseCase`](../src/application/execute_rip_plan.rs):

```rust,no_run
use dvd_ripper::application::{ExecuteRipPlanUseCase, RipPlanRequest};
use dvd_ripper::cli::Args;
use dvd_ripper::prelude::*;
use std::path::PathBuf;
use std::sync::Arc;

fn main() -> anyhow::Result<()> {
    let mut args = Args::default();
    args.out_dir = "C:\\Media\\DVD Rips".to_string();
    args.mkv = true;
    args.checksum = true;

    let container = Arc::new(AppContainer::build_from_args(&args));
    let orchestrator = ExecuteRipPlanUseCase::new(container);

    let plan = RipPlanRequest {
        args,
        dvd_path: PathBuf::from("D:\\"),
        title_name: Some("Inception".to_string()),
        title_year: Some(2010),
        volume_label: Some("INCEPTION".to_string()),
        expected_runtime_secs: Some(8880.0),
        poster_bytes: None,
        detected_episodes: Vec::new(),
        tv_batch_extension_override: None,
        run_post_processor: true,
        run_ocr_sidecar: true,
    };

    let outcome = orchestrator.execute(&plan, None, None)?;
    println!("Last output file: {:?}", outcome.last_output_file);
    Ok(())
}
```

### 4.6 Single-Pass Dual-Output Extraction (`DualOutputRipUseCase`)

For simultaneous archival + compressed output via [`DualOutputRipUseCase`](../src/application/dual_output_rip.rs):

```rust,no_run
use dvd_ripper::prelude::*;
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let container = AppContainer::build_production("ffmpeg");
    let dual_uc = container.dual_output_rip_use_case();

    let request = DualOutputRipRequest {
        source_dvd: PathBuf::from("C:\\Backups\\Movie.iso"),
        title_number: 1,
        remux_output_path: PathBuf::from("C:\\Archive\\Movie_Master.mkv"),
        transcode_output_path: PathBuf::from("C:\\Stream\\Movie_Stream.mp4"),
        display_title: "Movie (2024)".to_string(),
        expected_duration_secs: Some(7200.0),
        metadata: None,
        transcode_options: TranscodeOptions::default(),
        min_free_gb: 20,
    };

    dual_uc.execute(&request, None, None)?;
    Ok(())
}
```

---

## 5. Optical Source Abstraction (`DvdSource`)

The `DvdSource` enum normalizes optical sources across operating systems:

```rust
use dvd_ripper::prelude::*;
use std::path::PathBuf;

// Windows Drive Letter
let src1 = DvdSource::parse("D:");
assert_eq!(src1, DvdSource::DriveLetter('D'));

// Linux Device Path
let src2 = DvdSource::parse("/dev/sr0");
assert_eq!(src2, DvdSource::Device(PathBuf::from("/dev/sr0")));

// Archival Disc Image
let src3 = DvdSource::parse("C:\\Movies\\backup.iso");
assert_eq!(src3, DvdSource::IsoImage(PathBuf::from("C:\\Movies\\backup.iso")));
```

---

## 6. Testing Downstream Applications with Test Doubles

`dvd-ripper` ships thread-safe in-memory test doubles in [`src/domain/ports/testing.rs`](../src/domain/ports/testing.rs) (re-exported in `prelude`) so downstream crates can test ripping workflows in CI without physical optical drives, filesystems, or FFmpeg binaries:

```rust
use dvd_ripper::prelude::*;
use std::path::Path;

#[test]
fn test_my_service_with_virtual_drive() {
    // 1. Setup Virtual Optical Drive
    let drive = VirtualOpticalDrive::new("D:\\")
        .with_label("THE_MATRIX")
        .with_fingerprint("matrix_fp_1999")
        .with_titles(vec![
            DvdTitleInfo {
                title_num: 1,
                duration_secs: 8160.0, // 2h 16m
            },
            DvdTitleInfo {
                title_num: 2,
                duration_secs: 300.0, // Trailer
            },
        ]);

    assert_eq!(drive.get_path(), Path::new("D:\\"));
    assert_eq!(drive.read_volume_label(), Some("THE_MATRIX".to_string()));
    assert_eq!(drive.probe_titles().len(), 2);

    // 2. Setup In-Memory History Ledger
    let history = InMemoryHistoryRepository::new();
    let record = RipRecord::new("The Matrix", "Movie", "C:\\out.mkv", "Success");
    history.append_record(&record, None).unwrap();
    assert_eq!(history.load_history(None).len(), 1);

    // 3. Setup Recording Notifier
    let notifier = RecordingNotifier::new();
    notifier
        .send(&NotificationEvent::RipSuccess {
            title: "The Matrix",
            output_file: "out.mkv",
            duration_secs: 420.0,
        })
        .unwrap();
    assert_eq!(notifier.events().len(), 1);
}
```

---

## 7. Error Handling

All use cases return `anyhow::Result<T>`. Strongly typed domain failures can be inspected by downcasting to [`DvdError`](../src/domain/entities/error.rs):

```rust,no_run
use dvd_ripper::prelude::*;

fn handle_rip_result(result: anyhow::Result<()>) {
    match result {
        Ok(()) => println!("Rip succeeded."),
        Err(err) => {
            if let Some(dvd_err) = err.downcast_ref::<DvdError>() {
                match dvd_err {
                    DvdError::InsufficientDiskSpace { required_gb, available_gb, path } => {
                        eprintln!("Need {} GB in {}, only {:.2} GB free.", required_gb, path, available_gb);
                    }
                    DvdError::Cancelled => eprintln!("Rip cancelled by user."),
                    other => eprintln!("Domain error: {}", other),
                }
            } else {
                eprintln!("Operation failed: {:#}", err);
            }
        }
    }
}
```

For the complete 8-variant `DvdError` reference and circuit-breaker semantics, see [Domain Errors, Circuit Breakers & Fault Tolerance](ERROR_HANDLING_AND_DOMAIN_ERRORS.md).
