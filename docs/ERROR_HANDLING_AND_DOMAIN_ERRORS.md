# Domain Errors, Circuit Breakers & Fault Tolerance - `dvd-ripper`

`dvd-ripper` treats optical media handling as inherently unreliable. Physical discs may suffer from severe surface scratches, corrupt file structures, aggressive anti-copy bad-sector traps (Sony ARccOS, Macrovision RipGuard), or abrupt hardware disconnection.

This document details the typed domain error architecture, circuit-breaker patterns, and cooperative fault-tolerance strategies implemented in `dvd-ripper`.

---

## 1. Domain Error Taxonomy: `DvdError`

Core domain failures are modeled by the **12-variant** `#[non_exhaustive]` [`DvdError`](../src/domain/entities/error.rs#L25-L69) enumeration (`#[derive(Debug, Clone, PartialEq)]`, implementing `fmt::Display`, `std::error::Error`, and `From<std::io::Error>`) paired with the convenience alias `DvdResult<T>`:

```mermaid
classDiagram
    class DvdError {
        <<enumeration>>
        DriveNotFound(String)
        NoDiscDetected(String)
        InsufficientDiskSpace(required_gb: u64, available_gb: f64, path: String)
        CopyProtectionTrap(title: u32, message: String)
        TranscodeFailed(String)
        MetadataNotFound(String)
        UnsupportedCapability(String)
        Io(String)
        Config(String)
        SecurityViolation(String)
        Subprocess(program: String, message: String)
        Cancelled
        +is_cancelled(err, cancel_flag) bool
    }
```

### Error Variants & Diagnostics

| Variant | Formatted Message Pattern | Typical Cause | Recovery Strategy |
| :--- | :--- | :--- | :--- |
| **`DriveNotFound(String)`** | `Optical drive not found: <path>` | Drive letter (e.g. `Z:\`) or device path (`/dev/sr0`) does not exist or was disconnected. | Re-scan drives via `DriveDetector`, refresh UI/API drive list, or prompt user to reconnect drive. |
| **`NoDiscDetected(String)`** | `No optical disc media detected in drive '<path>'` | Drive is present, but tray is empty or media is unreadable. | Wait for disc insertion in daemon watcher or prompt user to insert media. |
| **`InsufficientDiskSpace { required_gb, available_gb, path }`** | `Disk Space Safeguard: Only <available> GB available in '<path>', but minimum threshold is <required> GB` | Target partition free capacity falls below `min_free_gb`. | Checked before extraction begins; `ExecuteRipPlanUseCase` automatically tries `--fallback-out-dir` when configured. |
| **`CopyProtectionTrap { title, message }`** | `Copy protection trap or bad sectors on Title #<title>: <message>` | CSS/ARccOS/RipGuard structural obfuscation or unreadable disc sectors on a title. | `AutoFallbackTranscoder` promotes extraction to the next engine (e.g., `NativeIfoTranscoder` → `HandBrakeTranscoder` → `MakeMkvTranscoder`). |
| **`TranscodeFailed(String)`** | `Transcoding failure: <msg>` | Underlying encoder or demuxer process exited abnormally. | Capture stderr diagnostics via `ProgressObserver` and advance fallback cascade in `auto` mode. |
| **`MetadataNotFound(String)`** | `Metadata not found for query: <query>` | TMDB/OMDb/IMDb lookup returned no matching candidate. | Fall back to cleaned optical volume label or manual user selection; cache offline sentinel where appropriate. |
| **`UnsupportedCapability(String)`** | `Unsupported capability: <msg>` | Requested operation (such as chapter-range extraction on `makemkv` / `makemkv+ffmpeg`) is not supported by the selected engine (LSP contract). | Switch to a chapter-capable engine (`ffmpeg`, `native`, `handbrake`) or rip the full title. |
| **`Io(String)`** | `I/O error: <msg>` | Local filesystem or OS I/O error (also converted automatically via `From<std::io::Error>`). | Verify destination permissions, path availability, and storage health. |
| **`Config(String)`** | `Configuration error: <msg>` | Invalid TOML config, CLI option, or out-of-range parameter. | Correct config/CLI value or run `↺ Reset to Factory Defaults` in GUI Settings. |
| **`SecurityViolation(String)`** | `Security safeguard violation: <msg>` | Path traversal, SSRF/DNS rebinding, URI protocol injection, or auth failure triggered. | Inspect security log and verify input paths/URLs against [Security Hardening & Threat Model](SECURITY_HARDENING_AND_THREAT_MODEL.md). |
| **`Subprocess { program, message }`** | `Subprocess '<program>' failed: <message>` | External binary (`ffmpeg`, `HandBrakeCLI`, `makemkvcon`, `tesseract`) failed to spawn, timed out, or exited non-zero. | Verify binary path in `⚙️ Settings` / `PATH` and inspect Console Logs. |
| **`Cancelled`** | `Ripping process cancelled by user` | User or REST API triggered cooperative cancellation (`Arc<AtomicBool>` / `CancellationToken`). | Immediately abort fallback cascades, terminate subprocesses, clean temporary artifacts, and record `"Cancelled"` in history. |

### Canonical Cancellation Detection (`DvdError::is_cancelled`)
Defined in [`src/domain/entities/error.rs`](../src/domain/entities/error.rs#L63-L74), `DvdError::is_cancelled(err, cancel_flag)` provides a single source of truth shared across `RipLifecycleExecutor`, `RipTvBatchUseCase`, and `AutoFallbackTranscoder`. It returns `true` when any of the following hold:
1. The cooperative `cancel_flag` (`Option<&Arc<AtomicBool>>`) is set.
2. Any error in `err.chain()` downcasts to `DvdError::Cancelled`.
3. The formatted error message contains `"cancel"` (case-insensitive).

This guarantees that user cancellations never trigger spurious engine fallback retries or false `"Failed"` alerts.

---

## 2. Optical Circuit Breakers (`NativeIfoTranscoder`)

To prevent optical drive laser overheating, mechanical thrashing, and long OS bus timeouts when reading damaged or intentionally corrupted sectors, [`native_cell_extractor.rs`](../src/infrastructure/engines/native_cell_extractor.rs#L315-L382) implements a two-tier circuit breaker:

```mermaid
flowchart TD
    ReadBlock["Read 64 KiB Block (32 Sectors)"] --> Test{"Block Read OK?"}
    Test -- "Yes" --> WriteBlock["Write Block & Reset Damaged Counter"]
    WriteBlock --> NextBlock["Advance to Next Block"]
    Test -- "No" --> StepDown["Increment Damaged Block Counter<br/>Step Down to 2048-Byte Single-Sector Reads"]

    StepDown --> SectorRead{"Single Sector Read OK?"}
    SectorRead -- "Yes" --> WriteSec["Write Sector & Reset Single-Fail Counter"]
    WriteSec --> MoreSectors{"More Sectors in Block?"}
    MoreSectors -- "Yes" --> SectorRead
    MoreSectors -- "No" --> BlockCounter

    SectorRead -- "No" --> SkipSec["Skip Unreadable Sector<br/>Increment Single-Fail Counter"]
    SkipSec --> Retries{"2 Consecutive Single Sectors Failed?"}
    Retries -- "Yes" --> CB1["Circuit Breaker 1: Block Short-Circuit<br/>Break out of block and skip remaining sectors"]
    Retries -- "No" --> MoreSectors

    CB1 --> BlockCounter{"8 Consecutive Blocks Damaged?"}
    BlockCounter -- "Yes" --> CB2["Circuit Breaker 2: Consecutive Block Bailout<br/>Remove temp VOB & Hand Off to Next Fallback Engine"]
    BlockCounter -- "No" --> NextBlock
```

### 2.1 Circuit Breaker 1: Sector-Level Short-Circuit (Skipping Unreadable Sectors)
When extracting PGC cell ranges from `VTS_xx_1..9.VOB`, `NativeIfoTranscoder` reads in 64 KiB chunks (32 logical 2048-byte sectors). If a 64 KiB block read fails:
1. The extractor immediately steps down to individual 2048-byte sector reads, writing any healthy sectors and **skipping** unreadable damaged sectors (no artificial zero-padding is injected).
2. If **2 consecutive single sectors fail**, the inner loop breaks immediately and skips the rest of the 32-sector block rather than stalling the optical bus with 30 additional hardware timeouts.

### 2.2 Circuit Breaker 2: Consecutive Damaged Block Bailout
If **8 consecutive 64 KiB blocks** suffer read errors:
1. The extractor drops its writer handle, removes the partial temporary VOB file, and returns an error (`"Native IFO extractor encountered severe physical disc damage (8 consecutive unreadable blocks). Passing to next fallback engine..."`).
2. `AutoFallbackTranscoder` catches the error and advances to the next configured engine in the cascade (HandBrakeCLI → MakeMKV / MakeMKV+FFmpeg).

For 1:1 archival ISO dumping with multi-pass sector retries and `.iso.map` resume maps (`--sector-retries`), see [ISO Archival & Sector Rescue](ISO_ARCHIVAL_AND_SECTOR_RESCUE.md).

---

## 3. Cooperative Cancellation & RAII Cleanup

Cancellation is immediate, thread-safe, and leak-free across all layers:

1. **Atomic Cancellation Tokens**: Use cases, engines, and the ISO archiver accept `Option<Arc<AtomicBool>>` and check it inside tight sector/line loops.
2. **Subprocess Supervision (`ChildGuard`)**: External subprocesses (FFmpeg, HandBrakeCLI, `makemkvcon`) are wrapped in RAII `ChildGuard` handles (`src/infrastructure/ffmpeg/process_runner.rs`). On cancellation, error, or scope exit, `ChildGuard::drop` terminates and reaps the child process so orphaned binaries never hold exclusive optical drive locks.
3. **Temporary Artifact Unlinking (`TempResource`)**: Intermediate files and directories (such as `.native_cells` VOB buffers or MakeMKV intermediate MKVs) are managed via [`TempResource`](../src/infrastructure/storage/temp.rs). When dropped after success, error, or cancellation, temporary files are unlinked automatically.
