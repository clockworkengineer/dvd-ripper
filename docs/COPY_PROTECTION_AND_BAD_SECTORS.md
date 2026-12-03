# Copy Protection, Bad Sectors, and Disc Recovery Guide

Commercial DVD-Video and Blu-ray media frequently use copy-protection schemes alongside structural mastering tricks. Optical discs also degrade over time from scratches, handling wear, and disc rot.

This guide explains how `dvd-ripper` detects, diagnoses, and navigates these mechanisms to deliver clean rips and archival ISO backups.

---

## 1. Overview of Protection Schemes

```mermaid
graph TD
    Disc["Optical Media (DVD-Video / Blu-ray)"]

    subgraph Defenses ["Protection & Damage Scenarios"]
        CSS["CSS / AACS / BD+<br/>Sector & Bus Encryption"]
        ARccOS["Sony ARccOS / RipGuard<br/>Bad-Sector Gap Traps & Dummy Cells"]
        FakeTitles["Disney X-Project / Lionsgate ScreenPass<br/>99 Decoy Title Tracks"]
        RootCorrupt["Corrupted Root IFO<br/>Invalid VIDEO_TS.IFO Table"]
    end

    subgraph Solutions ["dvd-ripper Countermeasures"]
        CSS --> Sol_CSS["libdvdcss (DVD) / MakeMKV Bus Auth (DVD + Blu-ray)"]
        ARccOS --> Sol_ARccOS["Native IFO C_PBIT Extraction & Sector Stepping"]
        FakeTitles --> Sol_Fake["Structural Authenticity Scoring & Cluster Heuristics"]
        RootCorrupt --> Sol_Root[".BUP Backup Recovery & Direct VTS_01..99 Scan"]
    end

    Disc --> Defenses
```

---

## 2. Protection Types & Defensive Countermeasures

### 2.1. CSS (DVD) and AACS / BD+ (Blu-ray)
- **Mechanism**:
  - **DVD-Video (CSS)**: 40-bit sector scrambling enforced via drive-host bus authentication.
  - **Blu-ray (`BDMV`)**: AACS and BD+ encryption identified by an `/AACS` directory (`detect_bluray_aacs` in [`disc_analysis.rs`](../src/infrastructure/optical/disc_analysis.rs)).
- **Countermeasure**:
  - For CSS-encrypted DVDs, FFmpeg and HandBrake rely on `libdvdcss`, while `--engine makemkv` / `--engine makemkv+ffmpeg` handle CSS natively.
  - For AACS/BD+ Blu-ray discs, `dvd-ripper` automatically routes `--engine auto` to **MakeMKV** (`makemkv` or `makemkv+ffmpeg`) and disables DVD-only engines (`ffmpeg`, `native`) as well as `handbrake` when `/AACS` is detected. See [`BLURAY_AND_OPTICAL_FORMATS.md`](BLURAY_AND_OPTICAL_FORMATS.md).

### 2.2. Sony ARccOS & Macrovision RipGuard (Bad-Sector Traps)
- **Mechanism**: Intentionally unreadable sectors are mastered in unreferenced gaps between cells or in tiny dummy cells (`<= 16` sectors). Sequential readers hit these gaps, stall in OS I/O timeouts, or abort.
- **Countermeasures**:
  1. **Native IFO Sector Extraction** ([`native_cell_extractor.rs`](../src/infrastructure/engines/native_cell_extractor.rs)): Parses `VTS_PGCITI` and `C_PBIT` tables to read **only** the exact `(first_sector..=last_sector)` spans referenced by the title's Program Chain, completely bypassing unreferenced bad-sector gaps.
  2. **Sector-by-Sector Stepping & Circuit Breakers**: On a damaged 64 KiB (32-sector) block read, drops to single 2048-byte sector reads and skips unreadable sectors, short-circuiting after 2 consecutive single-sector failures and bailing out after 8 consecutive damaged chunks so `AutoFallbackTranscoder` advances to the next engine.

### 2.3. Corrupted Root `VIDEO_TS.IFO` Structures
- **Mechanism**: Mastering tools sometimes corrupt the root `VIDEO_TS.IFO` while keeping individual `VTS_xx_0.IFO` tables valid, causing `libdvdread` to fail with `Invalid IFO for title 0`.
- **Countermeasures**:
  1. **`.BUP` Backup Fallback**: [`ifo_parser.rs`](../src/infrastructure/optical/ifo_parser.rs) automatically falls back to `VIDEO_TS.BUP` and `VTS_xx_0.BUP` whenever primary `.IFO` files are missing or unreadable.
  2. **Direct VTS Scanning**: [`build_native_cell_plan`](../src/infrastructure/engines/native_cell_extractor.rs) scans `VTS_01_0.IFO` through `VTS_99_0.IFO` directly when the root `VIDEO_TS.IFO` table is unusable.

### 2.4. 99-Title Decoy Playlists (Lionsgate ScreenPass / Disney X-Project)
- **Mechanism**: Discs author dozens of playlists with nearly identical feature runtimes, shuffling or looping scenes out of order or prepending tiny dummy bad-sector cells.
- **Countermeasures** ([`cluster_detector.rs`](../src/domain/heuristics/cluster_detector.rs)):
  1. **Structural Authenticity Scoring (`score_title_structural_authenticity` & `select_authentic_main_title`)**: Evaluates each title's `TitleCellTopology` (`C_PBIT` sector extents) on a `0.0..=100.0` scale (titles `< 300s` or with empty cells score `0.0`):
     - **Backward sector jumps** (`first_sec < prev_last_sector`, indicating scrambled out-of-order playlists): **-18.0 points** per jump.
     - **Dummy/tiny bad-sector cells** (`last_sec - first_sec <= 16` sectors): **-8.0 points** per dummy cell.
     - **Repeated/looped cell ranges** (duplicate `(first_sec, last_sec)` spans): **-15.0 points** per duplicate.
     - **Runtime deviation penalty**: Up to **-25.0 points** (`(diff / 60.0).min(25.0)`) against `expected_runtime_secs`, accounting for both 24fps NTSC and 25fps PAL speedup runtimes (`calculate_runtime_diff`).
     - Ties within `0.5` points break in favor of the lowest title number.
  2. **Duration Cluster Ranking (`rank_best_title_from_slice`)**: When cell topology isn't used, groups feature titles (`>= 300s`) within `3%` of the longest duration (`FEATURE_CLUSTER_TOLERANCE = 0.97`) and selects the lowest title number (or matches online metadata runtime within `15s` across NTSC/PAL speeds).

---

## 3. Diagnostic & Inspection Commands

### 3.1. Copy Protection & Disc Topology Audit (`--check-protection`)
Inspect DVD-Video (`VIDEO_TS.IFO` CSS bits at offsets `0x0014`/`0x0015`) or Blu-ray (`BDMV` + `/AACS`) structure without starting a rip:

```bash
dvd-ripper --cli D:\ --check-protection
```

**Actual Output Format** (from [`cli_runner.rs`](../src/application/cli_runner.rs) and [`inspect_disc_copy_protection`](../src/infrastructure/optical/disc_analysis.rs)):

*DVD-Video example:*
```text
--- [Disc Copy Protection Diagnostic Report] ---
  • Encrypted CSS disc headers detected: decryption keys or MakeMKV/libdvdcss required
------------------------------------------------
```

*Unencrypted DVD example:*
```text
--- [Disc Copy Protection Diagnostic Report] ---
  • No explicit CSS indicators found in VIDEO_TS.IFO
------------------------------------------------
```

*AACS-protected Blu-ray (`BDMV` + `/AACS`) example:*
```text
--- [Disc Copy Protection Diagnostic Report] ---
  • Blu-ray Disc (BDMV) filesystem structure detected.
  • AACS copy protection detected in /AACS directory: hardware decryption or MakeMKV required.
  • Encrypted CSS disc headers detected: decryption keys or MakeMKV/libdvdcss required
------------------------------------------------
```

*(Note: If a disc has VOB/stream files totaling `< 50 MB`, an additional bullet `"Disc total size is suspiciously small for DVD-Video"` is emitted. If neither `VIDEO_TS` nor `BDMV` exists, `"VIDEO_TS directory not found at path ..."` is reported.)*

### 3.2. Optical Read Speed Throughput Benchmark (`--benchmark`)
Run a 10-second FFmpeg read-speed diagnostic to check for firmware RipLock or physical degradation:

```bash
dvd-ripper --cli D:\ --benchmark
```

**Benchmark Rating Tiers** ([`format_drive_speed_rating`](../src/infrastructure/optical/benchmark.rs)):
- `>= 15.0 MB/s`: **`High Performance (16x+ Speed)`** — ideal optical read speed.
- `8.0 – < 15.0 MB/s`: **`Standard DVD Read Speed (8x Speed)`** — normal read throughput.
- `4.0 – < 8.0 MB/s`: **`Moderate Speed (4x Speed)`** — silent-profile speed, older drive, or mild wear.
- `< 4.0 MB/s`: **`Slow / Potential RipLock or Bus Bottleneck (< 4x)`** — firmware RipLock, USB bottleneck, or surface damage.

---

## 4. Recommended Recovery Workflow

When encountering a difficult, copy-protected, or scratched disc:

1. **Inspect & Clean the Disc**: Clean radially (center hub straight out to the outer edge) with a microfiber cloth.
2. **Use Auto-Fallback Mode (`--engine auto`, default)**: On DVD-Video, `dvd-ripper` automatically cascades through `ffmpeg` → `native` → `handbrake` → `makemkv` / `makemkv+ffmpeg`. On Blu-ray, it cascades through `makemkv` / `makemkv+ffmpeg` (→ `handbrake` if unencrypted).
3. **Force the Native IFO Engine (`--engine native`)**:
   ```bash
   dvd-ripper --cli D:\ --engine native --search "Movie Title"
   ```
4. **Use MakeMKV for Heavily Protected DVDs or Commercial Blu-rays**:
   ```bash
   # Lossless 1:1 MKV remux
   dvd-ripper --cli D:\ --engine makemkv

   # Decrypt with MakeMKV and compress with FFmpeg
   dvd-ripper --cli D:\ --engine makemkv+ffmpeg --codec hevc
   ```
5. **Create a Resilient 1:1 ISO with Multi-Pass Sector Rescue (`--sector-retries` & `.iso.map`)**:
   ```bash
   dvd-ripper --cli D:\ --iso -o "C:\Backups\DiscBackup.iso" --sector-retries 3
   ```
   When dumping an ISO, `dvd-ripper` runs a 2-pass `ddrescue`-style recovery loop (`rescue_sectors_with_progress`), dynamically scaling DMA buffers (64 KB–2 MB), retrying bad sectors up to `--sector-retries` times (default `2`), and persisting a `<output>.iso.map` rescue mapfile so damaged regions can be audited or resumed. See [`ISO_ARCHIVAL_AND_SECTOR_RESCUE.md`](ISO_ARCHIVAL_AND_SECTOR_RESCUE.md) and [`OPTICAL_DISC_SCRATCH_AND_ERROR_RECOVERY.md`](OPTICAL_DISC_SCRATCH_AND_ERROR_RECOVERY.md).
