# DVD Ripper CLI User Manual & Command Reference

`dvd-ripper` provides a feature-complete command-line interface for automated DVD, Blu-ray, and Audio CD ripping, metadata tagging, hardware-accelerated video encoding, multi-disc TV box set batch processing, 1:1 archival ISO dumping with sector rescue, and optical drive diagnostics.

---

## 1. Syntax & Overview

```bash
dvd-ripper [OPTIONS] [INPUT]
```

- **`[INPUT]`** is a **positional argument** (passed directly without a flag) specifying a drive letter, device path, mounted disc folder, ISO image, or `auto` for automatic cross-platform optical drive detection (default: `auto`).
- Launching `dvd-ripper` without arguments opens the graphical desktop utility (when compiled with the default `gui` feature). To execute in headless terminal mode, pass `--cli` (or `--daemon` for the background appliance server).

---

## 2. General, Drive & Diagnostic Options

| Flag / Argument | Short / Alias | Default | Description |
|---|---|---|---|
| `[INPUT]` | *(positional)* | `auto` | Optical drive letter, device path, ISO file, or `auto` for cross-platform drive auto-detection (e.g., `auto`, `D:\`, `/dev/sr0`). |
| `--output <FILE>` | `-o` | *Auto* | Explicit destination file path. Overridden when film details are auto-detected unless explicitly set. |
| `--out-dir <DIR>` | `-d` | `Films` | Base destination directory. Movies are saved into `<out-dir>/<films-dir>/` and TV series into `<out-dir>/<tv-dir>/` with sibling auto-resolution. |
| `--films-dir <NAME>` | | `Films` | Subfolder name for Movie / Film rips within the destination directory. |
| `--tv-dir <NAME>` | | `TV` | Subfolder name for TV Series rips within the destination directory. |
| `--title <NUM>` | `-t` | `0` | Specific optical title track index to rip (e.g., `1`, `2`). `0` auto-detects the main feature title. |
| `--config <PATH>` | `-c` | *Auto* | Path to a custom TOML configuration file (e.g., `dvd-ripper.toml`). |
| `--cli` | | `false` | Force headless command-line execution instead of launching the GUI. |
| `--daemon` | | `false` | Run as a headless appliance daemon watching for optical disc insertion, serving the REST API, Web Dashboard, and telemetry. |
| `--check-protection` | | `false` | Run structural copy protection (CSS/CPPM, Blu-ray AACS) and bad-sector diagnostic analysis on the optical drive and exit. |
| `--benchmark` | | `false` | Execute a 10-second optical drive read throughput diagnostic benchmark (MB/s) and exit. |
| `--acoustic-profile <MODE>` | | `balanced` | Optical drive acoustic noise and spindle speed profile: `silent` (4x), `balanced` (8x), or `turbo` (max). |
| `--spool` | | `false` | Fast-spool optical disc sectors to local disk first (`.spool/<job_id>/spooled_disc.iso`), eject immediately, and transcode from the spooled image. |
| `--sector-retries <N>` | | `2` | Number of sector-level read retries on damaged/scratched optical sectors during 1:1 ISO rescue. |

---

## 3. Ripping Engines & External Binaries

| Flag / Option | Alias | Default | Description |
|---|---|---|---|
| `--engine <ENGINE>` | | `auto` | Optical ripping engine: `auto` (format-aware smart fallback), `ffmpeg`, `native` (pure Rust IFO cell extractor), `handbrake`, `makemkv`, or `makemkv+ffmpeg`. |
| `--ffmpeg <PATH>` | | `ffmpeg` | Custom path to the FFmpeg executable. |
| `--handbrake <PATH>` | `--handbrake-path` | `HandBrakeCLI` | Custom path to the `HandBrakeCLI` executable. |
| `--makemkv <PATH>` | `--makemkv-path` | `makemkvcon` | Custom path to the MakeMKV CLI (`makemkvcon` / `makemkvcon64`) executable. |

See [Ripping Engines](RIPPING_ENGINES.md) and [Blu-ray & Optical Formats](BLURAY_AND_OPTICAL_FORMATS.md) for format-aware engine routing (`DVD-Video`, `Blu-ray BDMV/AACS`, and `Audio CD`).

---

## 4. Video Encoding, Containers & Pro Video Pipeline Options

| Flag / Option | Alias | Default | Description |
|---|---|---|---|
| `--transcode` | | `false` | Re-encode video/audio streams instead of performing a lossless stream copy (auto-enabled when selecting a non-copy codec or transcoding profile). |
| `--mkv` | | `false` | Output in Matroska (`.mkv`) container format to preserve raw bitmap subtitles and multi-track metadata losslessly. |
| `--iso` | | `false` | Create an exact archival 1:1 byte-for-byte ISO disc image without re-encoding (see [ISO Archival & Sector Rescue](ISO_ARCHIVAL_AND_SECTOR_RESCUE.md)). |
| `--dual-output` | | `false` | Simultaneously write a 1:1 lossless archival master and a compressed streaming file in a single disc read pass. |
| `--codec <CODEC>` | | `h264` | Video codec for transcoding: `h264`, `hevc`, `av1`, or `copy`. |
| `--profile <PROFILE>` | | `standard` | Transcoding preset profile: `standard`, `archival`, `plex`, or `mobile`. |
| `--preset <PRESET>` | | `veryfast` | FFmpeg encoder speed preset (e.g., `ultrafast`, `superfast`, `veryfast`, `fast`, `medium`). |
| `--crf <0..51>` | | *Profile default* | Custom Constant Rate Factor (`0..51`) quality target overriding profile defaults. |
| `--target-size-mb <MB>` | | *None* | Target output file size in megabytes (e.g., `1400`) for automatic bitrate calculation. |
| `--hwaccel <MODE>` | | `copy` | Hardware acceleration mode: `copy` (software CPU), `v4l2m2m`, `vaapi`, `nvenc`, or `qsv`. |
| `--hwaccel-fallback` | | `false` | Automatically fall back to software CPU encoding if hardware acceleration initialization fails. |
| `--deinterlace` | | `false` | Apply motion-adaptive video deinterlacing filter (`-vf bwdif`/`yadif`/`w3fdif`) to remove comb artifacts. |
| `--deinterlace-algo <ALGO>` | | `bwdif` | Deinterlacing algorithm: `bwdif` (default), `yadif`, or `w3fdif`. |
| `--detelecine` | `--ivtc` | `false` | Apply Inverse Telecine (`-vf fieldmatch,yadif,decimate`) to restore 29.97fps NTSC telecined video to 23.976fps progressive. |
| `--auto-crop` | | `false` | Automatically detect and crop black letterbox/pillarbox borders (`-vf cropdetect`). |
| `--denoise` | | `false` | Apply 3D spatial/temporal denoising filter (`-vf hqdn3d`). |
| `--tonemap <ALGO>` | | *None* | HDR-to-SDR tonemapping curve (`mobius`, `hable`, `reinhard`). |
| `--ignore-errors` | | `true` | Ignore read errors and discard corrupt packets for scratched discs or copy-protection traps (`-err_detect ignore_err -fflags +genpts+discardcorrupt`). Enabled by default; disable via TOML `ignore_errors = false`. |
| `--chapters` | | `true` | Extract and preserve DVD chapter timestamp markers into output container metadata. |
| `--start-chapter <N>` | | *None* | Starting 1-based chapter index to extract from the selected title (e.g., `--start-chapter 2`). |
| `--end-chapter <N>` | | *None* | Ending 1-based chapter index to extract from the selected title (e.g., `--end-chapter 5`). |
| `--split-chapters` | | `false` | Split chapters into individual output files (or auto-segment monolithic Play-All TV titles by chapter groups). |
| `--angle <N>` | | *None* | Select specific 1-based multi-angle camera track (e.g., `--angle 1`). |
| `--rip-extras` | | `false` | Automatically classify and extract DVD bonus features into Plex/Jellyfin subfolders (`Trailers`, `Deleted Scenes`, `Featurettes`, etc.). |

See [Pro Video Pipeline & Auto-CRF](PRO_VIDEO_PIPELINE_AND_AUTO_CRF.md) for filter chain ordering and chapter/extras heuristics.

---

## 5. Audio, Subtitles & OCR Options

| Flag / Option | Default | Description |
|---|---|---|
| `--all-audio` | `false` | Include all audio tracks from the title in the output container. |
| `--normalize-audio` | `false` | Normalize audio loudness using EBU R128 (`-af loudnorm=I=<TARGET>:TP=-1.5:LRA=11`). |
| `--norm-target <LUFS>` | *None* (CLI fallback: `-16`; GUI default: `-23.0`) | Optional integer LUFS loudness target (`Option<i32>`, clamped to `-70..-5`, e.g., `-16`, `-14`, `-23`). When omitted on the CLI, FFmpeg's pipeline defaults to `-16` LUFS; the Desktop GUI slider defaults to `-23.0` LUFS. |
| `--audio-downmix <MODE>` | *None* | Audio downmix channel matrix (`stereo`, `dolphylogic`, `headphone`, `mono`). |
| `--dual-audio` | `false` | Generate dual audio streams (Track 1: normalized Stereo AAC, Track 2: 5.1 Surround passthrough). |
| `--audio-track <INDEX>` | *None* | Select a specific audio stream track by 1-based index (e.g., `1` for commentary, `2` for 5.1 surround). |
| `--audio-lang <LANG>` | *None* | Preferred audio track language code (e.g., `eng`, `fre`, `spa`). |
| `--auto-audio-pref <LIST>` | *None* | Comma-separated ranked audio language preference list (e.g., `eng,fre,spa`). |
| `--audio-title <TITLE>` | *None* | Custom metadata title tag for the output audio stream (e.g., `"Director's Commentary"`). |
| `--subtitles` | `false` | Extract subtitle tracks from the disc title into the output container. |
| `--sub-lang <LANG>` | *None* | Preferred subtitle track language code (e.g., `eng`, `fre`, `spa`). |
| `--sub-format <FMT>` | *None* (`dvdsub`) | Subtitle codec format: `dvdsub` (raw bitmap) or `subrip`/`srt` (plain text). |
| `--sub-forced-only` | `false` | Extract forced-only subtitle streams (foreign dialogue markers). |
| `--sub-default` | `false` | Flag the extracted subtitle stream as the default track in the output container. |
| `--sub-burnin` | `false` | Hard-burn subtitle text overlay directly onto video frames (`-vf subtitles=...`). |
| `--sub-external-srt` | `false` | Save extracted subtitles as a standalone external `.<ocr-lang>.srt` sidecar file (e.g., `.eng.srt`). |
| `--ocr` | `false` | Enable Tesseract OCR to convert DVD bitmap subtitles into clean UTF-8 `.srt` sidecar files. |
| `--ocr-lang <LANG>` | `eng` | Target ISO-639-2 language code for Tesseract OCR subtitle transcription (e.g., `eng`, `fra`, `deu`, `spa`). |
| `--tesseract <PATH>` | `tesseract` | Custom path to the Tesseract OCR executable. |

---

## 6. Metadata, Sidecars, Post-Processing & Storage Options

| Flag / Option | Short | Default | Description |
|---|---|---|---|
| `--search <QUERY>` | `-s` | *None* | Search query term to query TMDB/OMDb/IMDb metadata candidates. |
| `--imdb-id <ID>` | | *None* | Select a specific IMDb ID directly (e.g., `tt0090605`). |
| `--select-index <N>` | | *None* | Select a 1-based candidate index directly from metadata search results. |
| `--label-regex-replace <PAT>` | | *None* | Custom `"PATTERN:REPLACEMENT"` substitution applied before volume label normalization. |
| `--nfo` | | `false` | Generate Kodi / Plex / Jellyfin XML `<video_stem>.nfo` metadata sidecar files. |
| `--tags <CSV>` | | *None* | Comma-separated custom metadata tags embedded as `<tag>` elements in `.nfo` sidecars. |
| `--checksum` | | `false` | Generate a FIPS 180-4 SHA-256 integrity checksum sidecar (`<file>.<ext>.sha256`) alongside ripped media. |
| `--audit-log <PATH>` | | *None* | Append structured JSON-Lines (`.jsonl`) audit events to the specified file path. |
| `--post-script <PATH>` | | *None* | External executable/script invoked upon rip completion with `DVD_*` environment variables. |
| `--auto-cleanup-days <N>` | | *None* | Retention period in days after which expired `ripping_history.json` entries are automatically purged. |
| `--min-free-gb <GB>` | | `10` | Minimum required free disk space (GB) on the destination partition before ripping. |
| `--fallback-out-dir <DIR>` | | *None* | Secondary fallback output directory used if the primary target lacks `min-free-gb` space. |
| `--no-overwrite` | | `false` | Do not overwrite existing output files; automatically appends incremental numeric suffixes (`_1`, `_2`, ...). |
| `--no-eject` | | `false` | Suppress automatic optical tray ejection upon rip completion. |
| `--eject-autoclose <SECS>` | | *None* | Delay in seconds before automatically closing the optical tray after ejection. |
| `--spindown` | | `false` | Issue an optical drive motor spindown signal upon rip completion. |

See [Post-Processing Pipeline](POST_PROCESSING_PIPELINE.md) and [Metadata & Disc Caching](METADATA_AND_DISC_CACHING.md).

---

## 7. TV Series & Multi-Disc Box Set Options

| Flag / Option | Default | Description |
|---|---|---|
| `--tv` | `false` | Enable TV series disc ripping mode. |
| `--season <N>` | `1` | Season number for TV series mode (e.g., `1` for `Season 01`). |
| `--start-episode <N>` | `1` | Starting episode number for the first detected episode title on the disc. |
| `--end-episode <N>` | *None* | Optional ending episode number to restrict extraction to a sub-range (e.g., `--end-episode 4`). |
| `--all-episodes` | `false` | Automatically rip all detected TV episode titles on the disc sequentially. |
| `--auto-boxset` | `false` | Automatically track and resume cumulative episode numbering across multi-disc season box sets (`boxsets.json`). |

---

## 8. Daemon, Multi-Drive Pool, Notifications & Media Server Options

| Flag / Option | Alias | Default | Description |
|---|---|---|---|
| `--drive-pool <CSV>` | `--drives` | *None* | Comma-separated list of optical drive paths for multi-drive appliance pool monitoring (e.g., `D:,E:,F:` or `/dev/sr0,/dev/sr1`). |
| `--auto-rip` | | `false` | Automatically identify inserted discs and immediately start ripping without manual Web/CLI confirmation. |
| `--api-key <KEY>` | | *None* | Secret Bearer token required to authenticate protected REST API endpoints. |
| `--mqtt-broker <HOST:PORT>` | | *None* | MQTT broker address without scheme (e.g., `192.168.1.50:1883`) for Home Assistant MQTT 3.1.1 auto-discovery. |
| `--webhook-url <URL>` | | *None* | Outbound webhook URL (Discord, Slack, Telegram, Ntfy, Gotify, or generic HTTP POST). |
| `--webhook-secret <SECRET>` | | *None* | Secret token sent in `Authorization: Bearer` and `X-Webhook-Secret` headers on outbound webhooks. |
| `--plex-url <URL>` | | *None* | Plex Media Server base URL (e.g., `http://192.168.1.100:32400`) for library refresh POST triggers. |
| `--plex-token <TOKEN>` | | *None* | Plex authentication token (`X-Plex-Token`). |
| `--jellyfin-url <URL>` | | *None* | Jellyfin server base URL (e.g., `http://192.168.1.100:8096`) for `/Items/Root/Refresh` triggers. |
| `--jellyfin-key <KEY>` | | *None* | Jellyfin API key. |
| `--emby-url <URL>` | | *None* | Emby server base URL (e.g., `http://192.168.1.100:8096`) for `/Library/Refresh` triggers. |
| `--emby-key <KEY>` | | *None* | Emby API key. |

See [Notifications & Smart Home](NOTIFICATIONS_AND_SMART_HOME.md), [Media Server Integration](MEDIA_SERVER_INTEGRATION.md), and [Daemon Appliance Mode](DAEMON_APPLIANCE_MODE.md).

---

## 9. Command Usage Examples

### 1. Basic Movie Rip (Auto-Detect Optical Drive)
```bash
dvd-ripper --cli auto --search "Aliens" --transcode --codec h264
```

### 2. Explicit Drive Movie Rip with Auto-Crop & IVTC
```bash
dvd-ripper --cli D:\ --search "The Matrix" --transcode --auto-crop --ivtc --crf 20
```

### 3. Multi-Disc TV Series Box Set Rip (Disc 2, Episodes 5–8)
```bash
dvd-ripper --cli D:\ --tv --season 1 --start-episode 5 --end-episode 8 --auto-boxset --all-episodes --deinterlace
```

### 4. Lossless Archival Copy to MKV with Checksum & NFO
```bash
dvd-ripper --cli /dev/sr0 --profile archival --mkv --nfo --checksum
```

### 5. Optical Drive Speed Benchmark
```bash
dvd-ripper --cli D:\ --benchmark
```

### 6. Headless Appliance Daemon with Multi-Drive Pool & Home Assistant MQTT
```bash
dvd-ripper --daemon --drives "/dev/sr0,/dev/sr1" --mqtt-broker 192.168.1.50:1883 --min-free-gb 20 --auto-rip
```

### 7. 1:1 Bit-Exact Archival ISO Dump with Sector Rescue Retries
```bash
dvd-ripper --cli D:\ --iso --sector-retries 4 --out-dir "E:\ISO_Backups"
```

### 8. Video Rip with Tesseract OCR Subtitles (`.eng.srt` Sidecar)
```bash
dvd-ripper --cli D:\ --search "The Matrix" --ocr --ocr-lang eng --sub-external-srt
```

### 9. Pure Rust Native IFO Extraction (Bypasses FFmpeg Demuxer Issues)
```bash
dvd-ripper --cli D:\ --engine native --search "Gladiator"
```

### 10. Blu-ray Lossless MakeMKV Extraction (AACS/BD+ Decryption)
```bash
dvd-ripper --cli D:\ --engine makemkv --out-dir "D:\Films"
```

### 11. MakeMKV + FFmpeg Two-Stage Rip (Decryption + HEVC Compression)
```bash
dvd-ripper --cli D:\ --engine makemkv+ffmpeg --codec hevc --crf 20 --preset medium --out-dir "D:\Films"
```

### 12. Custom Media Taxonomy (`Movies` & `Series` Subfolders)
```bash
dvd-ripper --cli D:\ --search "The Matrix" --out-dir "C:\Media" --films-dir "Movies" --tv-dir "Series"
```

---

## 10. Standalone Installer CLI (`dvd-ripper-installer`)

`dvd-ripper` ships with a cross-platform installer binary for setup, shortcuts, Linux systemd service deployment, and udev rules:

```bash
dvd-ripper-installer [OPTIONS]
```

| Option | Short | Default | Description |
|---|---|---|---|
| `--user` | | `true` | Install binary for the current user (`%LOCALAPPDATA%\dvd-ripper\bin` on Windows; `~/.local/bin` on Unix). |
| `--system` | | `false` | Install binary system-wide (`%ProgramFiles%\DVD Ripper` on Windows; `/usr/local/bin` on Unix; requires Administrator/root). |
| `--dir <DIR>` | `-d` | *Auto* | Custom destination installation directory. |
| `--service` | | `false` | Install Linux systemd daemon service (`/etc/systemd/system/dvd-ripper.service`) and udev rules (`/etc/udev/rules.d/99-dvd-ripper.rules`). |
| `--uninstall` | `-u` | `false` | Uninstall binary, desktop/Start Menu shortcuts, and (on Linux `--system`) systemd/udev units. Does not strip existing `PATH` entries. |
| `--yes` | `-y` | `false` | Non-interactive mode (automatically confirm prompts). |

For full installation details, see [Installer & Service Guide](INSTALLER_AND_SERVICE_GUIDE.md) and the [Documentation Index](README.md).
