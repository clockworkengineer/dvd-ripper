# DVD Ripper (`dvd-ripper`) 

[![CI](https://github.com/clockworkengineer/dvd-ripper/actions/workflows/ci.yml/badge.svg)](https://github.com/clockworkengineer/dvd-ripper/actions/workflows/ci.yml)
[![Release](https://github.com/clockworkengineer/dvd-ripper/actions/workflows/release.yml/badge.svg)](https://github.com/clockworkengineer/dvd-ripper/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2024%20Edition-orange.svg?logo=rust)](https://www.rust-lang.org)
[![Docker](https://img.shields.io/badge/Docker-Ready-2496ED.svg?logo=docker&logoColor=white)](Dockerfile)

A fast, portable **DVD, Blu-ray (`BDMV`/AACS), and Audio CD** backup utility written in Rust featuring both a **Portable Native Desktop GUI** (powered by [`eframe`/`egui`](https://github.com/emilk/egui), engineered around Jakob Nielsen's 10 Usability Heuristics) and a full **Command Line Interface (CLI) & Headless Daemon Appliance**.

`dvd-ripper` supports 5 ripping/transcoding engines (`auto`, `ffmpeg`, `native`, `handbrake`, `makemkv`, `makemkv+ffmpeg`), automatically detects optical disc formats and encryption, queries online metadata APIs (TMDB / OMDb / IMDb / TVMaze) for movies and multi-episode TV box sets, organizes Plex/Jellyfin/Emby folder hierarchies, and streams live progress, error recovery diagnostics, and logs across both the desktop GUI and a zero-dependency embedded Web Dashboard. See the [Documentation Hub](docs/README.md) (including [Security Hardening & Threat Model](docs/SECURITY_HARDENING_AND_THREAT_MODEL.md), [GUI Diagnostics & Error Recovery](docs/GUI_DIAGNOSTICS_AND_ERROR_RECOVERY.md), and [Release & Distribution Guide](docs/RELEASE_AND_DISTRIBUTION_GUIDE.md)).

---

## 🌟 Key Features

- **Multi-Engine Ripping Suite & Auto-Fallback**: Dynamic support for 5 extraction engines (`--engine auto|ffmpeg|native|handbrake|makemkv|makemkv+ffmpeg`):
  - **FFmpeg**: Standard transcoding with hardware acceleration and audio/video filters.
  - **Native Rust IFO Extractor**: Direct 2048-byte sector Program Chain (`VTS_PGCITI`) extraction in pure Rust with `.BUP` backup recovery, completely bypassing FFmpeg demuxer bugs.
  - **HandBrakeCLI**: High-efficiency AV1/HEVC encoding and motion-adaptive decombing via `libdvdnav`.
  - **MakeMKV Robot Mode**: Lossless bit-for-bit remuxing to `.mkv` with optical drive bus key decryption (AACS, BD+, CSS).
  - **MakeMKV + FFmpeg Two-Stage Pipeline**: Two-stage decrypt-and-compress pass combining MakeMKV hardware decryption to a temporary file with FFmpeg modern video compression (H.264/HEVC/AV1) into compact output files (~1.2 GB).
  - **Auto-Fallback Priority Cascade**: Intelligent automatic recovery ($\text{FFmpeg} \to \text{Native IFO} \to \text{HandBrake} \to \text{MakeMKV / MakeMKV+FFmpeg}$) on bad-sector or demuxer errors.
- **Optical Drive Acoustic & Thermal Supervisor**: Active SCSI speed negotiation (`--acoustic-profile silent|balanced|turbo`) for whisper-quiet living-room ripping (4x / ~5,540 KB/s) or maximum archival throughput (16x+), backed by focus-coil thermal rest pauses (200–1000ms) on damaged sectors to prevent optical head burnout.
- **Single-Pass Dual-Output Engine (StreamTee)**: Concurrent dual-pipe multiplexer (`--dual-output`) producing both a bit-for-bit archival master (`.mkv`/`.iso`) and a lightweight transcoded streaming file (`.mp4`) in a single read pass, cutting optical drive wear and laser exposure by 50%.
- **Cadence-Aware 3:2 Pulldown IVTC Pipeline**: Advanced cadence detection examining MPEG-2 Repeat First Field (`RFF`), Top Field First (`TFF`), and progressive sequence flags to perform lossless inverse telecine (`--detelecine`, `fieldmatch + decimate`), restoring native 23.976p film without cadence judder.
- **Disc Rosetta Stone Registry**: Deterministic 128-bit optical volume fingerprinting (`compute_optical_rosetta_hash`) with offline canonical metadata caching, instantly bypassing multi-hundred playlist decoy traps (Lionsgate, Disney) in 0.001 seconds without scanning.
- **Autonomous Robotic Homelab Appliance**: Autonomous optical media arrival monitor (`PollingMediaMonitor`) detecting tray load transitions, triggering end-to-end rip/eject lifecycles, and posting rich Discord embed cards and Telegram HTML alerts with poster art and duration stats.
- **Smart Subtitle Palette (CLUT) Normalizer & Text Cleaner**: Automatically detects corrupted, transparent, or low-contrast IFO Color Lookup Tables and normalizes them to broadcast-standard high contrast (`#FFFFFF` text, black border), while cleaning OCR scanning ambiguities (quotes, em-dashes, pronoun misreads).
- **Universal Embedded Web Dashboard & Live Remote Controller**: Zero-dependency responsive mobile/desktop web console (`http://localhost:8080/dashboard`) with live Server-Sent Events (SSE) telemetry, one-click acoustic profile switching (`POST /api/acoustic`), tray ejection, and title candidate selection.
- **Sony ARccOS & Copy-Protection Bad Sector Resilience**: Automatically detects damaged or intentionally corrupted root `VIDEO_TS.IFO` structures, recovering via `.BUP` backup tables or direct `VTS_xx_0` title probing, with sector-by-sector stepping across unreferenced gap traps.
- **1:1 Archival ISO Disc Dump**: Bit-exact optical disc imaging (`--iso`) with sector-by-sector copying, dynamic progress tracking, and zero quality loss.
- **Multi-Disc TV Box Set Auto-Stitching**: Automatically calculates cumulative episode numbering (`S01E01–E04` -> `S01E05–E08`) across multi-disc TV show season box sets (`--auto-boxset`) using persistent local state tracking (`~/.dvd-ripper/boxsets.json`).
- **Video Deinterlacing & Denoising Quality Suite**: Eliminates motion comb artifacts on 480i/576i DVD streams using motion-adaptive deinterlacing (`--deinterlace`, `--deinterlace-algo bwdif|yadif|w3fdif`) and 3D spatial/temporal noise reduction (`--denoise hqdn3d`).
- **Enterprise Disk Space Guard**: Inspects target partition free disk space (`--min-free-gb 10`) using OS storage APIs before starting rip jobs, preventing incomplete output files or disk exhaustion.
- **Optical Drive Read Speed Benchmark**: Measures raw optical sector throughput (MB/s) and demuxer FPS (`--benchmark`), rating drive performance to diagnose RipLock firmware limits, degraded optics, or bus bottlenecks.
- **Portable Native Desktop GUI**: Pure Rust immediate-mode GUI (`eframe`/`egui`). Zero C++ or WebKit runtime dependencies. Compiles into a single lightweight executable.
- **Embedded Web REST API & Appliance Dashboard**: Built-in HTTP REST API and interactive HTML5 web dashboard (`http://localhost:8080`) providing live appliance status monitoring (`GET /api/status`), box set tracking (`GET /api/boxset`), speed benchmarking (`POST /api/benchmark`), remote ripping control, and optical tray ejection.
- **Headless Auto-Rip Daemon Appliance Mode**: Watcher loop (`--daemon`) that monitors optical drives, automatically detects inserted discs, fetches metadata, triggers smart home alerts, and ejects trays upon completion.
- **Controlled Headless Selection Workflow**: On disc insertion, appliance status transitions to `"Detected - Search Required"` and auto-ripping is paused until the correct movie candidate is searched and selected via CLI flags (`-s`, `--imdb-id`, `--select-index`), terminal prompt, or the Web Dashboard. The **▶ Start Rip** control is safely enabled only when a DVD is present and title selection is complete.
- **Real-Time Cancellation & Progress Tracking**: Real-time FFmpeg progress streaming (0.0% to 100.0%, FPS, Speed) with instant job cancellation support (`POST /api/cancel` / `⏹ Cancel`).
- **Smart Home & Webhook Telemetry Notifications**: Native Home Assistant MQTT reporting (`--mqtt-broker`) and HTTP JSON Webhook notifications (`--webhook-url`) compatible with Discord, Slack, Ntfy, and Telegram.
- **Multi-Drive Concurrent Daemon Pool**: Monitor and rip from multiple optical drives concurrently (`--drive-pool "D:,E:,F:"` or `/dev/sr0,/dev/sr1`) with independent per-drive status tracking and optional unattended auto-ripping (`--auto-rip`).
- **On-the-Fly Subtitle OCR & External .srt Sidecars**: Optical Character Recognition (`--ocr`, `--ocr-lang`, `--tesseract`) converting DVD `dvdsub` bitmap overlays into clean text SubRip (`.srt`) sidecars for universal direct-play across Plex, Jellyfin, and mobile players without server CPU transcoding.
- **Audio & Subtitle Track Stream Selection**: Multi-language audio track extraction (`--all-audio`, `--audio-lang`), subtitle stream extraction (`--subtitles`, `--sub-lang`), and external `.srt` sidecars (`--sub-external-srt`).
- **Output File Overwrite Protection**: Automatic duplicate file collision resolution (`--no-overwrite`) appending incremental numeric suffixes (`Title_1.mpg`, `Title_2.mpg`).
- **Portable Multi-OS Installer**: Built-in installer (`dvd-ripper-installer`) supporting user and system-wide installation, FFmpeg dependency auditing, and system PATH configuration on Windows, Linux, and macOS.
- **Persistent Ripping History**: Tracks all completed and cancelled backup events in a structured `ripping_history.json` database log.
- **TV Series Multi-Episode Ripping & TVMaze Auto-Naming**: Automatically detects individual TV episodes and resolves actual episode titles from the TVMaze API (`TV/<Show Name> (<Year>)/Season <SS>/<Show Name> - S<SS>E<EE> - <Episode Title>.<ext>`), with clean offline fallback.
- **Scratched Disc & Bad-Sector Fault Tolerance**: Automatically applies fault-tolerant demuxing (`--ignore-errors`, `-err_detect ignore_err -fflags +genpts+discardcorrupt`) to navigate past dirty discs, surface scratches, and copy-protection bad sector traps (ARccOS/RipGuard) without crashing.
- **Hardware Acceleration for Next-Gen Codecs (AV1 & HEVC)**: Supports GPU hardware video encoding (`--hwaccel nvenc|qsv|vaapi`) paired with modern video codecs (`--codec hevc|av1`), automatically routing to `hevc_nvenc`, `av1_nvenc`, `hevc_qsv`, `av1_qsv`, `hevc_vaapi`, and `av1_vaapi`.
- **Fast Optical Title Thumbnail Snapshot Generator**: Extracts instant preview thumbnails (`GET /api/thumbnail?title=N`) from optical DVD titles via FFmpeg frame grabs for visual verification prior to ripping.
- **Dual Execution Modes**: Launching without flags opens the native GUI window. Command-line users can pass `--cli`, `--daemon`, or standard CLI arguments for terminal workflows and automation scripts.

---

## 🛠️ Prerequisites & Installation

`dvd-ripper` requires **FFmpeg** and **libdvdcss** (for encrypted DVD decryption).

For detailed platform-specific installation instructions (macOS Homebrew, Linux package managers, Windows Chocolatey/Scoop/Winget), refer to the dedicated guide:
👉 **[FFmpeg & libdvdcss Installation Guide](docs/DEPENDENCIES_INSTALLATION.md)**

---

## 📁 Output Destination Directories

By default, ripped files are output to a sensible user video library location (`%USERPROFILE%\Videos\DVD Rips` on Windows, `~/Videos/DVD Rips` on Linux/macOS) using a clean, Plex/Jellyfin-compatible media hierarchy. Subfolder names default to `Films` and `TV`, and are fully customizable via `--films-dir`, `--tv-dir`, `config.toml`, or the desktop GUI Settings tab:

### 1. Default Directory Structure
- **Movies**: Saved into **`Films/`** (or `<out_dir>/<films-dir>/`).
  - **Path**: `Films/<Movie Title> (<Year>)/<Movie Title> (<Year>).<ext>`
  - **Example**: `Films/Kill Bill Vol. 2 (2004)/Kill Bill Vol. 2 (2004).mpg` (or `.mp4` if re-encoded).

- **TV Series**: Saved into **`TV/`** (or `<out_dir>/<tv-dir>/`) when TV mode (`--tv`) is enabled.
  - **Path**: `TV/<Show Name> (<Year>)/Season <NN>/<Show Name> - S<NN>E<NN>.<ext>`
  - **Example**: `TV/The Office (2005)/Season 01/The Office - S01E01.mpg`

### 2. Sibling Directory Auto-Resolution
The destination resolution engine intelligently routes media without creating awkward duplicate nested subfolders:
- Pointing `--out-dir` to `D:\Media` outputs films to `D:\Media\Films` and TV series to `D:\Media\TV`.
- Pointing `--out-dir` to `D:\Media\Films` keeps films in `D:\Media\Films` and **automatically routes TV series to sibling folder `D:\Media\TV`**.
- Pointing `--out-dir` to `D:\Media\TV` keeps TV series in `D:\Media\TV` and **automatically routes films to sibling folder `D:\Media\Films`**.
- When custom subfolder names are used (e.g. `--films-dir "Movies" --tv-dir "Series"`), sibling resolution automatically harmonizes between `Movies` and `Series`.

### 3. Explicit File Override (`-o` / `--output`)
```bash
dvd-ripper --cli D: -o "D:\Backups\MyMovie.mp4" --transcode
```
*When `-o` is explicitly provided, the specified path is directly honored.*

For full details on folder naming and media server sidecar files, see:  
👉 **[`docs/MEDIA_ORGANIZATION.md`](docs/MEDIA_ORGANIZATION.md)** and **[`docs/CUSTOM_MEDIA_TAXONOMY_AND_NAMING.md`](docs/CUSTOM_MEDIA_TAXONOMY_AND_NAMING.md)**

---

## 📋 Prerequisites

1. **Rust Toolchain**: Rust 2024 edition (`cargo` & `rustc`). Install via [rustup.rs](https://rustup.rs/).
2. **FFmpeg**: Must be installed and available in system `PATH` (or specified via `--ffmpeg <path>`). FFmpeg must be built with DVD reading support (`dvdvideo` demuxer enabled).
3. **OS**: Windows, Linux, or macOS.

---

## 🚀 Installation & Building

### Option 1: Unix One-Line Quick Install (Linux & macOS)

Quickly fetch and install the latest pre-compiled release binary directly into `~/.local/bin`:

```bash
curl -fsSL https://raw.githubusercontent.com/clockworkengineer/dvd-ripper/master/scripts/install.sh | bash
```

### Option 2: Automatic Cross-Platform Installer (Windows, Linux, macOS)

DVD Ripper includes a portable, multi-OS installer (`dvd-ripper-installer`) that handles binary installation, FFmpeg auditing, Windows registry/Unix shell PATH configuration, and Linux systemd/udev service setup:

```bash
# Clone the repository
git clone https://github.com/clockworkengineer/dvd-ripper.git
cd dvd-ripper

# Build the release binaries
cargo build --release

# Run the installer (User mode by default)
cargo run --bin dvd-ripper-installer
```

#### Installer CLI Options:
```text
Usage: dvd-ripper-installer [OPTIONS]

Options:
      --system     Install system-wide (requires Administrator / root privileges)
      --user       Install for current user (default: %LOCALAPPDATA%\dvd-ripper\bin or ~/.local/bin)
  -d, --dir <DIR>  Custom target installation directory
  -u, --uninstall  Uninstall DVD Ripper from system
      --service    Install Linux systemd service and udev rules (Linux system-wide mode)
  -y, --yes        Non-interactive mode (automatically answer yes to prompts)
```

### Option 3: Docker & NAS Appliance (Unraid, TrueNAS, Synology)

Deploy `dvd-ripper` in automated daemon mode on your home server or NAS with optical drive passthrough:

```bash
# Launch via Docker Compose
docker compose up -d
```

Or run directly via Docker CLI:
```bash
docker run -d \
  --name dvd-ripper \
  --restart unless-stopped \
  --device /dev/sr0:/dev/sr0 \
  -v /path/to/media:/output \
  -v /path/to/config:/config \
  ghcr.io/clockworkengineer/dvd-ripper:latest
```

### Option 4: Direct Binary Execution

The compiled single executable will be saved at `target/release/dvd-ripper.exe` (or `target/release/dvd-ripper` on Linux/macOS). You can run or move this binary directly.

---

## 🖥️ Usage

### 1. Graphical User Interface (GUI Mode)

Running `dvd-ripper` without flags (or via `cargo run`) launches the portable desktop GUI:

```bash
cargo run
```

Or double-click `dvd-ripper.exe`.

#### GUI Features:
- **1. DVD Drive & Detection**: Set input drive letter (`D:\`) and click **"🔍 Detect DVD"** for async metadata lookup.
- **2. Media Metadata & Mode Settings**: Toggle **🎬 Movie Mode** or **📺 TV Series Mode**. Configure Show Name, Season #, Starting Episode #, Audio Track Languages, Subtitle Languages, Webhook Notifications, and **Batch Rip All Episodes**.
- **3. Ripping Process**: Click **▶ Batch Rip All Episodes** or **▶ Start Rip**. Monitor animated progress, percentage, FPS, and speed per episode.
- **4. Persistent Ripping History**: View and clear past rip records saved in `ripping_history.json`.
- **5. Log Console**: Scrollable live stream of FFmpeg output logs.

---

## 🌐 Embedded Web REST API Dashboard

When running in Daemon appliance mode (`--daemon`), an embedded web server launches on port `8080` (`http://localhost:8080`):

| Method | Endpoint | Description |
|---|---|---|
| `GET` | `/` or `/dashboard` | Serves the zero-dependency interactive HTML5 Web Dashboard |
| `GET` | `/docs` & `/api/openapi.json` | Interactive RapiDoc UI and OpenAPI 3.0 JSON specification |
| `GET` | `/api/status` & `/api/pool/status` | Live drive status (`DriveStatusInfo`) and multi-drive pool state (`{"drives": [...], "count": N}`) |
| `GET` | `/api/events` & `/metrics` | Server-Sent Events (SSE) status stream and Prometheus exposition metrics |
| `GET` | `/api/search?q=<QUERY>` | Queries OMDb/TMDB/IMDb candidates |
| `POST` | `/api/select` & `/api/rip` | Selects metadata candidate (`imdb_id`) and triggers Movie/TV or ISO (`iso: true`) rip |
| `POST` | `/api/cancel`, `/api/eject`, `/api/acoustic` | Cancels active rip(s), ejects tray, or switches drive acoustic speed profile |
| `GET/POST` | `/api/queue/*`, `/api/history`, `/api/boxset`, `/api/benchmark`, `/api/thumbnail`, `/api/health` | Batch queue, ripping history, TV box sets, drive benchmark, frame thumbnails, and health probes |

See **[`docs/API_REFERENCE.md`](docs/API_REFERENCE.md)** for complete request/response schemas and authentication details.

---

### 3. Command Line Interface (CLI Mode)

To run in terminal mode, pass `--cli` or standard command line arguments:

```bash
# Basic rip from drive D:\ (auto-detects title based on running time / duration)
cargo run -- --cli D:\

# Interactive IMDb search and candidate selection in terminal:
cargo run -- --cli -s "Kill Bill"

# Directly specify candidate by IMDb ID:
cargo run -- --cli --imdb-id tt0266697
```

#### Command Line Syntax & Common Options:

```text
Usage: dvd-ripper [OPTIONS] [INPUT]

Arguments:
  [INPUT]  DVD/Blu-ray drive letter, device path, ISO image, or VIDEO_TS/BDMV folder [default: auto]

Options:
  -o, --output <OUTPUT>            Custom output file path
  -d, --out-dir <OUT_DIR>          Destination directory for ripped output [default: Films]
      --films-dir <FILMS_DIR>      Custom subfolder name for Movies/Films [default: Films]
      --tv-dir <TV_DIR>            Custom subfolder name for TV Series [default: TV]
  -t, --title <TITLE>              Specific title number to rip (0 = auto-detect) [default: 0]
  -c, --config <PATH>              Custom TOML configuration file path
      --engine <ENGINE>            auto | ffmpeg | native | handbrake | makemkv | makemkv+ffmpeg [default: auto]
      --transcode                  Re-encode video and audio instead of lossless copy
      --mkv                        Output Matroska (.mkv) container
      --iso                        Perform 1:1 archival ISO disc dump with sector rescue
      --codec <CODEC>              h264 | hevc | av1 | copy [default: h264]
      --profile <PROFILE>          standard | archival | plex | mobile [default: standard]
      --preset <PRESET>            ultrafast | superfast | veryfast | fast | medium [default: veryfast]
      --ffmpeg <FFMPEG>            Custom path to FFmpeg executable [default: ffmpeg]
      --hwaccel <HWACCEL>          Hardware acceleration mode (copy, v4l2m2m, vaapi, nvenc, qsv) [default: copy]
      --cli                        Force command-line interface mode instead of GUI
      --daemon                     Run as a headless embedded appliance daemon watching optical drives
      --drive-pool, --drives <CSV> Comma-separated optical drives for concurrent daemon monitoring
      --auto-rip                   Automatically identify metadata and start ripping upon disc insertion
  -s, --search <QUERY>             Search query term for OMDb/TMDB/IMDb metadata candidates
      --imdb-id <IMDB_ID>          Select specific IMDb ID directly (e.g. tt0090605)
      --select-index <INDEX>       Select 1-based candidate index directly from search results
      --mqtt-broker <ADDR>         MQTT broker address (host:port, e.g. 192.168.1.50:1883)
      --webhook-url <URL>          HTTP Webhook URL (Discord/Slack/Ntfy/Gotify) for JSON notifications
      --tv                         Enable TV series disc ripping mode
      --season <SEASON>            Season number for TV series mode [default: 1]
      --start-episode <EPISODE>    Starting episode number for first detected title [default: 1]
      --end-episode <EPISODE>      Optional inclusive ending episode number
      --all-episodes               Batch rip all detected TV episode titles sequentially
      --auto-boxset                Track cumulative episodes across multi-disc season box sets
      --all-audio                  Include all audio tracks in output
      --audio-lang <LANG>          Preferred audio track language code (e.g. eng, fre, spa)
      --subtitles                  Extract subtitle tracks into output container
      --sub-lang <LANG>            Preferred subtitle language code (e.g. eng, fre, spa)
      --sub-external-srt           Save extracted subtitle stream as a standalone .srt sidecar
      --ocr                        Convert DVD bitmap subtitles to .srt via Tesseract OCR
      --ocr-lang <LANG>            ISO-639-2 OCR language code [default: eng]
      --tesseract <PATH>           Path to Tesseract OCR executable [default: tesseract]
      --no-overwrite               Auto-append numeric suffixes instead of overwriting existing files
  -h, --help                       Print help information
  -V, --version                    Print version
```

See **[`docs/CLI_GUIDE.md`](docs/CLI_GUIDE.md)** for the full flag reference (chapters, angles, `--auto-crop`, `--detelecine`/`--ivtc`, `--crf`, `--spool`, `--sector-retries`, `--rip-extras`, `--checksum`, `--nfo`, `--audit-log`, and media server flags).

---

## 💡 CLI Examples

### 1. Batch Rip TV Series Disc with Subtitles & All Audio Tracks
Automatically detects all episode titles on the disc, maps all audio tracks and English subtitles, and rips them to `TV/`:
```bash
dvd-ripper.exe --cli D: --tv --season 1 --all-episodes --all-audio --subtitles --sub-lang eng
```

### 2. Multi-Drive Concurrent Daemon Pool with Unattended Auto-Rip
Monitors multiple optical drives concurrently, automatically rip discs upon insertion, and manages drives in parallel:
```bash
dvd-ripper.exe --daemon D:\ --drive-pool "D:,E:,F:" --auto-rip
```

### 3. Rip Movie with On-the-Fly Subtitle OCR (.srt Sidecar)
Extracts DVD bitmap subtitles and runs Tesseract OCR to produce a universally playable `.srt` text sidecar:
```bash
dvd-ripper.exe --cli D: --ocr --ocr-lang eng
```

### 4. Headless Daemon Watcher with Smart Home Telemetry & Webhook Alerts
Monitors drive D:\ for disc insertions, awaits movie selection, posts notifications to Discord webhook, and ejects disc when finished:
```bash
dvd-ripper.exe --daemon D:\ --webhook-url https://discord.com/api/webhooks/... --mqtt-broker 192.168.1.50:1883
```

### 5. Interactive IMDb Search Selection in Headless CLI Mode
Searches IMDb candidates for "Kill Bill", prompts terminal selection, and rips chosen movie:
```bash
dvd-ripper.exe --cli D: -s "Kill Bill"
```

### 6. Transcode TV Episodes with NVENC Hardware Acceleration
Re-encodes TV episodes using NVIDIA NVENC hardware acceleration:
```bash
dvd-ripper.exe --cli D: --tv --season 1 --all-episodes --transcode --hwaccel nvenc --preset fast
```

---

## 🏗️ Project Architecture (Clean & SOLID)

```text
src/
├── lib.rs          - Library root, AppInitializer, AppContainer & AppContainerBuilder composition root
├── main.rs         - Binary entrypoint dispatching GUI, CLI, and headless daemon modes
├── cli.rs          - Clap CLI schema, EncodingOptions, & EncodingOptionProvider trait
├── config.rs       - Flat TOML AppConfig parser & runtime default merging
├── prelude.rs      - Curated public library prelude for external crate consumers
├── gui/            - Modular Desktop GUI (eframe/egui): state, controller, theme, components/, tabs/
├── api.rs          - Embedded HTTP REST API, SSE (/api/events), OpenAPI 3.0, RapiDoc (/docs), & /metrics
├── daemon.rs       - Multi-drive watcher daemon loop (DaemonDriveWatcher) & auto-rip coordination
│
├── domain/         - Pure domain layer (zero external I/O or OS dependencies)
│   ├── defaults.rs - Single source of truth for canonical CLI/config/domain/GUI defaults
│   ├── entities/   - Domain models (DvdSource, OpticalDiscFormat, DriveStatusInfo, FilmMetadata, RipRecord, JobItem, DvdError)
│   ├── heuristics/ - Business rules (PAL speedup, decoy cluster ranking, TV detection, IVTC cadence)
│   ├── value_objects/ - SanitizedName & filename sanitization rules
│   ├── naming.rs   - Plex/Jellyfin naming taxonomy & sibling folder resolution math
│   └── ports/      - Abstract port traits & centralized test doubles (testing.rs)
│
├── application/    - Application use cases (orchestrates domain entities & ports)
│   ├── execute_rip_plan.rs - Unified 3-way rip dispatcher shared by CLI, Daemon, API, and GUI
│   ├── lifecycle.rs        - RipLifecycleExecutor (disk guard, notifications, NFO, history)
│   ├── cli_runner.rs       - CliApplicationRunner & CliMetadataResolver
│   ├── probe_disc.rs       - ProbeDiscUseCase & SessionDiscCache
│   ├── rip_single_title.rs - RipSingleTitleUseCase
│   ├── rip_tv_batch.rs     - RipTvBatchUseCase
│   ├── dump_iso.rs         - DumpIsoUseCase
│   ├── dual_output_rip.rs  - DualOutputRipUseCase (StreamTee)
│   └── drive_pool.rs       - DrivePool concurrent drive manager
│
├── infrastructure/ - Concrete infrastructure adapters (implements domain ports)
│   ├── ffmpeg/     - Command builder, disc formats, IVTC detector, pipeline, prober, runner, zero-alloc progress parser, thumbnails
│   ├── optical/    - Binary IFO parser, DVD/Blu-ray/Audio CD analysis, ISO archiver + sector rescue, SCSI controller, platform/{windows,unix,macos}
│   ├── engines/    - TranscoderRegistry, AutoFallback, HandBrakeCLI, MakeMKV, MakeMKV+FFmpeg, Native IFO, supervised process runner
│   ├── metadata/   - TMDB/OMDb/IMDb Suggest & TVMaze clients, disc_cache.json, Rosetta registry
│   ├── storage/    - Disk space guard, fs_util, FIPS 180-4 SHA-256 hash, job_queue, boxset, json_history, nfo_writer, output_paths, TempResource
│   ├── notifications/ - CompositeNotifier, MQTT 3.1.1 + HA discovery, HTTP & rich Discord/Telegram webhooks, Plex/Jellyfin/Emby triggers
│   ├── pipeline/   - Synchronous 128 KB StreamTee & progress bridge
│   ├── post_processors/ - 8-stage PostProcessingPipeline (artwork, NFO, SHA-256 checksum, audit log, history purge, script hook, media server, tray eject)
│   ├── ocr/        - Tesseract OCR service, VobSub/SRT generator, & CLUT normalizer
│   └── system/     - Shared HTTP client/URL validation, process helpers, MutexExt, Win32 FFI, file dialogs, media monitor
│
└── bin/
    └── installer.rs - Portable multi-OS installer binary (dvd-ripper-installer)
```

---

## 📚 Documentation Hub

Browse the complete categorized index of all **50 guides** in **[`docs/README.md`](docs/README.md)**, or jump directly to the most common references:

- 📖 **[CLI User Manual](docs/CLI_GUIDE.md)** & **[Configuration Reference](docs/CONFIGURATION.md)** ([`dvd-ripper.toml.example`](dvd-ripper.toml.example))
- 💻 **[Desktop GUI Guide](docs/GUI_GUIDE.md)** & **[Blu-ray, Audio CD & Multi-Disc Formats](docs/BLURAY_AND_OPTICAL_FORMATS.md)**
- 🚀 **[Ripping Engines](docs/RIPPING_ENGINES.md)**, **[MakeMKV Integration](docs/MAKEMKV_INTEGRATION_GUIDE.md)**, & **[1:1 ISO Archival & Sector Rescue](docs/ISO_ARCHIVAL_AND_SECTOR_RESCUE.md)**
- 🌐 **[REST API Reference](docs/API_REFERENCE.md)**, **[Daemon Appliance Mode](docs/DAEMON_APPLIANCE_MODE.md)**, & **[Docker Deployment](docs/DOCKER_DEPLOYMENT.md)**
- 🔔 **[Notifications & Smart Home (Webhooks / MQTT)](docs/NOTIFICATIONS_AND_SMART_HOME.md)** & **[Post-Processing Pipeline & SHA-256](docs/POST_PROCESSING_PIPELINE.md)**
- 🏗️ **[System Architecture](docs/ARCHITECTURE.md)**, **[Rust Library Guide](docs/LIBRARY_GUIDE.md)**, **[Legacy Migration Guide](docs/MIGRATION_GUIDE.md)**, & **[Contributing](CONTRIBUTING.md)**

---

## 🧪 Testing

Run the full automated test suite (**387 tests: 343 lib unit tests, 4 installer binary tests, 5 CLI integration tests, 15 LSP architecture contract tests, and 20 doc-tests**):
```bash
cargo test --all-features
```
All unit tests use RAII temporary directory guards (`TestTempDir`) and centralized in-memory mock adapters (`VirtualOpticalDrive`, `MockTranscoder`, `InMemoryHistoryRepository`) in `src/domain/ports/testing.rs` so test runs leave zero footprint on disk. See **[`docs/TESTING_AND_COVERAGE.md`](docs/TESTING_AND_COVERAGE.md)** for `cargo-llvm-cov` coverage and Criterion benchmarks (`cargo bench`).

---

## ☕ Support the Project

If you find `dvd-ripper` helpful for backing up your optical media collection, managing home server appliances, or automating your media library workflow, consider supporting ongoing development!

[![Buy Me A Coffee](https://img.shields.io/badge/Buy%20Me%20A%20Coffee-Donate-yellow.svg?style=for-the-badge&logo=buy-me-a-coffee)](https://buymeacoffee.com/roberttizz1)

👉 **[buymeacoffee.com/roberttizz1](https://buymeacoffee.com/roberttizz1)**

Your support helps maintain hardware compatibility, add new features, and keep the project open-source and free for everyone. Thank you!

---

## 📜 License

MIT License or Apache-2.0. Feel free to modify and distribute.
