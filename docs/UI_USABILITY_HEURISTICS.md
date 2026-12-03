# UI Usability Heuristics Specification - `dvd-ripper`

`dvd-ripper`'s native desktop GUI (built with [`eframe`/`egui`](https://github.com/emilk/egui)) and embedded Web Dashboard (`http://localhost:8080/dashboard`) are engineered around **Jakob Nielsen's 10 Usability Heuristics** (see the design principles in [`notes/UI.md`](../notes/UI.md)).

This document maps each heuristic directly to its concrete implementation in the codebase.

---

## 1. Visibility of System Status

> *The application should always keep users informed about what is happening behind the scenes, providing immediate and appropriate feedback within a reasonable timeframe.*

```mermaid
graph LR
    NoDisc["⚪ NO DISC"] -->|Disc Inserted| Scanning["🟡 SCANNING"]
    Scanning -->|Disc Ready| Ready["🟢 READY"]
    Ready -->|User Starts Rip| Ripping["🔵 RIPPING"]
    Ripping -->|Completed| Ready
    Ripping -->|Error / Failure| Error["🔴 ERROR"]
```

### Implementation
- **Header Status Pills (`src/gui/components/status_banner.rs`)**:
  - **Drive Status Pill (`SystemDriveState`)**: `🟢 READY`, `🟡 SCANNING`, `🔵 RIPPING`, `⚪ NO DISC`, and `🔴 ERROR`.
  - **Disc Format Pill (`OpticalDiscFormat`)**: Distinct high-contrast color badges for `📀 DVD-VIDEO`, `💠 BLU-RAY (BDMV)` / `💠 BLU-RAY (BDMV • AACS)`, `🎵 AUDIO CD`, and `⚪ NO DISC`, paired with an inline Disc Format Banner on the Rip tab.
- **Progress & Telemetry Bar**: Displays animated percentage (`0.0%`–`100.0%`), elapsed wall-clock timer (`MM:SS`), speed-stabilized ETA, live FPS, speed multiplier (`1.9x`), and active status message.
- **Collapsible Console Drawer**: Streams real-time engine and transcoder logs into a 500-line ring buffer (`Console Logs (N)`).
- **Web Dashboard Telemetry**: Uses hybrid SSE (`/api/events`) and 3-second polling (`GET /api/status`) to keep remote clients synchronized.

---

## 2. Match Between System and the Real World

> *Speak the user's language by using words, phrases, and concepts familiar to them rather than internal jargon.*

### Implementation
- **Format-Adaptive Action Labels (`src/gui/theme.rs`)**: Primary buttons dynamically adapt to the loaded media (`▶ Rip DVD`, `▶ Rip Blu-ray`, `▶ Rip Audio CD`, `💠 Dump 1:1 Blu-ray ISO`, `🔍 Re-Scan Blu-ray`).
- **Media Server Conventions**: Automatically organizes output folders for Plex, Jellyfin, and Emby (`Films/<Title> (<Year>)/...` and `TV/<Show> (<Year>)/Season <SS>/...`).
- **Consistent Iconography**:
  - `📂 Browse...` for OS-native folder/file pickers (`rfd`).
  - `↗ Open` to reveal directories in File Explorer / Finder / Linux file managers.
  - `▶ Rip ...` / `⏹ Cancel Ripping` for extraction lifecycle control.
  - `❓ Help (F1)` and `ℹ️ About` for documentation and diagnostics.

---

## 3. User Control and Freedom

> *Users often make mistakes and need a clearly marked "emergency exit" to leave unwanted actions immediately.*

### Implementation
- **Cooperative Cancellation**: Clicking **`⏹ Cancel Ripping`** or pressing **`Esc`** opens **`⚠️ Confirm Operation Cancellation`** (preventing accidental mid-rip aborts) and, once confirmed, sets an `Arc<AtomicBool>` cancellation flag to cleanly terminate child processes (`ffmpeg`, `HandBrakeCLI`, `makemkvcon`) and remove incomplete output files.
- **Safe Destructive Actions**: Clearing history (`🗑 Clear History`) triggers **`🗑 Confirm Clear History`**, explicitly clarifying that output video files are never deleted.
- **Global Factory Reset**: The Settings tab provides **`↺ Reset to Factory Defaults`** to restore all persistent configuration, engine paths, and filter toggles without touching rip history or box set progress.
- **Modal Escape Hatch**: Pressing `Esc` closes any open modal dialog (Help, About, OMDb Search Match, Cancel, or Clear History).

---

## 4. Consistency and Standards

> *Users should not have to wonder whether different words, situations, or actions mean the same thing.*

### Implementation
- **Unified 6-Tab Architecture (`ActiveTab::ALL` in [`src/gui/tabs/mod.rs`](../src/gui/tabs/mod.rs))**:
  1. `🎬 Rip Disc` — Single movie extraction, Pro Video Pipeline, and 1:1 ISO archival.
  2. `📺 TV Box Sets` — Multi-episode TV series scanning, range selection, and batch ripping.
  3. `📋 Job Queue` — Decoupled batch job queue and Fast-Spool to SSD workflow.
  4. `⚡ Benchmark` — 10-second optical drive read throughput diagnostic.
  5. `📜 History` — Searchable persistent ripping ledger (`ripping_history.json`).
  6. `⚙️ Settings` — Global engine paths, taxonomy, defaults, webhooks, and file logging.
- **Shared Reusable Controls (`src/gui/components/`)**: Identical engine chip bar (`engine_selector.rs`), drive selector (`drive_selector.rs`), codec/profile/preset combos (`encoding_controls.rs`), and tracked modal chrome (`dialogs.rs`) across tabs.
- **Native OS File Pickers**: Uses `rfd` for platform-native file and directory selection dialogs.

---

## 5. Error Prevention

> *Even better than good error messages is a design that carefully prevents problems from occurring in the first place.*

### Implementation
- **Pre-Flight Validation Guard (`validate_rip_preflight` in [`src/gui/components/disk_guard.rs`](../src/gui/components/disk_guard.rs))**: The primary Start Rip button is disabled with a multi-bullet tooltip listing every unmet prerequisite until:
  1. An input drive (`auto` or explicit path) is non-empty.
  2. A Movie Title or TV Show Name is provided (bypassed in 1:1 ISO mode).
  3. A destination output directory is specified.
  4. The selected transcoder engine is compatible with the detected disc format and encryption state (e.g., blocking DVD-only `ffmpeg`/`native` on Blu-ray and `handbrake` on AACS-encrypted Blu-ray).
- **Automatic Incompatible-Engine Reconciliation**: Inserting a Blu-ray while a DVD-only engine (`ffmpeg` or `native`) is selected automatically switches the engine to `auto` and surfaces an explanatory banner notice.
- **Cached Free Disk Space Gauge & Runtime Guard**: Displays a color-coded disk gauge in the Rip tab (`10 GB` estimated for DVD, `45 GB` for Blu-ray) and enforces `check_disk_space_guard` ([`src/infrastructure/storage/disk_guard.rs`](../src/infrastructure/storage/disk_guard.rs)) before ripping starts.
- **Busy-State UI Lockdown**: All tabs, inputs, and destructive buttons are disabled while `is_busy()` (`is_ripping || detecting`) is true.
- **Collision Protection**: `--no-overwrite` appends numeric suffixes (`_1`, `_2`, ...) instead of clobbering existing files.

---

## 6. Recognition Rather Than Recall

> *Minimize the user's memory load by making elements, actions, and options visible.*

### Implementation
- **Recent Folders Dropdown (`Recent Folders ▾`)**: Remembers up to 5 recently selected output directories directly beside the Base Folder input.
- **Metadata & Artwork Preview**: Displays fetched movie posters, star ratings, genre, plot, director, and cast right inside the Rip tab, and shows multi-match candidates in the `🔍 Select Movie / TV Show Match` modal.
- **Visual Title Thumbnails (`📸`)**: Captures JPEG preview frames from DVD titles on both the Rip and TV Box Sets tabs.
- **Probed Stream Summary**: Displays chapter, audio track, subtitle track, and camera angle counts in the Pro Video Pipeline header.
- **Searchable History Ledger**: Filter past rips by title, status, or output path (`🔍 Filter Records`) and open enclosing folders with one click (`↗ Open`).

---

## 7. Flexibility and Efficiency of Use

> *Design the application to cater to both novice and expert users with shortcuts, accelerators, and advanced configurations.*

### Implementation
- **Simple vs. Advanced Mode Toggle**: Novices stay in `✨ Simple Mode` (drive, title, destination, profile, and MKV toggle), while power users switch to `🛠️ Advanced Mode` for codec/preset controls, deinterlacing, denoising, OCR, Pro Video Pipeline (Auto-Crop, IVTC, chapters, angles, Auto-CRF SSIM), and 10-second live preview clips.
- **Keyboard Accelerators (`src/gui/mod.rs`)**:
  - `Ctrl + R` / `Enter`: Start Rip (when pre-flight checks pass)
  - `Esc`: Dismiss active modal or prompt to cancel active rip
  - `Ctrl + O`: Open destination folder
  - `Ctrl + F`: Search OMDb metadata
  - `Ctrl + B`: Browse destination directory
  - `F1`: Open Help & Keyboard Shortcuts guide
- **Fast-Spool to SSD & Multi-Mode Execution**: Batch users can spool discs to SSD in `📋 Job Queue`, while headless operators can run `--cli`, `--daemon`, `--drive-pool`, and `--acoustic-profile` via CLI/TOML/Web Dashboard.
- **Persisted Window & Subwindow Geometry**: Restores main viewport and modal bounds automatically across sessions.

---

## 8. Aesthetic and Minimalist Design

> *Interfaces should not contain information that is irrelevant or rarely needed.*

### Implementation
- **Semantic Slate Dark Palette (`src/gui/theme.rs`)**: Cohesive dark slate surfaces with high-contrast semantic accents for status and optical disc formats (amber for DVD, royal blue for Blu-ray, emerald for Audio CD).
- **Progressive Disclosure**: Advanced video filters, chapter/angle selectors, Auto-CRF, and OCR controls are hidden behind `🛠️ Advanced Mode`, and the console log drawer starts collapsed (`default_open(false)`).
- **Context-Aware Controls**: Engine binary path fields in `⚙️ Settings` appear only when the selected engine uses them (`handbrake`, `makemkv`, `makemkv+ffmpeg`, or `auto`), and DVD-only tools (`📸 Preview`, `🎯 Auto-CRF`, `🎬 Preview 10s Sample`, `▶ Run 10s Benchmark`) cleanly disable with tooltips when a Blu-ray is inserted.

---

## 9. Help Users Recognize, Diagnose, and Recover from Errors

> *Error messages should be expressed in plain language, precisely indicate the problem, and constructively suggest a solution.*

### Implementation
- **Plain-Language Safeguard Messages**:
  - *Disk Space Guard* ([`src/infrastructure/storage/disk_guard.rs`](../src/infrastructure/storage/disk_guard.rs)):
    `"Disk Space Guard Safeguard Triggered: Only 3.40 GB free space available in '...', but minimum threshold is 10 GB."`
  - *Incompatible Engine* ([`src/infrastructure/engines/registry.rs`](../src/infrastructure/engines/registry.rs)):
    Explains exactly why an engine cannot process the inserted format (e.g., `"AACS copy protection detected on this Blu-ray disc. HandBrakeCLI cannot decrypt commercial AACS/BD+ discs — use MakeMKV, MakeMKV + FFmpeg, or Auto."`).
- **Format-Aware Auto-Fallback**: In `auto` mode, DVD failures cascade automatically (`ffmpeg → native → handbrake → makemkv / makemkv+ffmpeg`), while Blu-ray rips route directly to compatible engines (`makemkv / makemkv+ffmpeg` and, when unencrypted, `handbrake`).

---

## 10. Help and Documentation

> *Provide information that is easy to search, focused on the user's task, and lists concrete steps.*

### Implementation
- **Built-In `❓ Help (F1)` Modal (`src/gui/components/dialogs.rs`)**: Always accessible from the top-right header or via `F1`, containing a 3-step quick start, keyboard shortcut table, and plain-English glossary (Deinterlacing, Transcoding, Stream Copy, Audio Normalization, and 1:1 ISO Dump).
- **Rich Hover Tooltips**: Every button, disabled guard, engine chip, checkbox, and drag control carries contextual hover help.
- **Interactive API Docs & CLI Help**: Daemon mode serves RapiDoc interactive docs at `GET /docs` and OpenAPI JSON at `GET /api/openapi.json`; terminal users can run `dvd-ripper --help`. See also the [Desktop GUI Guide](GUI_GUIDE.md) and [Documentation Index](README.md).
