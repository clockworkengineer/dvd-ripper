# Configuration Guide - `dvd-ripper`

`dvd-ripper` can be configured via command-line arguments, environment variables, or a persistent flat TOML configuration file (`dvd-ripper.toml` or `~/.dvd-ripper/config.toml`) backed by `AppConfig` in [`src/config.rs`](../src/config.rs).

---

## 1. Configuration Priority Order

When resolving runtime parameters, `dvd-ripper` applies configuration in the following precedence order:

1. **Command-Line Arguments (Highest Priority)**: Any explicit CLI flag overrides all configuration files.
2. **Custom TOML Config File**: File passed via `-c` / `--config <PATH>`.
3. **Local TOML Config File**: `./dvd-ripper.toml` in the current working directory.
4. **User Home TOML Config File**: `~/.dvd-ripper/config.toml` (`%USERPROFILE%\.dvd-ripper\config.toml` on Windows).
5. **Built-in Canonical Defaults (Lowest Priority)**: Shared constants defined in [`src/domain/defaults.rs`](../src/domain/defaults.rs).

> [!NOTE]
> `AppConfig` uses **flat top-level TOML keys** (do **not** wrap keys in a `[settings]` table). All `AppConfig` fields are optional; omitted keys fall back to canonical defaults.

---

## 2. Complete TOML Configuration Reference (`dvd-ripper.toml`)

Below is the complete set of all `AppConfig` keys supported by [`src/config.rs`](../src/config.rs) (also provided in [`dvd-ripper.toml.example`](../dvd-ripper.toml.example)):

```toml
# ==============================================================================
# DVD-RIPPER CONFIGURATION SPECIFICATION (v0.5.0)
# ==============================================================================

# --- Storage & Media Taxonomy ---
# Base destination directory (movies route to films_dir; TV shows route to tv_dir)
out_dir = "Films"
# Subfolder name for Movie / Film rips (default: "Films")
films_dir = "Films"
# Subfolder name for TV Series rips (default: "TV")
tv_dir = "TV"
# Secondary fallback directory if primary storage drops below min_free_gb
# fallback_out_dir = "E:\\BackupMedia"
# Minimum free disk space threshold in GB before starting a rip (default: 10)
min_free_gb = 10

# --- Ripping Engines & External Binaries ---
# Engine: "auto", "ffmpeg", "native", "handbrake", "makemkv", or "makemkv+ffmpeg"
engine = "auto"
# Custom path to HandBrakeCLI (also accepts alias: handbrake_path)
handbrake = "HandBrakeCLI"
# Custom path to MakeMKV CLI (also accepts alias: makemkv_path)
makemkv = "makemkvcon"

# --- Video Encoding, Containers & Pro Pipeline ---
# Video codec: "h264", "hevc", "av1", or "copy" (default: "h264")
codec = "h264"
# Quality profile: "standard", "archival", "plex", or "mobile" (default: "standard")
profile = "standard"
# FFmpeg CPU speed preset: "ultrafast", "superfast", "veryfast", "fast", "medium"
preset = "veryfast"
# Custom Constant Rate Factor (0..51) overriding profile defaults
# crf = 20
# 1:1 bit-exact raw ISO disc dump mode (default: false)
iso = false
# Single-pass dual output: archival master + compressed streaming copy (default: false)
dual_output = false
# Fault-tolerant demuxing for scratched discs & ARccOS traps (default: true)
ignore_errors = true
# Motion-adaptive video deinterlacing (default: false)
deinterlace = false
# Deinterlacing algorithm: "bwdif" (default), "yadif", or "w3fdif"
deinterlace_algo = "bwdif"
# 3D spatial/temporal denoising filter hqdn3d (default: false)
denoise = false
# Automatic black-bar crop detection (-vf cropdetect) (default: false)
auto_crop = false
# Inverse Telecine / IVTC (-vf fieldmatch,yadif,decimate) (default: false)
detelecine = false
# HDR-to-SDR tonemapping curve: "mobius", "hable", or "reinhard"
# tonemap = "mobius"

# --- Audio, Subtitles & OCR ---
# Specific 1-based audio stream index to extract
# audio_track = 1
# EBU R128 loudness target in LUFS (integer, e.g. -16, -14, -23)
# norm_target = -16
# Channel downmix matrix: "stereo", "dolphylogic", "headphone", "mono"
# audio_downmix = "stereo"
# Hard-burn subtitle overlay onto video frames (default: false)
sub_burnin = false
# Extract forced-only subtitle streams (default: false)
sub_forced_only = false
# Export standalone external .<ocr_lang>.srt sidecar (default: false)
sub_external_srt = false
# Flag subtitle stream as default in container (default: false)
sub_default = false
# Run Tesseract OCR on DVD bitmap subtitles to produce .srt sidecars (default: false)
ocr = false
# ISO-639-2 language code for OCR transcription (default: "eng")
ocr_lang = "eng"
# Custom path to Tesseract OCR executable (default: "tesseract")
tesseract = "tesseract"

# --- Batch Queue, Spooling & Optical Hardware ---
# Fast-spool optical disc to local SSD (.spool/<job_id>/spooled_disc.iso) before encoding
spool = false
# Number of sector-level read retries during 1:1 ISO rescue (default: 2)
sector_retries = 2
# Optical drive acoustic / spindle speed profile: "silent", "balanced", or "turbo"
acoustic_profile = "balanced"
# Cumulative episode tracking across multi-disc TV box sets (default: false)
auto_boxset = false
# Suppress optical tray ejection upon completion (default: false)
no_eject = false
# Delay in seconds before auto-closing tray after ejection
# eject_autoclose = 15
# Issue optical drive motor spindown signal upon completion (default: false)
spindown = false

# --- Multi-Drive Daemon Pool, Telemetry & Media Servers ---
# Comma-separated optical drive paths for daemon pooling (e.g. "D:,E:" or "/dev/sr0,/dev/sr1")
# drive_pool = "D:,E:"
# Automatically identify and rip discs upon insertion in daemon mode (default: false)
auto_rip = false
# Bearer token API key protecting REST API endpoints
# api_key = "secret_api_key_123"
# MQTT 3.1.1 broker host:port (no mqtt:// prefix) for Home Assistant auto-discovery
# mqtt_broker = "192.168.1.50:1883"
# Webhook notification URL (Discord, Slack, Telegram, Ntfy, Gotify)
# webhook_url = "https://discord.com/api/webhooks/YOUR_WEBHOOK_ID/YOUR_WEBHOOK_TOKEN"
# Direct Media Server library refresh integrations
# plex_url = "http://192.168.1.100:32400"
# plex_token = "YOUR_PLEX_TOKEN"
# jellyfin_url = "http://192.168.1.100:8096"
# jellyfin_key = "YOUR_JELLYFIN_KEY"
# emby_url = "http://192.168.1.100:8096"
# emby_key = "YOUR_EMBY_KEY"

# --- Sidecars, Audit Logging, Hooks & Retention ---
# Generate FIPS 180-4 SHA-256 sidecar (.<ext>.sha256) (default: false)
checksum = false
# Comma-separated custom tags embedded in .nfo XML sidecars
# tags = "Archival,Remaster"
# Path to JSON-Lines structured audit event log
# audit_log = "rip_audit.jsonl"
# Custom "PATTERN:REPLACEMENT" rule applied before volume label normalization
# label_regex_replace = "_: "
# Purge rip history records older than N days
# auto_cleanup_days = 30
# External post-processing script executable invoked upon completion
# post_script = "/usr/local/bin/post_rip_handler.sh"

# --- Diagnostic File Logging (GUI) ---
# Write runtime logs to disk in Desktop GUI mode (default: false)
file_log_enabled = false
# Custom plain-text log file path (default: ~/.dvd-ripper/dvd-ripper.log)
# log_file = "~/.dvd-ripper/dvd-ripper.log"

# --- Auto-Persisted Desktop GUI Preferences & Window Geometry ---
# Managed automatically by the Desktop GUI on mode toggle, search, resize, move, or exit.
# simple_mode = true
# recent_out_dirs = ["C:\\Videos\\DVD Rips"]
# recent_searches = ["The Matrix", "Inception"]
# window_pos_x = 120.0
# window_pos_y = 80.0
# window_width = 860.0
# window_height = 660.0
# window_maximized = false
# [subwindow_rects]
# "❓ Help & Keyboard Shortcuts Guide" = [160.0, 120.0, 540.0, 420.0]
```

> [!TIP]
> Notice that `file_log_enabled` defaults to **`false`** and `ignore_errors` defaults to **`true`**. To disable fault-tolerant demuxing explicitly, set `ignore_errors = false` in your TOML configuration. Loaded values are clamped by `AppConfig::sanitize_bounds()`, and on Unix systems `load_config` logs a security warning if `~/.dvd-ripper/config.toml` has group/world permissions (`mode & 0o077 != 0`).

---

## 3. Environment Variables

| Variable | Purpose |
|---|---|
| `TMDB_API_KEY` | Enables TMDB as the primary metadata lookup provider ahead of OMDb and IMDb Suggest (see [Metadata & Disc Caching](METADATA_AND_DISC_CACHING.md)). |
| `OMDB_API_KEY` | Custom OMDb API key override for movie/series metadata and poster resolution. |
| `FFMPEG` | Overrides the `ffmpeg` binary path used by the REST API `/api/thumbnail` handler. |

---

## 4. Common Command-Line Overrides

Every key in `AppConfig` (except GUI-only geometry and `file_log_enabled`/`log_file`) has a corresponding CLI flag. Remember that `[INPUT]` is **positional** (passed directly without an option flag):

| Argument / Flag | Short / Alias | Default | Description |
|---|---|---|---|
| `[INPUT]` | *(positional)* | `auto` | Input optical drive, mount point, ISO image, or `auto`. |
| `--output <PATH>` | `-o` | *None* | Explicit destination file path. |
| `--out-dir <PATH>` | `-d` | `Films` | Base output folder directory. |
| `--films-dir <NAME>` | | `Films` | Subfolder name for Movie rips. |
| `--tv-dir <NAME>` | | `TV` | Subfolder name for TV Series rips. |
| `--config <PATH>` | `-c` | *Auto* | Path to a custom TOML configuration file. |
| `--engine <ENGINE>` | | `auto` | Engine: `auto`, `ffmpeg`, `native`, `handbrake`, `makemkv`, or `makemkv+ffmpeg`. |
| `--handbrake <PATH>` | `--handbrake-path` | `HandBrakeCLI` | Custom executable path to `HandBrakeCLI`. |
| `--makemkv <PATH>` | `--makemkv-path` | `makemkvcon` | Custom executable path to MakeMKV `makemkvcon`. |
| `--codec <CODEC>` | | `h264` | Video codec (`h264`, `hevc`, `av1`, `copy`). |
| `--profile <PROFILE>` | | `standard` | Transcoding profile (`standard`, `archival`, `plex`, `mobile`). |
| `--preset <PRESET>` | | `veryfast` | FFmpeg CPU speed preset (`ultrafast`, `superfast`, `veryfast`, `fast`, `medium`). |
| `--crf <0..51>` | | *Profile* | Custom Constant Rate Factor quality override. |
| `--auto-crop` | | `false` | Automatic letterbox/pillarbox crop detection. |
| `--detelecine` | `--ivtc` | `false` | Inverse Telecine (`fieldmatch,yadif,decimate`). |
| `--spool` | | `false` | Fast-spool optical disc to SSD before encoding. |
| `--sector-retries <N>` | | `2` | Sector read retries during 1:1 ISO rescue. |
| `--drive-pool <CSV>` | `--drives` | *None* | Comma-separated drives for multi-drive daemon pooling. |

For the complete list of all CLI flags and examples, see the [CLI User Manual & Command Reference](CLI_GUIDE.md).

---

## 5. Post-Processing Script Hooks

When `--post-script <PATH>` or `post_script = "..."` is configured, `dvd-ripper` executes the script upon successful rip completion with the following environment variables injected:

- `DVD_OUTPUT_PATH`: Absolute path of the newly ripped media file (e.g., `/media/Films/Aliens (1986)/Aliens (1986).mkv`).
- `DVD_TITLE`: Title name of the media entry (e.g., `Aliens`).
- `DVD_MEDIA_TYPE`: Media classification (`Movie` or `TV Series`).
- `DVD_YEAR`: Release year (e.g., `1986`, when known).

```bash
#!/usr/bin/env bash
echo "New backup created: $DVD_TITLE ($DVD_YEAR)"
echo "File path: $DVD_OUTPUT_PATH"
notify-send "DVD Ripper" "Backup completed for $DVD_TITLE"
```

See [Post-Processing Pipeline](POST_PROCESSING_PIPELINE.md) for all 8 post-processing stages (`artwork`, `nfo`, `checksum`, `audit_log`, `history_purge`, `script_hook`, `media_server`, and `tray_eject`).

---

## 6. Related Guides

- [CLI User Manual & Command Reference](CLI_GUIDE.md)
- [Daemon Appliance Mode](DAEMON_APPLIANCE_MODE.md)
- [Notifications & Smart Home](NOTIFICATIONS_AND_SMART_HOME.md)
- [Docker Deployment Guide](DOCKER_DEPLOYMENT.md)
- [Documentation Index](README.md)
