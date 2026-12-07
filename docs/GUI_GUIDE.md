# Desktop Graphical User Interface (GUI) Guide

`dvd-ripper` includes a portable immediate-mode Desktop GUI built with [`eframe`](https://github.com/emilk/egui/tree/master/crates/eframe) and [`egui`](https://github.com/emilk/egui). It compiles directly into a single standalone binary with zero WebView or external UI runtime dependencies.

---

## 1. Launching & Window Persistence

Launching `dvd-ripper` without CLI arguments starts the native desktop window (default size **`860×660`**, minimum **`760×520`**, window title **`"DVD & Blu-ray Ripper (Movies & TV Series)"`**):

```bash
dvd-ripper
```

### Automatic Window & Subwindow Geometry Persistence
The GUI automatically saves and restores:
- Main window position (`window_pos_x`, `window_pos_y`), dimensions (`window_width`, `window_height`), and maximized state (`window_maximized`).
- Movable modal/subwindow positions and sizes (`subwindow_rects` for Help, About, Search Match, Cancel Confirmation, and Clear History dialogs).

Geometry changes are sanitized against multi-monitor bounds, debounced (1-second interval), flushed on exit via `eframe::App::on_exit`, and persisted to `~/.dvd-ripper/config.toml`.

---

## 2. Interface Overview & 6-Tab Navigation

The desktop interface exposes **6 top-level workflow tabs** defined in `ActiveTab::ALL` ([`src/gui/tabs/mod.rs`](../src/gui/tabs/mod.rs)):

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ 📀 DVD & Blu-ray Ripper  [🟢 READY] [📀 DVD-VIDEO]   [❓ Help (F1)] [ℹ️ About] │
├──────────────────────────────────────────────────────────────────────────────┤
│ [🎬 Rip Disc] [📺 TV Box Sets] [📋 Job Queue] [⚡ Benchmark] [📜 History] [⚙️ Settings] │
├──────────────────────────────────────────────────────────────────────────────┤
│ 🎬 Disc Extraction                             [Switch to 🛠️ Advanced Mode]  │
│ 1. Optical Drive & Disc Source  [📀 DVD-VIDEO]                               │
│    Drive: [ auto ▾ ] [🔍 Re-Scan DVD] | [ ] 📀 1:1 Archival ISO Dump         │
│    ┌─ 📀 DVD-Video Disc in Drive (VIDEO_TS) • Volume: MATRIX (D:\) ────────┐ │
│    │ All transcoders enabled: Auto, FFmpeg, Native IFO, HandBrake, MakeMKV │ │
│    └───────────────────────────────────────────────────────────────────────┘ │
│ 2. Movie Identification & Artwork                                            │
│    [Poster] Movie Title: [ The Matrix ] Year: [ 1999 ] [🔍 Search OMDb]      │
│ 3. Destination Base Directory                                                │
│    Base Folder: [ ... ] [Recent Folders ▾] [📂 Browse...] [↗ Open]           │
│    💾 Free Disk Space: 240.5 GB (10 GB estimated needed)                     │
│ 4. Transcoder & Video Quality Profile                                        │
│    Transcoder: [⚡ Auto] [🎬 FFmpeg] [🦀 Native IFO] [🍍 HandBrake]          │
│                [💿 MakeMKV] [🔀 MakeMKV + FFmpeg]                            │
│    Quality Profile: [ standard ▾ ]  [ ] Use .mkv format                      │
│ 5. Execution:  [▶ Rip DVD]                                                   │
├──────────────────────────────────────────────────────────────────────────────┤
│ Progress & Telemetry                                    ⏱ Elapsed: 01:24     │
│ [=====================>                                ] 45.2% • ETA: 01:42  │
│ FPS: 42.1 | Speed: 1.9x | Ripping in progress... (45.2%)                     │
│ ▶ Console Logs (14)                                                          │
└──────────────────────────────────────────────────────────────────────────────┘
```

### Header Status Pills & Modals
- **Drive Status Pill (`SystemDriveState`)**: Displays `🟢 READY`, `🟡 SCANNING`, `🔵 RIPPING`, `⚪ NO DISC`, or `🔴 ERROR`.
- **Disc Format Pill (`OpticalDiscFormat`)**: Automatically polls the selected drive every 3 seconds in the background (off the UI thread) and shows:
  - `📀 DVD-VIDEO` (amber/gold)
  - `💠 BLU-RAY (BDMV)` or `💠 BLU-RAY (BDMV • AACS)` (royal blue when AACS copy protection is present)
  - `🎵 AUDIO CD` (emerald)
  - `⚪ NO DISC` (slate)
- **`❓ Help (F1)` Modal**: Searchable interactive guide with Task-Oriented Guides, Keyboard Shortcuts, Plain-English Glossary, and Troubleshooting FAQ — always accessible even while ripping.
- **`ℹ️ About` Modal**: Displays crate version, detected external tool availability (`FFmpeg`, `HandBrakeCLI`, `MakeMKV`, `Tesseract OCR`), `📋 Copy Diagnostics` button, `MIT OR Apache-2.0` license, and project links.

---

## 3. `🎬 Rip Disc` Tab (Simple vs. Advanced Mode)

Click **`Switch to 🛠️ Advanced Mode`** / **`Switch to ✨ Simple Mode`** in the top-right corner of the Rip tab to toggle progressive disclosure.

### 3.1 Optical Drive, Disc Banner & 1:1 ISO Toggle
- **Drive Selector**: Dropdown listing `auto` plus detected optical drives (refreshed every 5 seconds via a background cache to prevent per-frame OS I/O).
- **Format-Aware Rescan Button**: Adapts label to `🔍 Re-Scan DVD`, `🔍 Re-Scan Blu-ray`, `🔍 Re-Scan CD`, or `🔍 Detect Disc`.
- **1:1 Archival ISO Dump Checkbox**: Switches to bit-for-bit ISO archival (hides movie metadata and transcoder cards; label adapts to `💠 1:1 Archival Blu-ray ISO Dump` on Blu-ray discs).
- **Disc Format Banner**: Displays detected format, volume label, drive path, and which transcoders are enabled or disabled for the inserted disc.

### 3.2 Movie Identification & Artwork
- **Movie Title & Year** inputs with **`🔍 Search OMDb`** trigger.
- When multiple candidates match, the **`🔍 Select Movie / TV Show Match`** modal lets you pick the exact IMDb ID (`Select ▶`).
- Populates poster artwork, IMDb star rating, genre, plot summary, director, and cast.

### 3.3 Destination Base Directory & Cached Disk Gauge
- **Base Folder** input with **`Recent Folders ▾`** dropdown (stores up to 5 recent folders), **`📂 Browse...`** OS folder picker, and **`↗ Open`** file-manager launcher.
- Live routing summary showing resolved `Films` and `TV` destination paths.
- **Cached Free Disk Space Gauge**: Color-coded (`💾` green, `ℹ️` amber, `⚠️` red) with format-aware size estimates (`10 GB` for DVD, `45 GB` for Blu-ray).

### 3.4 Disc-Format-Aware Engine Chip Bar & Quality Profile
- **Engine Chip Bar (`render_engine_selector`)**: Displays selectable chips for **`⚡ Auto`**, **`🎬 FFmpeg`**, **`🦀 Native IFO`**, **`🍍 HandBrake`**, **`💿 MakeMKV`**, and **`🔀 MakeMKV + FFmpeg`**.
  - On **Blu-ray (`BDMV`)**, `🎬 FFmpeg` and `🦀 Native IFO` are automatically disabled and struck through with an explanatory tooltip, and MakeMKV chips are marked with `★`. If AACS encryption is detected, `🍍 HandBrake` is also disabled.
  - If an incompatible engine was previously selected when a Blu-ray is inserted, the GUI automatically switches to `auto` and displays a warning notice.
  - On **Audio CD (`CDDA`)**, only `⚡ Auto` and `🎬 FFmpeg` are enabled.
- **Simple Mode** displays only the **Quality Profile** dropdown (`standard`, `archival`, `plex`, `mobile`) and **`Use .mkv format`** checkbox.
- **Advanced Mode** reveals:
  - **Video & Encoding**: `Re-encode Video Streams`, `Matroska Container (.mkv)`, `Codec` (`h264`, `hevc`, `av1`, `copy`), `Speed` (`ultrafast`, `superfast`, `veryfast`, `fast`, `medium`).
  - **Filters & GPU**: `🧹 Motion-Adaptive Deinterlacing` (`bwdif`, `yadif`, `w3fdif`), `✨ Noise Reduction (hqdn3d)`, and `⚡ GPU Acceleration` (enables `hwaccel_fallback`).
  - **Audio**: `All Audio Tracks`, `🔊 Normalize Volume` + LUFS slider (`-30.0` to `-10.0`, default `-23.0`), `📻 Dual Audio`, and audio `Lang` filter.
  - **Subtitles & OCR**: `Extract Subtitles`, `Forced Only`, `External .srt`, `🔤 OCR (.srt)` + `OCR Lang`, `Sub Lang`, and `Format` (`Bitmap (dvdsub)` / `PGS Bitmap (Blu-ray)` vs `Text (.srt)`).
  - **Title Selection #**: Manual title override (`0` = auto-rank feature film) plus `📸 Preview` frame snapshot button (DVD-Video only).

### 3.5 `🔬 Pro Video Pipeline, Chapters & Live Preview` Card (Advanced Mode)
When in Advanced Mode (and not in ISO mode), a dedicated Pro Video Pipeline card appears with:
- Probed stream badge (`• N Chapters | N Audio | N Subtitles | N Angle(s)`).
- **`✂ Auto-Crop Black Bars`** (`-vf cropdetect`).
- **`🎞 Inverse Telecine (IVTC)`** (`-vf fieldmatch,yadif,decimate`).
- **`🔪 Split by Chapters`**, **`Ch Start`**, **`End`**, and multi-camera **`Angle`** (`1..9`) controls.
- **`CRF`** override (`0..40`, where `0` uses profile default) and **`🎯 Auto-CRF (SSIM)`** (probes video complexity off the UI thread to tune CRF for 98% SSIM — DVD-Video only).
- **`🎬 Preview 10s Sample`** (encodes a 10-second live clip with active filters and opens its folder — DVD-Video only).
- **`➕ Add to Queue`** button to append the configured disc to the batch queue.

> [!NOTE]
> Optical drive acoustic profiles (`--acoustic-profile`) and single-pass dual output (`--dual-output`) are configured via CLI flags, `dvd-ripper.toml`, or the Web Dashboard / REST API (`POST /api/acoustic`) rather than Desktop GUI widgets.

---

## 4. `📺 TV Box Sets` Tab

1. Enter **Show Title**, **Season #**, **Start Ep #**, and optional **End Ep #** (displays a live span badge such as `(S01E01..S01E04 • 4 eps)`).
2. Enable **`📦 Auto BoxSet Mode`** to persist cumulative episode counts across discs in `boxsets.json`, and **`Extract All Discovered Episodes`** for sequential ripping.
3. Select the ripping engine via the disc-format-aware **Transcoder** chip bar.
4. Click **`🔍 Scan Disc for Episodes`** (uses duration clustering, Play-All chapter segmentation fallback, and TVMaze episode title enrichment).
5. Review each episode row (`✅ Done`, `⏳ Ripping...`, `✓ Queued`, or `✗ Excluded`) and optionally capture **`📸`** DVD thumbnails.
6. Click **`▶ Batch Rip Episodes (...)`** or **`▶ Batch Rip All Episodes (...)`**.

During multi-disc box set sessions, when you swap discs after completing episodes, background disc-fingerprint polling automatically detects the new disc, advances `Start Ep #`, and resets completion marks.

---

## 5. `📋 Job Queue` Tab

Decouple fast optical disc reading from background CPU/GPU transcoding:

- **`➕ Add Current Disc Configuration to Queue`**: Enqueues the current Movie or TV disc configuration into `job_queue.json`.
- **`⚡ Fast-Spool to SSD & Eject Immediately (Spool-Then-Encode)`**: Toggles `spool_mode` so optical sectors are dumped first to `.spool/<job_id>/spooled_disc.iso` before encoding.
- **Per-Job Priority Controls**: **`⬆`** (Move Up), **`⬇`** (Move Down), **`✖`** (Remove Job), plus header **`🗑 Clear Queue`**.
- **`▶ Process Next Queued / Spooled Job`**: Pops the next ready job (prioritizing `Spooled (Ready to Encode)` jobs ahead of `Queued` jobs) and processes the queue sequentially, suppressing tray ejection between jobs on the same drive.

See [Job Queue & Batch Processing](JOB_QUEUE_AND_BATCH_PROCESSING.md) for full queue and Fast-Spool architecture details.

---

## 6. `⚡ Benchmark` & `📜 History` Tabs

### 6.1 `⚡ Benchmark` Tab
- Select a drive and click **`▶ Run 10s Benchmark`** (DVD-Video only; disabled on Blu-ray discs).
- Displays Average Read Speed (MB/s), Drive Speed Rating (4 tiers from `< 4x` to `16x+`), Demux Throughput + FPS, Total Data Transferred (MB), and Duration.

### 6.2 `📜 History` Tab
- Displays persistent records loaded from `ripping_history.json` (newest first) with timestamp, media-type badge (`[Movie]` / `[TV Series]`), color-coded status, title, **`↗ Open`** enclosing-folder button, and output path.
- Includes live **`🔍 Filter Records`** search box (matches title, status, or path) with quick clear (`✖`), and **`🗑 Clear History`** with a confirmation modal.

---

## 7. `⚙️ Settings` Tab

All persisted changes are written atomically to `~/.dvd-ripper/config.toml`:

1. **`🚀 Ripping & Transcoding Engine`**: Disc-format-aware Engine Chip Bar plus **`HandBrakeCLI Path`** and **`MakeMKV (makemkvcon) Path`** pickers (shown dynamically when relevant to the selected engine).
2. **`📁 Storage & Paths`**: **`Default Output Directory`** (`📂 Browse...`), **`Films Subfolder Name`**, **`TV Subfolder Name`**, and **`Minimum Free Disk Space Guard`** (`1..=500 GB`).
3. **`🎞️ Transcoding & Quality Defaults`**: Default `Codec`, `Profile`, `FFmpeg Speed Preset`, and **`⚡ Enable GPU Hardware Acceleration (NVENC/VAAPI/QuickSync)`** (`hwaccel_fallback`).
4. **`🔊 Audio & Post-Processing`**: `EBU R128 Loudness Normalization` checkbox + `Target LUFS` slider (`norm_target`, `-30.0` to `-10.0`, default `-23.0`), `📄 Generate Kodi / Jellyfin .nfo Metadata Files`, `🔒 Generate SHA-256 Checksums (.sha256)`, and `🚫 Do not eject disc upon completion`.
5. **`🔔 Automation & Webhooks`**: `Webhook URL` text input.
6. **`📝 Application Logging`**: `Enable Logging to File` (`file_log_enabled`, default `false`), `Log File Path` (`~/.dvd-ripper/dvd-ripper.log`), **`📂 Browse...`**, and **`📄 Open Log File`**.
7. **`↺ Reset to Factory Defaults`**: Restores all GUI settings, engine paths, taxonomy subfolders, and audio/filter options to defaults and persists them to `config.toml` while preserving rip history and box set state.

---

## 8. Inline Telemetry, Error Recovery, Undo & Cancellation

- **Compact Inline Layout (`CentralPanel` + `ScrollArea`)**: Uses `theme::apply_compact_style` and full-width `theme::compact_card` containers to minimize excess whitespace across all 6 tabs. **Progress & Telemetry** and the **Collapsible Console Logs Drawer** render directly beneath the active tab content (`4px` gap) so there is no empty vertical void regardless of window height, while Error Recovery and Undo banners appear directly beneath the tab bar only when active.
- **Progress & Telemetry Bar**: Driven by background worker threads communicating over Rust's standard `std::sync::mpsc` channels (`ProgressEvent`). Displays an indeterminate spinner and operation label during scans/probes/previews, plus animated progress bar, percentage, elapsed time (`MM:SS`), speed-stabilized ETA, FPS, speed multiplier, and severity-colored status message.
- **Inline Error Recovery Banner (`src/gui/diagnostics.rs`)**: Translates backend errors into plain-English explanations, suggested fixes, collapsible technical details, and one-click recovery buttons (e.g., `✨ Switch Engine to Auto`, `📂 Choose Another Folder`, `⚙️ Open Settings`, `📋 View Console Logs`). See [GUI Diagnostics & Error Recovery](GUI_DIAGNOSTICS_AND_ERROR_RECOVERY.md).
- **Single-Step Undo (`Ctrl+Z`) & Confirmation Modals**: Clearing history, clearing the job queue, or resetting defaults opens a tracked confirmation dialog over a backdrop scrim; queue removals, queue clears, and settings resets also surface an inline `↩ Undo (Ctrl+Z)` banner.
- **Collapsible Console Logs Drawer**: Collapsed by default (`Console Logs (N)`), retaining a 500-line in-memory ring buffer (`VecDeque<String>`) with **`📋 Copy Logs`** and **`🗑 Clear`** actions, and optionally appending to `log_file` when `file_log_enabled` is checked.
- **Non-Blocking Tab Navigation & Cooperative Cancellation**: Tabs (with live Queue/History counts) and Help/About remain accessible while ripping; mutating controls are locked. Clicking **`⏹ Cancel Ripping`** or pressing **`Esc`** opens **`⚠️ Confirm Operation Cancellation`**, which flips the atomic `cancel_flag` to cleanly terminate child processes and delete partial output files.

---

## 9. Keyboard Shortcuts (Accelerators)

| Shortcut | Action |
|---|---|
| `Ctrl + 1 .. 6` | Switch between Rip, TV Box Sets, Job Queue, Benchmark, History, and Settings tabs |
| `Ctrl + R` / `Enter` | Start Rip on the Rip tab (when idle, not typing in a field, and pre-flight checks pass) |
| `Escape` | Dismiss the topmost open modal dialog, or prompt to cancel an active rip |
| `F5` | Re-scan the optical drive for inserted media |
| `Ctrl + F` | Match title online (Rip/TV tabs) or focus the record filter (History tab) |
| `Ctrl + O` | Open the destination output folder in the OS file manager |
| `Ctrl + B` | Browse and pick a custom destination base folder |
| `Ctrl + Q` | Add the current disc configuration to the Job Queue |
| `Ctrl + Z` | Undo the most recent queue removal or settings reset |
| `Ctrl + Shift + A` | Toggle between Simple Mode and Advanced Mode (persisted) |
| `F1` | Open the searchable `❓ Help & Keyboard Shortcuts Guide` modal (available even while ripping) |

*(On macOS, `Cmd` works interchangeably with `Ctrl`.)*

---

## 10. GUI Module Architecture

The desktop UI is modularized under `src/gui/`:

- [`src/gui/mod.rs`](../src/gui/mod.rs): `eframe::App` entry point, viewport geometry builder (`build_viewport_from_config`), keyboard accelerators, pinned telemetry footer, and top-level layout.
- [`src/gui/diagnostics.rs`](../src/gui/diagnostics.rs): Typed `StatusSeverity`, `ActiveOperation`, `RecoveryAction`, and plain-language `translate_error_message` diagnostics.
- [`src/gui/state.rs`](../src/gui/state.rs): `DvdRipperApp` state container, `UndoAction` / `SettingsSnapshot`, `std::sync::mpsc` event polling, background drive/format/tool caching, and window/preference persistence.
- [`src/gui/controller.rs`](../src/gui/controller.rs): `GuiApplicationController` worker-thread orchestration over `AppContainer`.
- [`src/gui/theme.rs`](../src/gui/theme.rs): Design tokens, button sizes, and `DiscFormatStyle` palettes for DVD, Blu-ray, and Audio CD.
- `src/gui/tabs/`: `rip_tab.rs`, `tv_tab.rs`, `queue_tab.rs`, `benchmark_tab.rs`, `history_tab.rs`, and `settings_tab.rs`.
- `src/gui/components/`: `dialogs.rs`, `disk_guard.rs`, `drive_selector.rs`, `encoding_controls.rs`, `engine_selector.rs`, `form_widgets.rs`, and `status_banner.rs`.

See also [UI Usability Heuristics](UI_USABILITY_HEURISTICS.md), [Pro Video Pipeline & Auto-CRF](PRO_VIDEO_PIPELINE_AND_AUTO_CRF.md), and [Blu-ray & Optical Formats](BLURAY_AND_OPTICAL_FORMATS.md).
