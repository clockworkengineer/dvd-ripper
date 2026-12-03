# Technical Evaluation & Feasibility Study: MEncoder vs. Modern DVD Extraction Architectures

> **Author**: Engineering Architecture Team  
> **Topic**: Feasibility & Utility of Integrating MEncoder into `dvd-ripper`  
> **Document Version**: 1.1.0  
> **Applies to**: `dvd-ripper` Architecture & Engine Evaluation  

---

## 1. Executive Summary & Question

**Question**: *Would it be possible and even useful to add MEncoder support to `dvd-ripper`?*

**Verdict**:
- **Possibility**: **Yes**. Integrating MEncoder as a **6th** pluggable concrete transcoder engine (`MEncoderTranscoder` implementing `domain::ports::transcoder::Transcoder`, registered via `TranscoderFactory` in `TranscoderRegistry`) is straightforward due to `dvd-ripper`'s Clean Architecture port abstraction.
- **Utility**: **Marginal to Deprecated for Modern Workflows**. MEncoder (part of the historical MPlayer 1.x codebase, largely unmaintained since ~2016–2019) has been decisively superseded by modern FFmpeg (`libavcodec`/`libavformat`), HandBrake (`libdvdnav`/`libbluray`), MakeMKV, and `dvd-ripper`'s Native Rust IFO Cell Extractor. It retains niche value only for retro-computing workflows requiring legacy MPEG-4 ASP (`Xvid`/`DivX`) or `.avi` container packaging.

---

## 2. Comparative Engineering Matrix

The table below contrasts **MEncoder** against the **five** concrete engines currently registered in `TranscoderRegistry` ([`registry.rs`](../src/infrastructure/engines/registry.rs)):

| Architecture Attribute | MEncoder (MPlayer) | FFmpeg (`dvdvideo`) | Native Rust IFO (`native`) | HandBrakeCLI (`handbrake`) | MakeMKV (`makemkv`) | MakeMKV + FFmpeg (`makemkv+ffmpeg`) |
|---|---|---|---|---|---|---|
| **Maintenance Status** | Legacy / Inactive (~2019) | Active | Active (In-tree Rust 2024) | Active | Active | Active |
| **Disc Format Support** | DVD-Video | DVD-Video, Audio CD | DVD-Video | DVD-Video, Unencrypted BD | DVD-Video, Blu-ray (AACS/BD+) | DVD-Video, Blu-ray (AACS/BD+) |
| **Demuxer / Reader Basis** | `libdvdread` / `libdvdnav` fork | `libavformat` `dvdvideo` | Pure Rust IFO/VOB sector parser (`VTS_PGCITI` / `C_PBIT`) | `libdvdnav` / `libbluray` | Native bus-level scanner | Stage 1 MakeMKV + Stage 2 FFmpeg |
| **ARccOS Bad-Sector Gap Traps** | Prone to read lockups / stalls | Requires `-err_detect ignore_err` | **Deterministic `.BUP` fallback & 2048-byte sector stepping** | Good recovery | Excellent bus-key bypass | Excellent bus-key bypass |
| **Output Containers** | AVI, raw MPEG, partial MP4/MKV | MP4, MKV, MPEG-PS | Pure Rust `.mpg`/`.vob`, or `.mkv`/`.mp4` via FFmpeg | MP4, MKV, WebM | MKV only | MP4, MKV |
| **Modern Codecs (HEVC, AV1)** | ❌ Unsupported / Incomplete | ✅ `libx265`, `libsvtav1` | ✅ Via FFmpeg Stage 2 | ✅ `x265`, `svt_av1` | ❌ Lossless passthrough | ✅ `libx265`, `libsvtav1` |
| **Hardware Acceleration** | ❌ None (Software only) | ✅ NVENC, QSV, VAAPI, V4L2 | ✅ Via FFmpeg Stage 2 | ✅ Vendor encoders | ❌ N/A (Lossless remux) | ✅ NVENC, QSV, VAAPI, V4L2 |
| **Audio Loudness Normalization** | ❌ Primitive volume filter | ✅ EBU R128 (`loudnorm`) | ✅ EBU R128 via FFmpeg Stage 2 | ❌ Basic DRC/gain | ❌ Passthrough only | ✅ EBU R128 via FFmpeg Stage 2 |
| **Subtitles Handling** | Raw VobSub extraction (`vobsubout`) | DVD/SRT in MKV, burn-in, Tesseract OCR sidecars | MKV subtitle pass-through via FFmpeg | Soft VobSub in MKV | Lossless VobSub / PGS in MKV | MKV subtitle pass-through |
| **I/O & Threading Model** | Legacy 1–2 threads | Multi-core + slice threading | **Synchronous `std::fs` sector I/O** (64 KiB reads, 1 MiB `BufWriter`) | Multi-core worker pool | Optical I/O bound | Sequential 2-stage pipeline |

---

## 3. Deep-Dive Technical Analysis

### 3.1 DVD Navigation & Protection Traps
MEncoder interfaces with optical media using `dvd://<title_num> -dvd-device <drive>`. While historically effective:
- **Lionsgate/Disney Decoy Playlists**: MEncoder lacks structural playlist clustering heuristics and can select decoy titles containing scrambled chapter sequences.
- **Sony ARccOS Corrupted Sectors**: When encountering an intentionally damaged sector in an unreferenced gap, MEncoder's read loop often hangs or aborts with read errors. By contrast, `dvd-ripper`'s [`native_cell_extractor.rs`](../src/infrastructure/engines/native_cell_extractor.rs) parses `C_PBIT` sector spans directly, skips unreferenced bad-sector gaps, drops from 64 KiB chunks to single 2048-byte sector reads on errors, and trips its 2-sector / 8-block circuit breakers to hand off cleanly to `AutoFallbackTranscoder`.

### 3.2 Telecine & Cadence Restoration
- **MEncoder**: Offered the well-known `pullup` filter (`-vf pullup,softskip`) for 3:2 NTSC pulldown.
- **FFmpeg Alternative**: FFmpeg's `fieldmatch + decimate` chain matches or exceeds `pullup` while supporting multi-threading and frame-accurate cadence matching:
  ```bash
  ffmpeg -i input.vob -vf "fieldmatch=order=auto:combmatch=full,yadif=deint=interlaced,decimate" -c:v libx264 -crf 20 output.mp4
  ```
- **`dvd-ripper` Heuristic**: [`telecine.rs`](../src/domain/heuristics/telecine.rs) inspects MPEG-2 Repeat First Field (`RFF`) and Top Field First (`TFF`) flag ratios (`VideoCadence`) and recommends targeted IVTC vs. deinterlace filters. See [`TELECINE_AND_IVTC_CADENCE.md`](TELECINE_AND_IVTC_CADENCE.md).

### 3.3 Container Limitations: Why AVI is Obsolete for Modern Homelabs
MEncoder's primary output target was the Audio Video Interleave (`.avi`) container format:
1. **No Native H.264 / HEVC / AV1 Timing**: AVI lacks proper native support for variable frame rate (VFR), modern B-frame PTS/DTS offsets, and HEVC/AV1 bitstream framing.
2. **Subtitles Incompatibility**: Modern media servers (Plex, Jellyfin, Emby) rely on Matroska (`.mkv`) or MP4 (`.mp4`) plus UTF-8 SubRip (`.srt`) sidecars.
3. **No Modern Spatial Audio**: Multi-channel AAC, E-AC-3, TrueHD, and Dolby Atmos cannot be cleanly packaged in legacy AVI.

---

## 4. Feasibility: Designing an Optional MEncoder Adapter

Should legacy MPEG-4 ASP / Xvid compatibility ever be required, `dvd-ripper`'s [`Transcoder`](../src/domain/ports/transcoder.rs) port and [`TranscoderRegistry`](../src/infrastructure/engines/registry.rs) allow adding a 6th engine with zero changes to existing engines:

### 4.1 Interface Implementation (`MEncoderTranscoder`)
```rust
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};

use crate::domain::ports::transcoder::{
    EngineCapabilities, ProgressObserver, TranscodeJob, TranscodeOptions, Transcoder,
};

pub struct MEncoderTranscoder {
    mencoder_path: String,
    options: TranscodeOptions,
}

impl MEncoderTranscoder {
    pub fn new(mencoder_path: impl Into<String>, options: TranscodeOptions) -> Self {
        Self {
            mencoder_path: mencoder_path.into(),
            options,
        }
    }

    pub fn is_available(mencoder_path: &str) -> bool {
        Command::new(mencoder_path)
            .args(["-ovc", "help"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

impl Transcoder for MEncoderTranscoder {
    fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities::new("mencoder", false, false, false, false)
    }

    fn transcode(
        &self,
        job: &TranscodeJob,
        observer: Option<&dyn ProgressObserver>,
        _cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        if let Some(obs) = observer {
            obs.on_log(&format!(
                "[MEncoder] Encoding title #{} -> {}",
                job.title_number,
                job.output_path.display()
            ));
        }

        let mut cmd = Command::new(&self.mencoder_path);
        cmd.arg(format!("dvd://{}", job.title_number))
            .arg("-dvd-device")
            .arg(job.source_dvd)
            .args(["-ovc", "xvid", "-xvidencopts", "pass=1:bitrate=1500"])
            .args(["-oac", "mp3lame"])
            .arg("-o")
            .arg(job.output_path);

        let status = cmd.status().context("Failed to spawn mencoder process")?;
        if !status.success() {
            bail!("MEncoder failed with exit status: {:?}", status.code());
        }
        let _ = &self.options;
        Ok(())
    }
}
```

A matching `TranscoderFactory` implementation can then be plugged into `TranscoderRegistry::register(Box::new(MEncoderTranscoderFactory))` without modifying application use cases or GUI components.

---

## 5. Architectural Recommendation

1. **Retain the Five Active Concrete Engines + `auto` Cascade**:
   - **FFmpeg (`ffmpeg`)**: General high-performance DVD/Audio CD transcoding with Pro Video Pipeline filters and GPU acceleration.
   - **Native IFO Cell Extractor (`native`)**: Pure Rust `VTS_PGCITI`/`C_PBIT` sector extractor for ARccOS/copy-protected DVDs.
   - **HandBrakeCLI (`handbrake`)**: `libdvdnav`/`libbluray` transcoding and motion-adaptive decombing.
   - **MakeMKV (`makemkv`)**: Native CSS/AACS/BD+ decryption and 1:1 lossless MKV remuxing for DVD and Blu-ray.
   - **MakeMKV + FFmpeg (`makemkv+ffmpeg`)**: Two-stage encrypted optical extraction followed by modern H.264/HEVC/AV1 compression.
2. **Do Not Introduce MEncoder as a Default Dependency**:
   - MEncoder binaries are absent from many modern Linux distributions and lack Blu-ray, HEVC, AV1, and hardware encoder support.
   - FFmpeg (`--codec copy` / `h264` / `hevc` / `av1`) and MakeMKV cover all modern archival and homelab workloads cleanly.
3. **Conclusion**: MEncoder is historically significant but technically redundant in `dvd-ripper`'s modern multi-engine architecture.
