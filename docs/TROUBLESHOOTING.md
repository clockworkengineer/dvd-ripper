# DVD Ripper Troubleshooting & Diagnostic Guide

This guide covers common diagnostic workflows, optical throughput bottlenecks, DVD copy protection, Blu-ray/AACS requirements, disk space safeguards, scratch recovery, and logging for `dvd-ripper`.

---

## 1. Optical Drive Throughput & RipLock Diagnostics

### Symptom: Slow Ripping Read Speed (< 4 MB/s)
Many commercial drives ship with **RipLock** firmware limiting DVD-Video reads to ~2x (~2.7 MB/s).

### Diagnostic Command
Run the built-in 10-second optical read speed benchmark (positional `[INPUT]`):

```bash
dvd-ripper --cli D:\ --benchmark
```

### Benchmark Rating Tiers (`format_drive_speed_rating`)
- **High Performance (16x+ Speed)**: `>= 15.0 MB/s`
- **Standard DVD Read Speed (8x Speed)**: `8.0 – 14.99 MB/s`
- **Moderate Speed (4x Speed)**: `4.0 – 7.99 MB/s`
- **Slow / Potential RipLock or Bus Bottleneck (< 4x)**: `< 4.0 MB/s`

### Solutions
1. **Check USB/SATA Connection**: Connect external optical drives directly to a USB 3.0 port instead of an unpowered USB 2.0 hub.
2. **Drive Firmware**: On supported drives, LibreDrive-compatible firmware removes RipLock throttling.

---

## 2. Blu-ray (`BDMV`) & AACS Troubleshooting

### Symptom: `FFmpeg`, `Native IFO`, or `HandBrake` is disabled or rejected on a Blu-ray disc
`dvd-ripper` inspects optical drives for `BDMV` and `AACS` structures and automatically enforces disc/engine compatibility:
- **`ffmpeg`** and **`native`** are **DVD-Video (`VIDEO_TS`) only** and cannot demux Blu-ray `BDMV` playlists.
- **`handbrake`** supports unencrypted Blu-ray (`BDMV`), but **cannot decrypt commercial AACS / BD+ discs** and is automatically disabled when `/AACS` is detected.
- **DVD-only GUI utilities** (`📸 Preview`, `🎯 Auto-CRF (SSIM)`, `🎬 Preview 10s Sample`, and `▶ Run 10s Benchmark`) rely on FFmpeg's `dvdvideo` demuxer and are intentionally disabled while a Blu-ray disc is loaded.

### Solutions
1. **Install MakeMKV (`makemkvcon`)**: Required for commercial AACS/BD+ Blu-ray decryption. Configure its path in **`⚙️ Settings → 🚀 Ripping & Transcoding Engine`** or pass `--makemkv <PATH>`.
2. **Use `auto`, `makemkv`, or `makemkv+ffmpeg`**:
   ```bash
   # Lossless 1:1 Blu-ray MKV extraction
   dvd-ripper --cli D:\ --engine makemkv --out-dir "D:\Films"

   # Decrypt Blu-ray with MakeMKV, then compress with FFmpeg (HEVC)
   dvd-ripper --cli D:\ --engine makemkv+ffmpeg --codec hevc --crf 20 --preset medium --out-dir "D:\Films"
   ```
3. **Verify Free Disk Space**: Blu-ray rips require significantly more temporary and destination space (the GUI disk gauge estimates **45 GB** for Blu-ray vs. **10 GB** for DVD).

See [Blu-ray & Optical Formats](BLURAY_AND_OPTICAL_FORMATS.md) for full BDMV/AACS pipeline details.

---

## 3. DVD Copy Protection (CSS/CPPM), `libdvdcss` & ARccOS Errors

### Symptom: FFmpeg fails to decrypt an encrypted DVD
Install `libdvdcss` for your OS:
- **macOS**: `brew install libdvdcss`
- **Linux (Debian/Ubuntu)**: `sudo apt install libdvd-pkg && sudo dpkg-reconfigure libdvd-pkg`
- **Windows**: `choco install libdvdcss` or place `libdvdcss-2.dll` in `C:\Windows\System32` or beside `ffmpeg.exe`.

Verify FFmpeg includes the `dvdvideo` demuxer (`ffmpeg -demuxers | grep dvdvideo`). See [Dependencies Installation](DEPENDENCIES_INSTALLATION.md).

### Symptom: FFmpeg exits with `Invalid IFO for title 0 (VIDEO_TS.IFO)` or hangs on ARccOS bad sectors
Commercial DVDs with Sony ARccOS or Macrovision RipGuard intentionally place unreadable sectors in unreferenced gaps between Program Chain cells.

### Solutions
1. **Use Auto-Fallback (`--engine auto`, default)**: Automatically cascades `ffmpeg → native → handbrake → makemkv / makemkv+ffmpeg` on DVD-Video discs.
2. **Force Pure Rust Native IFO Extractor (`--engine native`)**:
   ```bash
   dvd-ripper --cli D:\ --engine native --search "Movie Title"
   ```
   `native` parses `VTS_PGCITI` directly (with `.BUP` fallback) and reads only sectors referenced by the movie's Program Chain.
3. **Fault-Tolerant Demuxing & ISO Sector Rescue**:
   - `--ignore-errors` is **enabled by default (`true`)** to tolerate minor packet/sector errors (`-err_detect ignore_err -fflags +genpts+discardcorrupt`).
   - For archival 1:1 ISO dumps of scratched discs, increase `--sector-retries` (default `2`) to tune the 2-pass sector rescue engine (which also writes a `.iso.map` rescue mapfile):
     ```bash
     dvd-ripper --cli D:\ --iso --sector-retries 5 --out-dir "E:\ISO_Backups"
     ```
4. **Use MakeMKV for Stubborn Discs**:
   ```bash
   dvd-ripper --cli D:\ --engine makemkv
   ```

See [Copy Protection & Bad Sectors](COPY_PROTECTION_AND_BAD_SECTORS.md) and [ISO Archival & Sector Rescue](ISO_ARCHIVAL_AND_SECTOR_RESCUE.md).

---

## 4. Disk Space Guard Alerts

### Symptom: Ripping aborts with `Disk Space Guard Safeguard Triggered`
```text
Disk Space Guard Safeguard Triggered: Only 4.50 GB free space available in 'C:\Films', but minimum threshold is 10 GB.
```

### Solutions
1. **Lower Threshold**: Adjust `--min-free-gb` (or `Minimum Free Disk Space Guard` in **`⚙️ Settings → 📁 Storage & Paths`**):
   ```bash
   dvd-ripper --cli D:\ --search "Aliens" --min-free-gb 5
   ```
2. **Use a Larger Volume or Fallback Directory**:
   ```bash
   dvd-ripper --cli D:\ --search "Aliens" --out-dir "E:\Media" --fallback-out-dir "F:\Overflow"
   ```

---

## 5. Video Interlacing Comb Artifacts & NTSC 3:2 Pulldown Judder

- **Interlaced 480i/576i video (horizontal comb lines)**: Enable motion-adaptive deinterlacing:
  ```bash
  dvd-ripper --cli D:\ --search "Dr Who" --transcode --deinterlace --deinterlace-algo bwdif
  ```
- **Telecined 29.97fps NTSC film (3:2 pulldown judder)**: Use Inverse Telecine (`--detelecine` / `--ivtc`) instead of deinterlacing:
  ```bash
  dvd-ripper --cli D:\ --search "The Matrix" --transcode --ivtc
  ```

See [Telecine & IVTC Cadence](TELECINE_AND_IVTC_CADENCE.md) and [Pro Video Pipeline & Auto-CRF](PRO_VIDEO_PIPELINE_AND_AUTO_CRF.md).

---

## 6. Network Notifications, Webhooks & MQTT Disconnections

- **Discord / Slack / Ntfy / Gotify / Telegram Webhooks**: Ensure `--webhook-url` starts with `http://` or `https://`. If your receiver checks secrets, pass `--webhook-secret <SECRET>` (sent via `Authorization: Bearer` and `X-Webhook-Secret`).
- **Home Assistant MQTT**: Pass `--mqtt-broker` as **`host:port` without a `mqtt://` scheme**, e.g.:
  ```bash
  dvd-ripper --daemon --mqtt-broker 192.168.1.50:1883
  ```

See [Notifications & Smart Home](NOTIFICATIONS_AND_SMART_HOME.md).

---

## 7. Optical Drive Freezes on Scratched Sectors

When a laser hits physical scratches:
1. **Cooperative Cancellation**: Click **`⏹ Cancel Ripping`** (or press `Esc` in GUI / `Ctrl+C` in CLI) to abort immediately via the atomic cancellation flag.
2. **Native IFO Circuit Breakers**:
   - Skips unreadable sectors after repeated failures inside a 64 KB block rather than hanging indefinitely.
   - Bails out after 8 consecutive failed 64 KB blocks so `auto` mode can fall back to `handbrake` or `makemkv`.
3. **Reduce Spindle Speed via CLI, Config, or REST API**:
   Lowering rotational speed (`silent` = 4x) improves tracking on warped or scratched discs. Set it via CLI (`--acoustic-profile silent`), `dvd-ripper.toml` (`acoustic_profile = "silent"`), or the Web Dashboard / REST API (`POST /api/acoustic?profile=silent`). *(Acoustic profile controls are not exposed in the Desktop GUI.)*

See [Optical Disc Scratch & Error Recovery](OPTICAL_DISC_SCRATCH_AND_ERROR_RECOVERY.md) and [Acoustic & Thermal Management](ACOUSTIC_AND_THERMAL_MANAGEMENT.md).

---

## 8. External Engine Binary Discovery (`makemkvcon` / `HandBrakeCLI`)

### Symptom: `Failed to spawn makemkvcon` or `Failed to spawn HandBrakeCLI`
1. **Set Custom Path in GUI**: Open **`⚙️ Settings`** → **`🚀 Ripping & Transcoding Engine`**, select the relevant engine chip (`auto`, `handbrake`, `makemkv`, or `makemkv+ffmpeg`), and click **`📂 Browse...`** beside `HandBrakeCLI Path:` or `MakeMKV (makemkvcon) Path:`.
2. **Pass Explicitly via CLI**:
   ```bash
   dvd-ripper --cli D:\ --engine makemkv --makemkv "C:\Program Files (x86)\MakeMKV\makemkvcon64.exe"
   ```

---

## 9. Diagnostic File Logging (`dvd-ripper.log`)

File logging is **disabled by default (`file_log_enabled = false`)** in the Desktop GUI. To capture full diagnostics:
1. Open **`⚙️ Settings`** → **`📝 Application Logging`**.
2. Check **`Enable Logging to File`**.
3. Click **`📄 Open Log File`** to open `~/.dvd-ripper/dvd-ripper.log` (`%USERPROFILE%\.dvd-ripper\dvd-ripper.log` on Windows) in your default editor.

See [Ripping History & Logging](RIPPING_HISTORY_AND_LOGGING.md).

---

## 10. MakeMKV Progress Reporting & Large Output Files

- **Large 4–8 GB (DVD) or 20–45 GB (Blu-ray) MKVs**: Pure `--engine makemkv` performs 1:1 lossless remuxing. To decrypt and compress in one workflow, select **`🔀 MakeMKV + FFmpeg`** in the Transcoder chip bar (or `--engine makemkv+ffmpeg`):
  ```bash
  dvd-ripper --cli D:\ --engine makemkv+ffmpeg --codec hevc --crf 20 --preset medium
  ```
- **Robot Mode IPC**: `dvd-ripper` runs `makemkvcon -r --messages=-stdout --progress=-stdout ...` to avoid Windows stderr pipe deadlocks and parses `PRGV:` progress lines cleanly. See [MakeMKV Integration Guide](MAKEMKV_INTEGRATION_GUIDE.md).

---

## 11. REST API Concurrency & Timeouts

- **`503 Service Unavailable`**: The embedded HTTP server enforces `MAX_CONCURRENT_API_CONNECTIONS = 32`. Close idle client sockets or reuse connections cleanly.
- **Connection Reset / Timeout**: Client sockets enforce 10-second read/write timeouts and `64 KB` header / `1 MB` payload limits for DoS protection.

---

## 12. Desktop Window Does Not Appear on Launch

1. **Ensure GUI Feature Is Compiled**: On Windows, `#![windows_subsystem = "windows"]` hides the console; binaries built with `--no-default-features --features cli` run headless without opening a window. Rebuild with default features (`cargo build --release`).
2. **Off-Screen Saved Coordinates**: If a secondary monitor was disconnected, delete `window_pos_x`, `window_pos_y`, `window_width`, `window_height`, and `window_maximized` from `~/.dvd-ripper/config.toml` and relaunch.

See also [Documentation Index](README.md) and [Post-Processing Pipeline](POST_PROCESSING_PIPELINE.md).
