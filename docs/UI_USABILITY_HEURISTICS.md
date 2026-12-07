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
  - **Drive Status Pill (`SystemDriveState`)**: `🟢 READY`, `🟡 SCANNING`, `🔵 RIPPING`, `⚪ NO DISC`, and `🔴 ERROR` (driven by typed `StatusSeverity` in [`src/gui/diagnostics.rs`](../src/gui/diagnostics.rs)).
  - **Disc Format Pill (`OpticalDiscFormat`)**: Distinct high-contrast color badges for `📀 DVD-VIDEO`, `💠 BLU-RAY (BDMV)` / `💠 BLU-RAY (BDMV • AACS)`, `🎵 AUDIO CD`, and `⚪ NO DISC`, paired with an inline Disc Format Banner on the Rip tab.
- **Compact Inline Telemetry & Busy Spinner**: Rendered directly beneath the active tab content inside `CentralPanel`'s `ScrollArea` (eliminating empty vertical gaps at any window height), displaying an indeterminate spinner and `ActiveOperation` label during background scans/probes/previews, animated rip percentage (`0.0%`–`100.0%`), elapsed wall-clock timer (`MM:SS`), speed-stabilized ETA, live FPS, speed multiplier (`1.9x`), and severity-colored status message with full hover tooltip. Error Recovery and Undo banners appear directly beneath the tab bar only when active.
- **Collapsible Console Drawer**: Streams real-time engine and transcoder logs into a 500-line ring buffer (`Console Logs (N)`) with one-click `📋 Copy Logs` and `🗑 Clear` buttons.
- **Web Dashboard Telemetry (`src/api/dashboard.rs`)**: Uses hybrid SSE (`/api/events`) and 3-second polling (`GET /api/status`) with a live connection health badge (`LIVE (SSE)`, `POLLING`, or `OFFLINE — Reconnecting...`), active acoustic profile highlighting, and inline loading states.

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
- **Safe Destructive Actions & Single-Step Undo (`Ctrl+Z`)**:
  - Clearing history (`🗑 Clear History`), clearing the job queue (`🗑 Clear Queue`), and resetting defaults (`↺ Reset to Factory Defaults`) all require explicit confirmation via tracked modal dialogs over a backdrop scrim (`render_modal_scrim`).
  - Removing a queue job, clearing the queue, or resetting settings captures an `UndoAction` snapshot and surfaces an inline **Undo Banner (`↩ Undo (Ctrl+Z)`)** in the pinned footer for instant one-click recovery.
- **Non-Blocking Tab Navigation During Rips**: Users can freely switch tabs (e.g., browse `📜 History`, inspect `📋 Job Queue`, or open `❓ Help (F1)`) while a rip runs; only mutating controls are locked.
- **Modal Escape Hatch**: Pressing `Esc` closes the topmost open modal dialog, and the Web Dashboard replaces blocking browser `alert()`/`confirm()` popups with in-page modals and non-blocking toast notifications.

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
- **Extended Pre-Flight Validation Guard (`validate_rip_preflight_ext` in [`src/gui/components/disk_guard.rs`](../src/gui/components/disk_guard.rs))**: Both the Rip and TV Box Sets primary action buttons are disabled with a multi-bullet tooltip listing every unmet prerequisite until:
  1. An optical input drive (`auto` or explicit path) is non-empty.
  2. A Movie Title or TV Show Name is provided (bypassed in 1:1 ISO mode).
  3. Any entered release year is a valid 4-digit year (`1888..=2100`) and any chapter range satisfies `Start Chapter <= End Chapter`.
  4. A destination output directory is specified with sufficient free disk space against `min_free_gb`.
  5. The selected transcoder engine is compatible with the detected disc format and encryption state (e.g., blocking DVD-only `ffmpeg`/`native` on Blu-ray and `handbrake` on AACS-encrypted Blu-ray).
- **Inline Settings Validation & Tool Detection**: Settings validates webhook URLs live via `validate_safe_http_url` and displays `✓ Found` / `⚠️ Not found` badges for configured external binaries (`HandBrakeCLI`, `makemkvcon`).
- **Safe Keyboard Accelerator Guards**: Pressing `Enter` never starts a rip while typing in any text field (`!ctx.wants_keyboard_input()`), while a modal is open, or on non-Rip tabs.
- **Automatic Incompatible-Engine Reconciliation**: Inserting a Blu-ray while a DVD-only engine (`ffmpeg` or `native`) is selected automatically switches the engine to `auto` and surfaces an explanatory banner notice.
- **Cached Free Disk Space Gauge & Recovery Action**: Displays a color-coded disk gauge (`10 GB` estimated for DVD, `45 GB` for Blu-ray) with a direct **`📂 Change Folder`** button when critically low, and enforces `check_disk_space_guard` ([`src/infrastructure/storage/disk_guard.rs`](../src/infrastructure/storage/disk_guard.rs)) before ripping starts.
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
- **Simple vs. Advanced Mode Toggle (Persisted)**: Novices stay in `✨ Simple Mode` (drive, title, destination, profile, MKV toggle, and `➕ Add to Queue`), while power users toggle `🛠️ Advanced Mode` (`Ctrl + Shift + A`) for collapsible Video/Audio/Subtitles/Pro Pipeline sections. Mode preference, recent folders, and recent searches persist to `config.toml`.
- **Keyboard Accelerators (`src/gui/mod.rs`)**:
  - `Ctrl + 1 .. 6`: Switch between Rip, TV Box Sets, Job Queue, Benchmark, History, and Settings tabs
  - `Ctrl + R` / `Enter`: Start Rip on the Rip tab (when not typing in a field and pre-flight checks pass)
  - `Esc`: Dismiss topmost modal or prompt to cancel active rip
  - `F5`: Re-scan optical drive for inserted media
  - `Ctrl + F`: Match title online (Rip/TV tabs) or focus record filter (History tab)
  - `Ctrl + O`: Open destination folder
  - `Ctrl + B`: Browse destination directory
  - `Ctrl + Q`: Add current disc configuration to the Job Queue
  - `Ctrl + Z`: Undo most recent queue removal or settings reset
  - `Ctrl + Shift + A`: Toggle Simple / Advanced Mode
  - `F1`: Open searchable Help & Keyboard Shortcuts guide (available even while ripping)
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
- **Inline Error Recovery Banner (`src/gui/diagnostics.rs` & `status_banner.rs`)**: Translates raw backend/engine error strings via `translate_error_message` into plain-language headlines, explanations, constructive suggestions, collapsible technical details, and one-click recovery buttons (`✨ Switch Engine to Auto`, `📂 Choose Another Folder`, `⚙️ Open Settings`, `📋 View Console Logs`, `🔍 Re-Scan Drive`).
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
- **Searchable `❓ Help (F1)` Modal (`src/gui/components/dialogs.rs`)**: Always accessible from the top-right header or via `F1` (even while ripping), featuring a live search box filtering **Task-Oriented Guides**, **Keyboard Shortcuts**, **Plain-English Glossary**, and **Troubleshooting FAQ**.
- **About Diagnostics & Tool Detection**: `ℹ️ About` displays detected external tool availability (`FFmpeg`, `HandBrakeCLI`, `MakeMKV`, `Tesseract OCR`) with a **`📋 Copy Diagnostics`** button for troubleshooting.
- **Inline `❓` Help Badges & Tooltips**: Technical controls (Auto BoxSet, Fast-Spool, LUFS target, Disk Guard, Webhooks) include visible `❓` inline help icons alongside rich hover tooltips.
- **Interactive API Docs & Web Help**: Daemon mode serves interactive OpenAPI docs at `GET /docs` (linked directly from the Web Dashboard header alongside a collapsible `❓ Quick Help` panel) and OpenAPI JSON at `GET /api/openapi.json`; terminal users can run `dvd-ripper --help`. See also the [Desktop GUI Guide](GUI_GUIDE.md) and [Documentation Index](README.md).
