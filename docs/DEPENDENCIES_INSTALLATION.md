# Dependencies Installation Guide (FFmpeg, libdvdcss & Optional Engines)

This guide covers installing the required **FFmpeg** + **libdvdcss** toolchain as well as optional engines and tools (**MakeMKV**, **HandBrakeCLI**, and **Tesseract OCR**) across **macOS**, **Linux**, and **Windows**.

---

## 1. Overview of Dependencies

| Dependency | Requirement | Purpose |
|---|---|---|
| **FFmpeg** (with `dvdvideo` demuxer) | **Required** | Primary DVD-Video demuxing, stream probing, Audio CD FLAC ripping, transcoding, video filtering, and hardware acceleration. |
| **libdvdcss** | **Required for encrypted DVDs** | Content Scramble System (CSS) decryption used by FFmpeg (`libdvdread`/`libdvdnav`) on commercial DVDs. |
| **MakeMKV (`makemkvcon`)** | Optional (**Required for AACS/BD+ Blu-ray**) | Hardware bus-key decryption for commercial Blu-ray (`BDMV`) and stubborn copy-protected DVDs (`--engine makemkv` / `makemkv+ffmpeg`). |
| **HandBrakeCLI** | Optional | Alternative fallback engine for DVD-Video and unencrypted Blu-ray (`--engine handbrake`). |
| **Tesseract OCR (`tesseract`)** | Optional | Converts DVD bitmap subtitles (`dvdsub`) into clean UTF-8 `.srt` sidecars (`--ocr`). |

---

## 2. Core Dependencies: FFmpeg & `libdvdcss`

### 2.1 macOS (Homebrew)
```bash
# 1. Install Homebrew (if not already installed)
/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"

# 2. Install FFmpeg and libdvdcss
brew install ffmpeg libdvdcss
```

Verify on macOS:
```bash
ffmpeg -version
ffmpeg -demuxers 2>/dev/null | grep dvdvideo
ls -la /opt/homebrew/lib/libdvdcss*   # Apple Silicon
# or
ls -la /usr/local/lib/libdvdcss*      # Intel Macs
```

### 2.2 Linux

#### Ubuntu / Debian / Linux Mint
```bash
sudo apt update
sudo apt install -y ffmpeg libdvd-pkg
sudo dpkg-reconfigure libdvd-pkg
```

#### Fedora / RHEL / AlmaLinux / Rocky Linux
```bash
sudo dnf install -y https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
sudo dnf install -y ffmpeg libdvdcss
```

#### Arch Linux / Manjaro
```bash
sudo pacman -S --needed ffmpeg libdvdcss
```

### 2.3 Windows

#### Option 1: Chocolatey (Recommended)
```powershell
# Run PowerShell as Administrator
choco install ffmpeg libdvdcss -y
```

#### Option 2: Scoop
```powershell
scoop bucket add main
scoop install ffmpeg libdvdcss
```

#### Option 3: WinGet
```powershell
winget install Gyan.FFmpeg
```
> [!NOTE]
> When installing FFmpeg via WinGet or manual ZIP archives, obtain `libdvdcss-2.dll` and place it in `C:\Windows\System32` or alongside `ffmpeg.exe` on your `PATH`.

---

## 3. Optional External Engines & OCR

### 3.1 MakeMKV (`makemkvcon` / `makemkvcon64`) — Blu-ray & AACS/BD+
Install MakeMKV from [makemkv.com](https://www.makemkv.com/) (or via package managers / Flatpak). `dvd-ripper` automatically checks standard installation paths:
- **Windows**: `C:\Program Files (x86)\MakeMKV\makemkvcon64.exe`, `C:\Program Files\MakeMKV\makemkvcon64.exe`
- **macOS**: `/Applications/MakeMKV.app/Contents/MacOS/makemkvcon`, `/opt/homebrew/bin/makemkvcon`
- **Linux**: `/usr/bin/makemkvcon`, `/usr/local/bin/makemkvcon`

Override the path anytime via `--makemkv <PATH>`, `makemkv = "..."` in `dvd-ripper.toml`, or **`⚙️ Settings → 🚀 Ripping & Transcoding Engine`**. See [Blu-ray & Optical Formats](BLURAY_AND_OPTICAL_FORMATS.md) and [MakeMKV Integration Guide](MAKEMKV_INTEGRATION_GUIDE.md).

### 3.2 HandBrakeCLI — Alternative Optical Transcoder
- **macOS**: `brew install handbrake`
- **Ubuntu / Debian**: `sudo apt install -y handbrake-cli`
- **Fedora**: `sudo dnf install -y HandBrake-cli`
- **Arch Linux**: `sudo pacman -S handbrake-cli`
- **Windows**: Download `HandBrakeCLI.exe` from [handbrake.fr](https://handbrake.fr/downloads2.php) or install via `choco install handbrake-cli`.

Configure custom paths via `--handbrake <PATH>` or `handbrake = "..."`.

### 3.3 Tesseract OCR (`tesseract`) — Subtitle OCR to `.srt`
- **macOS**: `brew install tesseract tesseract-lang`
- **Ubuntu / Debian**: `sudo apt install -y tesseract-ocr tesseract-ocr-eng`
- **Fedora**: `sudo dnf install -y tesseract tesseract-langpack-eng`
- **Arch Linux**: `sudo pacman -S tesseract tesseract-data-eng`
- **Windows**: `winget install UB-Mannheim.TesseractOCR` or `choco install tesseract`

Configure via `--ocr`, `--ocr-lang eng`, and `--tesseract <PATH>`. See [OCR Subtitles Guide](OCR_SUBTITLES.md).

---

## 4. Verification & Drive Permissions

Verify FFmpeg, its `dvdvideo` demuxer, and `dvd-ripper` disc detection (using positional `[INPUT]`):

```bash
# 1. Confirm FFmpeg is on PATH
ffmpeg -version

# 2. Verify FFmpeg was compiled with the dvdvideo demuxer
ffmpeg -demuxers 2>/dev/null | grep dvdvideo
# Windows PowerShell equivalent:
# ffmpeg -demuxers 2>$null | Select-String dvdvideo

# 3. Run a non-destructive copy-protection & disc check
dvd-ripper --cli D:\ --check-protection
# Or auto-detect the drive cross-platform:
dvd-ripper --cli auto --check-protection
```

### OS Optical Drive Permissions
- **Linux**: Add your user to optical device groups and re-login:
  ```bash
  sudo usermod -aG cdrom,optical "$USER"
  ```
- **macOS**: Grant **Full Disk Access** to Terminal / `dvd-ripper` under *System Settings → Privacy & Security*.
- **Docker / Containers**: Pass `/dev/sr0` and install `libdvdcss2` in the container image (see [Docker Deployment Guide](DOCKER_DEPLOYMENT.md)).

See also [Ripping Engines](RIPPING_ENGINES.md), [Troubleshooting](TROUBLESHOOTING.md), and the [Documentation Index](README.md).
