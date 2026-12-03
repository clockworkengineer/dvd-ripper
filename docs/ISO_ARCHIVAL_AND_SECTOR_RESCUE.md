# 1:1 Archival ISO Dumping & `ddrescue`-Style Sector Rescue

`dvd-ripper` includes a pure-Rust optical disc archiver capable of creating bit-for-bit 1:1 `.iso` backups directly from physical drives (`--iso`), complete with **ISO-9660 Primary Volume Descriptor sizing**, **dynamic DMA buffer scaling**, a **2-pass `ddrescue`-style bad-sector recovery loop** with persistent `.iso.map` telemetry, and automatic **directory-to-ISO fallbacks** when raw block device access is unavailable.

---

## 1. Architecture & Components

| Component | Source File | Role |
| :--- | :--- | :--- |
| `DumpIsoUseCase` & `DumpIsoRequest` | [`src/application/dump_iso.rs`](../src/application/dump_iso.rs) | Application use case orchestrating disk space checks, notifications, cancellation, history recording (`media_type: "ISO Image"`, `codec: "copy"`), and `IsoArchiver` execution via `RipLifecycleExecutor`. |
| `SystemIsoArchiver` | [`src/infrastructure/optical/iso_archiver.rs`](../src/infrastructure/optical/iso_archiver.rs) | Production `IsoArchiver` port adapter bridging `ProgressObserver` to `dump_disc_to_iso` via `run_with_progress_bridge`. |
| `probe_iso_disc_size` | [`src/infrastructure/optical/iso_archiver.rs`](../src/infrastructure/optical/iso_archiver.rs) | Reads ISO-9660 Sector 16 PVD to determine exact disc payload size in bytes. |
| `copy_sectors_with_progress` | [`src/infrastructure/optical/iso_archiver.rs`](../src/infrastructure/optical/iso_archiver.rs) | Fast sequential sector copy with dynamic `64 KB → 2 MB` DMA buffer scaling. |
| `rescue_sectors_with_progress` & `RescueMap` | [`src/infrastructure/optical/iso_archiver.rs`](../src/infrastructure/optical/iso_archiver.rs) | 2-pass `ddrescue`-style sector recovery engine with zero-fill placeholders, retry salvage pass, and JSON `.iso.map` persistence. |
| `dump_directory_to_iso` | [`src/infrastructure/optical/iso_archiver.rs`](../src/infrastructure/optical/iso_archiver.rs) | Platform-native filesystem-to-ISO fallback (`IMAPI2`, `hdiutil`, `genisoimage`/`mkisofs`/`xorriso`). |

---

## 2. Raw Device Resolution & ISO-9660 Payload Sizing

### Platform Raw Device Paths (`resolve_raw_optical_source`)

- **Windows**: Drive letters (`D:`, `D:\`) and raw device paths (`\\.\D:`) are formatted via `win32::format_raw_device_path` to `\\.\D:` and opened with `FILE_SHARE_READ | FILE_SHARE_WRITE` so Windows allows unbuffered raw sector access alongside mounted volume handles. Non-drive directory paths are flagged for directory fallback.
- **Linux / macOS**: Block devices (e.g., `/dev/sr0`, `/dev/rdisk2`) are opened directly with `File::open`. Mounted directories are detected via `path.is_dir()` and routed to the directory fallback builder.

### Exact Disc Size Probing (`probe_iso_disc_size`)

Before copying sectors, `dump_disc_to_iso` seeks to **Sector 16** (byte offset `32768`, `0x8000`) and reads the 2048-byte ISO-9660 **Primary Volume Descriptor (PVD)**:

- Verifies the `"CD001"` standard identifier at bytes `1..6`.
- Reads the little-endian volume space size (`blocks: u32`) at bytes `80..84` and logical block size (`u16`, defaulting to `2048` if zero) at bytes `128..130`.
- Returns `Some(blocks * actual_block_size)` so progress bars show accurate completion percentages (`0.0..=99.9%`, throttled every `250 ms` by `SectorProgressTracker`) and reading stops cleanly at the exact end of the disc image.

---

## 3. Buffer Constants & Dynamic DMA Scaling

Defined in [`src/infrastructure/optical/iso_archiver.rs`](../src/infrastructure/optical/iso_archiver.rs):

| Constant | Value | Meaning |
| :--- | :--- | :--- |
| `OPTICAL_SECTOR_SIZE` | `2048` bytes | Standard ISO-9660 / UDF optical sector size. |
| `MIN_DMA_BUFFER_SIZE` | `65536` bytes (`64 KiB` = 32 sectors) | Starting aligned read buffer size in `copy_sectors_with_progress`. |
| `MAX_DMA_BUFFER_SIZE` | `2097152` bytes (`2 MiB` = 1024 sectors) | Maximum aligned read buffer size after dynamic ramp-up. |

In `copy_sectors_with_progress`, the buffer starts at `64 KiB` and doubles after every **4 consecutive full reads** (`64 KiB → 128 KiB → 256 KiB → 512 KiB → 1 MiB → 2 MiB`) to maximize USB/SATA optical DMA throughput while keeping initial latency low. In `dump_disc_to_iso`, the underlying raw device reader and destination ISO writer are wrapped in `1 MiB` `BufReader` / `BufWriter` streams.

---

## 4. Two-Pass `ddrescue`-Style Sector Recovery

When dumping directly from a raw block device, `dump_disc_to_iso` invokes `rescue_sectors_with_progress` so scratched or lightly damaged discs complete rather than aborting on the first I/O read error:

```mermaid
flowchart TD
    Open["Open raw optical device + probe_iso_disc_size()"] --> Pass1["Pass 1: Sequential 2048-byte sector sweep"]
    Pass1 --> ReadOk{"Read sector OK?"}
    ReadOk -- Yes --> WriteGood["Write sector bytes\nrecovered_bytes += n"]
    ReadOk -- "I/O Error" --> ZeroFill["Record bad sector index\nWrite 2048-byte zero placeholder"]
    WriteGood --> More1{"More sectors?"}
    ZeroFill --> More1
    More1 -- Yes --> Pass1
    More1 -- No --> Pass2["Pass 2: Retry each recorded bad sector\nup to max_retries times"]
    Pass2 --> Salvage{"Read full 2048 bytes?"}
    Salvage -- Yes --> Overwrite["Seek & overwrite zero placeholder\nrecovered_bytes += 2048"]
    Salvage -- No --> StillBad["Keep in remaining_bad_sectors"]
    Overwrite --> Merge["Coalesce contiguous bad sectors\ninto (start_sector, count) ranges"]
    StillBad --> Merge
    Merge --> MapCheck{"Any bad ranges remain?"}
    MapCheck -- Yes --> SaveMap["Write JSON <output>.iso.map"]
    MapCheck -- No --> Done["Emit ProgressEvent::Success"]
    SaveMap --> Done
```

### Rescue Telemetry & `.iso.map` Format (`RescueMap`)

If any sectors remain unreadable after Pass 2, `dump_disc_to_iso` writes a sibling JSON mapfile at `output_iso_path.with_extension("iso.map")` (e.g., `Aliens (1986).iso.map`):

```json
{
  "total_bytes": 4700372992,
  "recovered_bytes": 4700368896,
  "bad_sector_ranges": [
    [1048576, 2]
  ],
  "retries_performed": 4
}
```

| Field / Method | Description |
| :--- | :--- |
| `total_bytes` | Total byte length written to the destination `.iso` file. |
| `recovered_bytes` | Bytes cleanly read from the disc (Pass 1 + salvaged Pass 2). |
| `bad_sector_ranges` | Coalesced `(start_sector_index, sector_count)` pairs of permanently zero-filled 2048-byte sectors. |
| `retries_performed` | Total Pass-2 sector read retry attempts executed. |
| `recovery_rate_percent()` | `(recovered_bytes / total_bytes) * 100.0`, clamped to `0.0..=100.0`. |
| `bad_sector_count()` | Sum of sector counts across `bad_sector_ranges`. |
| `save_mapfile(path)` / `load_mapfile(path)` | Atomic JSON persistence and reload helpers. |

> **Retry count note**: `--sector-retries` (TOML `sector_retries`, default `2`) configures `Args.sector_retries` / `EncodingOptions.sector_retries`. `dump_disc_to_iso` currently invokes `rescue_sectors_with_progress` with `max_retries = 2`; library callers invoking `rescue_sectors_with_progress` directly can supply any custom `max_retries: u32`.

---

## 5. Directory-to-ISO Platform Fallback (`dump_directory_to_iso`)

When the input is already a folder containing `VIDEO_TS`—or when opening the raw optical device fails due to OS permissions—`dump_disc_to_iso` falls back to `dump_directory_to_iso`, delegating to native OS ISO builders:

| Operating System | Tool / API Used | Details |
| :--- | :--- | :--- |
| **Windows** | PowerShell `IMAPI2FS.MsftFileSystemImage` COM object | Sets `FileSystemsToCreate = 3` (ISO-9660 + Joliet), assigns `VolumeName`, adds directory tree, streams 64 KiB chunks to `output_iso_path`. |
| **macOS** | `hdiutil makehybrid` | Runs `hdiutil makehybrid -iso -joliet -default-volume-name <label> -o <out.iso> <dir>`. |
| **Linux / Unix** | `genisoimage`, `mkisofs`, or `xorriso` (first found in `PATH`) | Uses `xorriso -as mkisofs` when `xorriso` is selected. Attempts `-dvd-video` first, falling back to `-r -J` if the source directory is not a strict DVD-Video tree. |

---

## 6. CLI, TOML & Library Usage

### CLI & TOML

```bash
# 1:1 archival ISO dump from optical drive (positional drive input)
dvd-ripper --cli D:\ --iso --out-dir C:\Backups

# Linux raw block device dump with custom sector retry setting and SHA-256 checksum
dvd-ripper --cli /dev/sr0 --iso --sector-retries 4 --checksum --out-dir /mnt/archive

# Fast-spool to local SSD (.spool/<job_id>/spooled_disc.iso) for background queue transcoding
dvd-ripper --cli /dev/sr0 --spool --transcode --codec hevc
```

```toml
# dvd-ripper.toml
iso = true
sector_retries = 2
checksum = true
min_free_gb = 10
```

### Rust Library (`DumpIsoUseCase`)

```rust
use dvd_ripper::AppContainer;
use dvd_ripper::application::DumpIsoRequest;

let container = AppContainer::build_production("ffmpeg");
let request = DumpIsoRequest::builder("/dev/sr0", "/archive/Aliens.iso")
    .volume_label("ALIENS_SE")
    .display_title("Aliens (1986)")
    .min_free_gb(10)
    .build()?;

let bytes_written = container.dump_iso_use_case().execute(&request, None, None)?;
println!("Archived {} bytes to ISO", bytes_written);
```

---

## Related Documentation

- [Optical Disc Scratch & Error Recovery](OPTICAL_DISC_SCRATCH_AND_ERROR_RECOVERY.md)
- [Copy Protection & Bad Sectors](COPY_PROTECTION_AND_BAD_SECTORS.md)
- [Job Queue & Batch Processing](JOB_QUEUE_AND_BATCH_PROCESSING.md) (Fast-Spool `.spool/<job_id>/spooled_disc.iso`)
- [Post-Processing Pipeline](POST_PROCESSING_PIPELINE.md) (SHA-256 verification sidecars)
- [Documentation Index](README.md)
