# Alternative Ripping & Transcoding Engines Guide

`dvd-ripper` provides a modular, multi-engine architecture registered through [`TranscoderRegistry`](../src/infrastructure/engines/registry.rs) to extract optical DVD-Video, Blu-ray (`BDMV`), and Audio CD (`CDDA`) content reliably regardless of disc encryption, copy protection traps, or hardware constraints.

Users can choose among **five** distinct concrete transcoding/remuxing engines (`ffmpeg`, `native`, `handbrake`, `makemkv`, `makemkv+ffmpeg`) or let the system dynamically select the best format-compatible cascade through the **Auto-Fallback Composite Engine** (`auto`).

---

## 1. Engine Comparison & Architecture

`TranscoderRegistry::build_transcoder_for_disc` constructs a **disc-format-aware** fallback cascade whenever `--engine auto` (the default) is active:

```mermaid
graph TD
    Job["TranscodeJob<br/>(Source Disc, Title Number, Output Path)"]

    Job --> Format{"Detected Disc Format"}

    subgraph DVD_Cascade ["DVD-Video Auto Cascade ('auto')"]
        D1["1. FFmpeg ('ffmpeg')"]
        D2["2. Native IFO ('native')"]
        D3["3. HandBrakeCLI ('handbrake', if installed)"]
        D4["4. MakeMKV / MakeMKV+FFmpeg (if installed)"]

        D1 -- "On Bad Sector / Demux Error" --> D2
        D2 -- "On Circuit Breaker / Error" --> D3
        D3 -- "If Unavailable / Error" --> D4
    end

    subgraph BD_Cascade ["Blu-ray (BDMV) Auto Cascade ('auto')"]
        B1["1. MakeMKV / MakeMKV+FFmpeg (if installed)"]
        B2["2. HandBrakeCLI (only if unencrypted & installed)"]

        B1 -- "If Unencrypted & Error" --> B2
    end

    subgraph CD_Cascade ["Audio CD (CDDA) ('auto')"]
        C1["FFmpeg FLAC Extractor ('ffmpeg')"]
    end

    Format -- "DVD-Video" --> DVD_Cascade
    Format -- "Blu-ray (BDMV)" --> BD_Cascade
    Format -- "Audio CD (CDDA)" --> CD_Cascade
```

For full details on Blu-ray (`BDMV`/AACS/BD+) and Audio CD (`CDDA`) handling, see [`BLURAY_AND_OPTICAL_FORMATS.md`](BLURAY_AND_OPTICAL_FORMATS.md).

### Engine Feature Matrix & Canonical Aliases

| Feature / Capability | FFmpeg (`ffmpeg`) | Native IFO (`native`) | HandBrakeCLI (`handbrake`) | MakeMKV (`makemkv`) | MakeMKV + FFmpeg (`makemkv+ffmpeg`) |
| :--- | :---: | :---: | :---: | :---: | :---: |
| **Accepted CLI / Config Aliases** | `default`, `ffmpeg-default` | `ifo`, `cell`, `native-ifo` | `handbrakecli`, `hb` | `makemkvcon`, `mkv` | `makemkv-ffmpeg`, `makemkv_ffmpeg`, `makemkv-compress` |
| **Supported Disc Formats** | DVD-Video, Audio CD | DVD-Video only | DVD-Video, Unencrypted Blu-ray | DVD-Video, Blu-ray (AACS/BD+) | DVD-Video, Blu-ray (AACS/BD+) |
| **Primary Mechanism** | `dvdvideo` Demuxer | Direct 2048-byte Sector Extractor | `libdvdnav` / `libbluray` | Robot Mode (`makemkvcon`) | 2-Stage: MakeMKV Decrypt → FFmpeg Compress |
| **External Binary Required** | Yes (`ffmpeg`) | Pure Rust for `.mpg`/`.vob`; `ffmpeg` for `.mkv`/`.mp4` | Yes (`HandBrakeCLI`) | Yes (`makemkvcon`) | Yes (`makemkvcon` + `ffmpeg`) |
| **Lossless Remuxing** | Yes (`--codec copy`) | **Yes (Direct VOB / MKV copy)** | No (Always encodes) | **Yes (Bit-for-bit MKV)** | Optional (`--codec copy`) |
| **Video Re-encoding** | H.264, HEVC, AV1 | Optional (via FFmpeg Stage 2) | x264, x265, SVT-AV1, mpeg2 | No (Remux only) | **Yes (H.264, HEVC, AV1)** |
| **Deinterlace / Decomb** | `bwdif`, `yadif`, `w3fdif` | Via FFmpeg Stage 2 | `--comb-detect --decomb` | Passthrough | `yadif`, `bwdif`, etc. via FFmpeg |
| **Bad Sector Trap Resistance** | Moderate | **High (Sector Stepping)** | High (`libdvdnav`) | **Exceptional** | **Exceptional (MakeMKV SCSI)** |
| **Corrupt Root IFO Recovery** | Low (`libdvdread` aborts) | **High (`.BUP` & VTS scan)** | Moderate | High | High |
| **Optical Bus Decryption** | Via `libdvdcss` | Via OS / `libdvdcss` | Via `libdvdcss` | **Native CSS/AACS/BD+** | **Native CSS/AACS/BD+** |

---

## 2. Detailed Engine Specifications

### 2.1. FFmpeg Engine (`--engine ffmpeg`)
- **Adapter**: `crate::infrastructure::ffmpeg::FfmpegTranscoder` ([`transcoder.rs`](../src/infrastructure/ffmpeg/transcoder.rs))
- **Aliases**: `default`, `ffmpeg-default`
- **How it works**: Invokes `ffmpeg` with `-f dvdvideo -trim 0 -title <N> -i <DRIVE>` along with the full `FfmpegArgPipeline` filter chain (and FLAC extraction for Audio CDs).
- **Strengths**:
  - Full video filter graph support (auto-crop, IVTC/detelecine, motion-adaptive deinterlacing, 3D denoising, HDR tonemapping, EBU R128 loudness normalization, dual audio, subtitle mapping/burn-in).
  - Broad software and GPU codec support (`libx264`, `libx265`, `libsvtav1`, NVENC, QSV, VAAPI, V4L2M2M).
  - Chapter range extraction (`-chapter_start` / `-chapter_end`) and angle selection.
- **Limitations**: DVD-Video and Audio CD only; FFmpeg's `dvdvideo` demuxer cannot rip Blu-ray (`BDMV`) discs.
- **When to use**: Standard non-damaged DVDs, Audio CDs, home video discs, or when advanced Pro Video Pipeline filters (`--auto-crop`, `--detelecine`, `--denoise`, `--tonemap`) are needed.

### 2.2. Native Rust IFO Cell-Sector Extractor (`--engine native`)
- **Adapter**: `crate::infrastructure::engines::NativeIfoTranscoder` ([`native_cell_extractor.rs`](../src/infrastructure/engines/native_cell_extractor.rs))
- **Aliases**: `ifo`, `cell`, `native-ifo`
- **How it works**: Directly parses binary `VIDEO_TS.IFO` / `VTS_xx_0.IFO` Program Chain Tables (`VTS_PGCITI`) and Cell Playback Information Tables (`C_PBIT`). It resolves the exact `(first_sector..=last_sector)` 2048-byte logical sector spans belonging to the chosen title (or chapter range) and reads them directly from `VTS_xx_1..9.VOB` using synchronous `std::fs` I/O (64 KiB read chunks and a 1 MiB `BufWriter`).
- **Output & FFmpeg Requirement**:
  - When transcoding is disabled (`!options.transcode`) and the output extension is `.mpg`, `.mpeg`, or `.vob`, extraction runs completely in pure Rust with no external subprocess.
  - For `.mkv` / `.mp4` containers or video transcoding, the clean PGC cells are extracted to an RAII temporary VOB (`TempResource::in_directory(out_dir, "native_cells", "vob")`) and then muxed or transcoded via FFmpeg (`build_intermediate_ffmpeg_command`). Because standard rips target `.mkv`/`.mp4`, `NativeIfoTranscoderFactory::is_available` checks for `ffmpeg`.
- **Strengths**:
  - **Demuxer Immunity**: Bypasses `ffmpeg -f dvdvideo` and `libdvdread` demuxer parsing bugs.
  - **`.BUP` Backup Recovery**: Falls back to `VIDEO_TS.BUP` or `VTS_xx_0.BUP` if the primary `.IFO` is unreadable or corrupt.
  - **Direct Title Set Bypass**: If the root `VIDEO_TS.IFO` is unreadable due to Sony ARccOS protection, it directly probes `VTS_01_0.IFO` through `VTS_99_0.IFO`.
  - **Sector-by-Sector Stepping & Instant Cancellation**: Drops from 32-sector (64 KiB) chunk reads to individual 2048-byte sector reads when hitting damaged regions, skipping unreadable sectors (without zero-padding) and checking `cancel_flag` on every sector.
  - **Dual Circuit Breakers**:
    1. *Single-Sector Short-Circuit*: If **2 consecutive** single-sector reads fail inside a damaged 64 KiB chunk, stops probing the remaining sectors in that chunk immediately rather than triggering 30 consecutive hardware timeouts.
    2. *Consecutive Block Bailout*: Trips after **8 consecutive** damaged 64 KiB chunks, cleaning up the partial file and returning an error so `AutoFallbackTranscoder` can advance to the next engine (`handbrake` or `makemkv`).
- **When to use**: DVD-Video discs where FFmpeg fails with `Invalid IFO` or stalls on ARccOS/Macrovision bad-sector gap traps or localized physical scratches.

### 2.3. HandBrakeCLI Engine (`--engine handbrake`)
- **Adapter**: `crate::infrastructure::engines::HandBrakeTranscoder` ([`handbrake.rs`](../src/infrastructure/engines/handbrake.rs))
- **Aliases**: `handbrakecli`, `hb`
- **How it works**: Spawns `HandBrakeCLI` via `run_supervised_process_lines`, mapping the job specification to HandBrake flags (`-i`, `-o`, `-t <title>` or `--main-feature`, `-c <start>-<end>`, `-e <x264|x265|svt_av1|mpeg2>`, `-q <crf>`, `--encoder-preset`, `--all-audio` / `-a 1`, `-E copy:aac,copy:ac3,aac`, `--all-subtitles`, `--comb-detect --decomb`, `--markers`). Real-time progress is scraped from stdout (`Encoding: task 1 of 1, X.XX % (Y.YY fps, avg Z.ZZ fps, ETA HHhMMmSSs)`).
- **Auto-Discovery**: Uses `ExternalBinarySpec` to locate `HandBrakeCLI` in `PATH` or standard OS install locations (`%ProgramFiles%\HandBrake\HandBrakeCLI.exe`, `/Applications/HandBrakeCLI`, `/opt/homebrew/bin/HandBrakeCLI`, `/usr/bin/HandBrakeCLI`, `/usr/local/bin/HandBrakeCLI`).
- **Strengths**:
  - Mature `libdvdnav` DVD virtual machine and `libbluray` support for **unencrypted** Blu-ray discs.
  - Motion-adaptive decombing (`--comb-detect --decomb`) and chapter range extraction (`-c`).
- **Limitations**: Cannot decrypt commercial AACS/BD+ Blu-ray discs and always re-encodes video (no lossless video stream copy).
- **When to use**: Interlaced DVDs, unencrypted Blu-ray discs, or when HandBrake's encoding presets and `libdvdnav` navigation are preferred.

### 2.4. MakeMKV Engine (`--engine makemkv`)
- **Adapter**: `crate::infrastructure::engines::MakeMkvTranscoder` ([`makemkv.rs`](../src/infrastructure/engines/makemkv.rs))
- **Aliases**: `makemkvcon`, `mkv`
- **How it works**: Spawns `makemkvcon` in dedicated robot mode:
  ```bash
  makemkvcon -r --messages=-stdout --progress=-stdout mkv dev:<drive> <title_idx> <out_dir>
  ```
  Routing `--messages=-stdout --progress=-stdout` prevents Windows pipe buffer deadlocks. The adapter parses real-time progress (`PRGV:current,total,max`) and operation phases (`PRGC`/`PRGT`, `MSG:3007`, `MSG:3028`, `MSG:5014`), then renames the newly created `.mkv` to match the target media naming path.
- **Auto-Discovery**: Uses `ExternalBinarySpec` to scan `PATH` and standard install directories:
  - Windows: `%ProgramFiles(x86)%\MakeMKV\makemkvcon64.exe`, `%ProgramFiles(x86)%\MakeMKV\makemkvcon.exe`, `%ProgramFiles%\MakeMKV\makemkvcon64.exe`, `%ProgramFiles%\MakeMKV\makemkvcon.exe`.
  - macOS: `/Applications/MakeMKV.app/Contents/MacOS/makemkvcon`, `/usr/local/bin/makemkvcon`, `/opt/homebrew/bin/makemkvcon`.
  - Linux: `/usr/bin/makemkvcon`, `/usr/local/bin/makemkvcon`.
- **Strengths**:
  - **Native Optical Decryption**: Handles CSS, AACS, and BD+ directly on DVD and commercial Blu-ray discs, plus `.mpls` Blu-ray playlist probing (`probe_disc_titles`).
  - **Lossless Extraction**: Bit-for-bit preservation of original video, audio, chapter, and subtitle streams in `.mkv`.
- **Detailed Guide**: See [`MAKEMKV_INTEGRATION_GUIDE.md`](MAKEMKV_INTEGRATION_GUIDE.md).

### 2.5. MakeMKV + FFmpeg Two-Stage Pipeline (`--engine makemkv+ffmpeg`)
- **Adapter**: `crate::infrastructure::engines::MakeMkvFfmpegTranscoder` ([`makemkv_ffmpeg.rs`](../src/infrastructure/engines/makemkv_ffmpeg.rs))
- **Aliases**: `makemkv-ffmpeg`, `makemkv_ffmpeg`, `makemkv-compress`
- **How it works**: Combines MakeMKV's optical decryption with FFmpeg's video compression:
  1. *Stage 1 (0%–50%)*: `MakeMkvTranscoder` decrypts and dumps the title to an RAII temporary intermediate file (`makemkv_intermediate_*.mkv`) in the destination directory.
  2. *Stage 2 (50%–100%)*: FFmpeg (`build_intermediate_ffmpeg_command`) encodes the decrypted intermediate MKV into the final `.mp4` or `.mkv` using the user's configured codec (H.264, HEVC, AV1), CRF, preset, hardware acceleration (NVENC, QSV, VAAPI, V4L2), deinterlacing/denoising, audio loudness normalization, and MKV subtitle pass-through.
  3. *Cleanup*: RAII [`TempResource`](../src/infrastructure/storage/temp.rs) automatically removes the intermediate MKV on completion, failure, or cancellation.
- **When to use**: Commercial AACS/BD+ Blu-ray discs or heavily copy-protected/scratched DVDs where MakeMKV is needed for decryption/extraction, but compact H.264/HEVC/AV1 output is desired.

### 2.6. Auto-Fallback Engine (`--engine auto`) [Default]
- **Adapter**: `crate::infrastructure::engines::AutoFallbackTranscoder` ([`fallback.rs`](../src/infrastructure/engines/fallback.rs)), assembled by `TranscoderRegistry::build_transcoder_for_disc` ([`registry.rs`](../src/infrastructure/engines/registry.rs))
- **Format-Aware Priority Cascades**:
  - **DVD-Video**:
    1. **FFmpeg (`ffmpeg`)** — primary engine.
    2. **Native IFO Cell Extractor (`native`)** — pure Rust PGC sector extractor on FFmpeg failure.
    3. **HandBrakeCLI (`handbrake`)** — tried next if `HandBrakeCLI` is installed.
    4. **MakeMKV (`makemkv` or `makemkv+ffmpeg`)** — tried last if `makemkvcon` is installed (`makemkv+ffmpeg` is automatically selected when `options.transcode` is `true`, otherwise lossless `makemkv`).
  - **Blu-ray (`BDMV`)**:
    1. **MakeMKV (`makemkv` or `makemkv+ffmpeg`)** — DVD-only `ffmpeg` and `native` engines are bypassed.
    2. **HandBrakeCLI (`handbrake`)** — appended **only** when the Blu-ray is unencrypted (`!is_encrypted`) and `HandBrakeCLI` is installed.
    3. If neither is available, `build_transcoder_for_disc` immediately returns an actionable error prompting MakeMKV installation.
  - **Audio CD (`CDDA`)**:
    - Uses **FFmpeg (`ffmpeg`)** for FLAC extraction.
- **Cancellation Guarantee**: If any sub-engine fails due to user cancellation (`DvdError::is_cancelled`), `AutoFallbackTranscoder` aborts immediately instead of advancing to the next fallback engine.
- **When to use**: Recommended for all automated, headless daemon, and desktop usage. See [`OPTICAL_DISC_SCRATCH_AND_ERROR_RECOVERY.md`](OPTICAL_DISC_SCRATCH_AND_ERROR_RECOVERY.md) for scratch recovery details.

---

## 3. Configuration & CLI Usage

### Command-Line Arguments
```bash
# Force pure Rust Native IFO cell extractor (bypasses FFmpeg dvdvideo demuxer)
dvd-ripper --cli D: --engine native --search "The Matrix"

# Use HandBrakeCLI with custom binary location
dvd-ripper --cli D: --engine handbrake --handbrake "C:\Program Files\HandBrake\HandBrakeCLI.exe"

# Use MakeMKV for lossless robot-mode remuxing (DVD or Blu-ray)
dvd-ripper --cli D: --engine makemkv --makemkv "C:\Program Files (x86)\MakeMKV\makemkvcon64.exe"

# Decrypt with MakeMKV and compress to HEVC with FFmpeg
dvd-ripper --cli D: --engine makemkv+ffmpeg --codec hevc --preset fast

# Default format-aware auto-fallback
dvd-ripper --cli D: --engine auto
```

### Configuration File (`dvd-ripper.toml`)
```toml
# Default transcoding engine: "auto", "ffmpeg", "native", "handbrake", "makemkv", or "makemkv+ffmpeg"
engine = "auto"

# Custom executable paths for third-party engines (optional; auto-discovered by default)
handbrake = "HandBrakeCLI"
makemkv = "makemkvcon"
```

### Desktop GUI
In the desktop GUI (`src/gui/components/engine_selector.rs`):
1. Open the **🎬 Rip Disc** tab.
2. Use the disc-format-aware **Transcoder** chip bar (`⚡ Auto`, `🎬 FFmpeg`, `🦀 Native IFO`, `🍍 HandBrake`, `💿 MakeMKV`, `🔀 MakeMKV + FFmpeg`).
   - Engines incompatible with the currently inserted disc format (for example, `FFmpeg` and `Native IFO` on a Blu-ray disc, or `HandBrake` on an AACS-encrypted Blu-ray) are automatically disabled with strikethrough styling and an explanatory tooltip (`🚫 Disabled: ...`).
   - Blu-ray-recommended engines (`MakeMKV` and `MakeMKV + FFmpeg`) are highlighted with a `★` badge when a Blu-ray disc is detected.
3. Configure or browse custom binary paths in the **⚙ Settings** tab via the **`📂 Browse...`** buttons if executables are installed outside standard system directories.

---

## 4. Evaluation of Legacy Engines (`MEncoder`, `transcode`, `dvdbackup`)

During engine architecture evaluation, historical CLI utilities including `mencoder` (MPlayer project), `transcode`, and `dvdbackup` were evaluated as potential fallback backends. While `mencoder` pioneered early 3:2 pulldown IVTC (`ivtc`, `pullup`), its legacy AVI container focus, lack of HEVC/AV1 and hardware acceleration support, and vulnerability to ARccOS bad-sector traps make it obsolete for contemporary workloads.

For a full technical comparison and pluggable adapter blueprint, see [`MENCODER_AND_LEGACY_CODEC_STUDY.md`](MENCODER_AND_LEGACY_CODEC_STUDY.md).
