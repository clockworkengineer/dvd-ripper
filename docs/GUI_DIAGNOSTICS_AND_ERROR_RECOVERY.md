# GUI Diagnostics, Error Recovery & Undo Architecture — `dvd-ripper`

> **Applies to**: `dvd-ripper` `v0.5.0+` (Desktop GUI, `feature = "gui"`)  
> **Companion Guides**: [Desktop GUI Guide](GUI_GUIDE.md) · [UI Usability Heuristics](UI_USABILITY_HEURISTICS.md)

This guide documents the desktop GUI's typed status/diagnostics pipeline, plain-language error recovery banner, single-step Undo buffer, extended pre-flight validation, external tool availability detection, and compact layout tokens introduced in `v0.5.0`.

---

## 1. Typed Status & Operation Model (`src/gui/diagnostics.rs`)

Instead of inferring UI colors or error states by substring-matching status strings, `DvdRipperApp` maintains explicit typed state:

- **`StatusSeverity`**: `Idle`, `Info`, `Busy`, `Success`, `Warning`, `Error`.
  - Drives the header **Drive Status Pill** (`SystemDriveState::Error` activates whenever `status_severity == StatusSeverity::Error`) and telemetry status line coloring.
- **`ActiveOperation`**: Identifies which asynchronous background task is running so the telemetry bar displays an indeterminate spinner and specific label:
  - `ScanningDrive` — *"Scanning optical drive..."*
  - `SearchingMetadata` — *"Searching title metadata..."*
  - `ScanningTvEpisodes` — *"Scanning disc for TV episodes..."*
  - `ProbingAutoCrf` — *"Probing optimal quality (Auto-CRF)..."*
  - `RunningBenchmark` — *"Running 10s drive read benchmark..."*
  - `GeneratingPreview` — *"Generating 10s preview sample..."*
  - `Ripping` — *"Ripping optical disc..."*

---

## 2. Plain-Language Error Translation & One-Click Recovery

Whenever a background worker emits `ProgressEvent::Error`, `DetectionFailed`, or `BenchmarkFailed` (excluding user-initiated cancellations), `DvdRipperApp` translates the raw backend error via `translate_error_message(&str) -> UserFacingError` ([`src/gui/diagnostics.rs`](../src/gui/diagnostics.rs)) and renders the inline **Error Recovery Banner** directly beneath the tab bar (`render_error_recovery_banner` in [`src/gui/components/status_banner.rs`](../src/gui/components/status_banner.rs)).

Each `UserFacingError` contains:
1. **`title`**: Concise plain-language headline.
2. **`explanation`**: Human-readable cause without raw exit codes or stack jargon.
3. **`suggestion`**: Constructive next step(s).
4. **`technical_detail`**: Raw backend diagnostic hidden behind a collapsible **`▸ Technical Details`** toggle.
5. **`recovery_action: Option<RecoveryAction>`**: Optional one-click fix executed by `DvdRipperApp::apply_recovery_action`:

| Raw Error Pattern | Headline | One-Click `RecoveryAction` |
|---|---|---|
| `libdvdcss`, `aacs`, `bd+`, `encrypted`, `css support` | *Encrypted Disc Requires Decryption Support* | `SwitchEngineToAuto` (`✨ Switch Engine to Auto`) |
| `not found`, `no such file`, `cannot find`, `handbrake`, `makemkv`, `ffmpeg` | *Required External Tool Not Found* | `OpenSettings` (`⚙️ Open Settings`) |
| `disk space`, `no space left`, `insufficient` | *Not Enough Free Disk Space* | `BrowseOutputDir` (`📂 Choose Another Folder`) |
| `does not exist`, `no disc`, `drive`, `read error`, `sector`, `arccos` | *Could Not Read Optical Drive or Disc* | `RetryScan` (`🔍 Re-Scan Drive`) |
| `network`, `dns`, `timed out`, `omdb`, `tmdb`, `imdb` | *Online Metadata Lookup Unavailable* | *(Manual title entry — no blocking modal)* |
| *(Any other engine/runtime failure)* | *Operation Stopped Unexpectedly* | `OpenLogs` (`📋 View Console Logs`) |

---

## 3. Single-Step Undo (`Ctrl+Z`) & Destructive Confirmations

Implemented in [`src/gui/state.rs`](../src/gui/state.rs) and [`src/gui/components/dialogs.rs`](../src/gui/components/dialogs.rs):

- **Confirmation Modals with Backdrop Scrim**:
  - Destructive actions (`Cancel Rip`, `Clear History`, `Clear Queue`, `Reset to Factory Defaults`) open tracked `egui::Window` dialogs on `egui::Order::Foreground` above a semi-transparent `render_modal_scrim` backdrop (`egui::Order::Middle`) so background controls cannot be accidentally clicked.
  - `DvdRipperApp::has_open_modal()` suppresses background keyboard accelerators while any modal is open, and `Esc` invokes `close_topmost_modal()`.
- **Single-Step Undo Buffer (`UndoAction`)**:
  - Removing a queue job (`UndoAction::RemovedQueueJob(Box<JobItem>)`), clearing the queue (`UndoAction::ClearedQueue(Vec<JobItem>)`), or resetting settings (`UndoAction::ResetSettings(Box<SettingsSnapshot>)`) stores a reversible snapshot and surfaces an inline **`↩ Undo (Ctrl+Z)`** banner directly beneath the tab bar.
  - Clicking **`↩ Undo (Ctrl+Z)`** or pressing `Ctrl+Z` (when not typing in a text field) calls `DvdRipperApp::perform_undo()` to restore the removed jobs or previous `SettingsSnapshot` and re-persist preferences.

---

## 4. Extended Pre-Flight Validation & Live Tool Detection

- **Extended Pre-Flight Guard (`validate_rip_preflight_ext` in [`src/gui/components/disk_guard.rs`](../src/gui/components/disk_guard.rs))**:
  Used by both `🎬 Rip Disc`, `📺 TV Box Sets`, and keyboard accelerators (`Ctrl+R`, `Enter`, `Ctrl+Q`). Checks:
  1. Non-empty optical drive selection.
  2. Non-empty Movie Title / TV Show Name (bypassed in 1:1 ISO mode).
  3. Valid 4-digit release year (`1888..=2100`) when non-empty.
  4. Valid chapter range (`start_chapter <= end_chapter`) when both are set.
  5. Non-empty destination folder and `cached_free_disk_gb >= min_free_gb`.
  6. Engine compatibility with `OpticalDiscFormat` and `disc_is_encrypted`.
- **Zero-Subprocess Tool Availability Detection (`ToolAvailabilitySnapshot`)**:
  - `is_binary_available` checks explicit file paths or scans `PATH` via `std::env::split_paths` without spawning child processes, gated by `tool_status_dirty` so it never performs per-frame I/O.
  - Surfaced as `✓ Found` / `⚠️ Not found` badges in `⚙️ Settings` and in `ℹ️ About` alongside **`📋 Copy Diagnostics`**.

---

## 5. Compact Layout & Viewport Tokens (`src/gui/theme.rs`)

To keep every tab dense and free of wasted vertical whitespace:
- `theme::apply_compact_style(ctx)` configures tight `item_spacing` (`[6.0, 3.0]`), `button_padding` (`[6.0, 2.5]`), `window_margin` (`6.0`), and `indent` (`14.0`).
- `theme::compact_card(ui, ...)` renders full-width framed cards with `(8.0, 5.0)` inner margins.
- Default window size is `860×660` (minimum `760×520`), and **Progress & Telemetry** + **Console Logs** render directly beneath the active tab content inside `CentralPanel`'s vertical `ScrollArea` (`4px` gap) so there is never an empty void between tab controls and telemetry.
