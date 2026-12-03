# Migration Guide: Legacy Root Modules → Clean Architecture (`0.4.0+`)

Following the 8-phase DRY consolidation (`cb5f625`), all **9 deprecated legacy root facade modules** and `#![allow(deprecated)]` were removed from the crate root so `dvd-ripper` exposes a single, unambiguous Clean Architecture surface.

This guide maps every removed module, type, and CLI helper to its canonical location for Rust library consumers and contributors upgrading from `<= 0.4.0`.

---

## 1. Quick-Start: Prefer `dvd_ripper::prelude::*`

Most library integrations can replace root module imports with the curated prelude ([`../src/prelude.rs`](../src/prelude.rs)):

```rust
use dvd_ripper::prelude::*;
```

The prelude re-exports `AppContainer`, `AppContainerBuilder`, `AppInitializer`, all domain entities/errors/ports, all application use cases (`ProbeDiscUseCase`, `RipSingleTitleUseCase`, `RipTvBatchUseCase`, `DumpIsoUseCase`, `DualOutputRipUseCase`, `ExecuteRipPlanUseCase`, `DrivePool`), and the standard test doubles from `domain::ports::testing`.

---

## 2. Deleted Legacy Root Modules Mapping

| Removed Legacy Module (`<= 0.4.0`) | Canonical Replacement Module(s) |
|---|---|
| `dvd_ripper::dvd` (`src/dvd.rs`) | `dvd_ripper::infrastructure::optical::disc_analysis` (disc/Blu-ray/Audio CD detection, fingerprinting, protection inspection) and `dvd_ripper::infrastructure::optical::ifo_parser` (binary VMG/VTS IFO probing) |
| `dvd_ripper::ffmpeg` (`src/ffmpeg.rs`) | `dvd_ripper::infrastructure::ffmpeg::{builder, disc_formats, ivtc_detector, pipeline, prober, process_runner, progress_parser, thumbnail, transcoder}` and pure naming helpers in `dvd_ripper::domain::naming` |
| `dvd_ripper::history` (`src/history.rs`) | `dvd_ripper::infrastructure::storage::json_history` (`JsonHistoryRepository`, `load_history`, `record_rip_event`, `clear_history`) and `dvd_ripper::domain::entities::job::RipRecord` |
| `dvd_ripper::imdb` (`src/imdb.rs`) | `dvd_ripper::infrastructure::metadata::{omdb, tvmaze, cache, rosetta_registry}` and `dvd_ripper::domain::entities::media::{FilmMetadata, SearchCandidate, TvEpisodeMetadata}` |
| `dvd_ripper::iso` (`src/iso.rs`) | `dvd_ripper::infrastructure::optical::iso_archiver` (`SystemIsoArchiver`, `dump_dvd_to_iso`, `probe_iso_disc_size`, `RescueMap`) and `dvd_ripper::application::dump_iso::{DumpIsoRequest, DumpIsoUseCase}` |
| `dvd_ripper::mqtt` (`src/mqtt.rs`) | `dvd_ripper::infrastructure::notifications::mqtt` (`MqttNotifier`, `publish_mqtt_status`, `publish_ha_discovery`) |
| `dvd_ripper::ocr` (`src/ocr.rs`) | `dvd_ripper::infrastructure::ocr::{tesseract, srt, clut_normalizer}`, `dvd_ripper::domain::ports::ocr::OcrProcessor`, and `dvd_ripper::domain::ports::testing::MockOcrProcessor` |
| `dvd_ripper::queue` (`src/queue.rs`) | `dvd_ripper::infrastructure::storage::job_queue` (`FileJobQueueRepository`), `dvd_ripper::infrastructure::storage::boxset` (`FileBoxSetRepository`), and `dvd_ripper::domain::entities::job::{JobItem, BoxSetRecord}` |
| `dvd_ripper::utils` (`src/utils.rs`) | Split by responsibility: `dvd_ripper::domain::value_objects::sanitized_name` (`sanitize_filename`), `dvd_ripper::domain::naming` (`format_mm_ss`, path math), `dvd_ripper::infrastructure::storage::{fs_util, hash, disk_guard, output_paths, nfo_writer, temp}`, and `dvd_ripper::infrastructure::system::{http, process, sync, win32, file_dialog}` |

---

## 3. Renamed, Consolidated, and Removed Symbols

| Old Symbol / Pattern | New Canonical Symbol / Pattern | Notes |
|---|---|---|
| `cli::{TranscodeConfig, AudioSubtitleConfig, StorageConfig, IntegrationConfig, TvModeConfig}` | `cli::EncodingOptions` & `cli::EncodingOptionProvider` + `domain::entities::options::*` | 5 dead CLI structs removed; use `domain::defaults::*` for canonical default constants. |
| `api::ApplianceStatusInfo` (duplicate struct) | `pub use domain::entities::disc::DriveStatusInfo as ApplianceStatusInfo;` | Type alias preserved for backward compatibility; both names refer to the exact same struct. |
| `api::{ApiStatusEndpoint, ApiDrivesEndpoint, DriveDiagnosticProvider}` | `api::{HttpEndpoint, HttpRouter, MetricsExporter, PrometheusMetricsExporter, SseBroadcastEngine}` | Unused internal endpoint wrappers pruned; core OCP contract traits preserved. |
| `infrastructure::engines` ID `"native_ifo"` | Canonical ID `"native"` (aliases `"ifo"`, `"cell"`, `"native-ifo"`) | `TranscoderRegistry` resolves aliases from `EngineDescriptor::aliases` as single source of truth. |
| `ProgressEvent::Log("META_FAIL")` / `"BENCH_FAIL"` | `ProgressEvent::DetectionFailed(String)` / `ProgressEvent::BenchmarkFailed(String)` / `ProgressEvent::AutoCrfReady { crf, mean_ssim }` | Typed variants eliminate stringly-typed GUI sentinels. |
| `DualOutputRipUseCase::new(transcoder, disk_guard, history, notifier)` | `DualOutputRipUseCase::new(transcoder, notifier, disk_guard, history)` | Constructor argument order standardized across `RipSingleTitleUseCase`, `RipTvBatchUseCase`, and `DualOutputRipUseCase`. |
| Ad-hoc per-module test doubles (`DummyDrive`, `DummyEngine`, `InMemoryFingerprintRepo`, `InMemoryBoxSetRepo`, `MockInspector`, `MockPostProcessor`) | `domain::ports::testing::{VirtualOpticalDrive, MockTranscoder, InMemoryFingerprintRepository, InMemoryBoxSetRepository, MockDiscInspector, RecordingPostProcessor}` | All reusable mocks centralized in [`../src/domain/ports/testing.rs`](../src/domain/ports/testing.rs). |
| Non-cryptographic checksum placeholder | Pure-Rust FIPS 180-4 `Sha256` (`infrastructure::storage::hash::compute_file_sha256`) | `.sha256` sidecars now emit genuine NIST-verified SHA-256 digests (`<video>.<ext>.sha256`). |

---

## 4. Before & After Import Examples

### Before (`<= 0.4.0`)

```rust
use dvd_ripper::dvd::detect_optical_disc_format;
use dvd_ripper::ffmpeg::resolve_movie_output_path;
use dvd_ripper::history::load_history;
use dvd_ripper::utils::{ensure_path_contained, sanitize_filename};
```

### After (`0.4.0+`)

```rust
use dvd_ripper::domain::naming::resolve_movie_output_path;
use dvd_ripper::domain::value_objects::sanitize_filename;
use dvd_ripper::infrastructure::optical::detect_optical_disc_format;
use dvd_ripper::infrastructure::storage::{ensure_path_contained, load_history};
```

### Cross-Surface Rip Orchestration

CLI, Daemon, REST API, and Desktop GUI now share a single rip execution coordinator (`ExecuteRipPlanUseCase`) instead of duplicating 3-way ISO / TV-batch / single-title dispatch:

```rust
use std::sync::Arc;
use dvd_ripper::AppContainer;
use dvd_ripper::application::execute_rip_plan::{ExecuteRipPlanUseCase, RipPlanRequest};
use dvd_ripper::cli::Args;

let container = Arc::new(AppContainer::build_production("ffmpeg"));
let plan_uc = ExecuteRipPlanUseCase::new(container);
let request = RipPlanRequest {
    args: Args::default(),
    dvd_path: std::path::PathBuf::from("D:\\"),
    title_name: Some("The Matrix".to_string()),
    title_year: Some(1999),
    volume_label: None,
    expected_runtime_secs: Some(8160.0),
    poster_bytes: None,
    detected_episodes: Vec::new(),
    tv_batch_extension_override: None,
    run_post_processor: true,
    run_ocr_sidecar: true,
};
// let outcome = plan_uc.execute(&request, None, None)?;
```

---

## Related Documentation

- [Documentation Hub](README.md)
- [System Architecture](ARCHITECTURE.md)
- [Rust Library Developer Guide](LIBRARY_GUIDE.md)
- [Changelog](../CHANGELOG.md)
