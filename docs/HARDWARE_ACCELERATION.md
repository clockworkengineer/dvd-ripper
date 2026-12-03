# Hardware Video Encoding & GPU Acceleration Tuning Guide

`dvd-ripper` supports hardware-accelerated video encoding across NVIDIA NVENC, Intel QuickSync (QSV), Intel/AMD VAAPI (Linux), and ARM/Raspberry Pi V4L2M2M via `--hwaccel`, implemented in [`src/infrastructure/ffmpeg/builder.rs`](../src/infrastructure/ffmpeg/builder.rs).

---

## 1. Overview & Supported Acceleration Modes

`apply_hwaccel_encoder_for_codec` maps `--hwaccel` and `--codec` (`h264`, `hevc`/`h265`, `av1`) to FFmpeg video encoders:

| `--hwaccel` Value | Platform / GPU Target | FFmpeg Video Codecs (`h264` / `hevc` / `av1`) | Additional Flags & Filter Integration |
|---|---|---|---|
| `copy` *(Default)* / `none` | CPU / Software Encoding | `libx264`, `libx265`, `libsvtav1` | `-preset <preset>` + `-crf <N>` (or `-b:v` target size); software `-vf` chain |
| `nvenc` | NVIDIA GeForce / Quadro / RTX / Tesla | `h264_nvenc`, `hevc_nvenc`, `av1_nvenc` | `-preset <preset>` |
| `qsv` | Intel QuickSync Video (Windows / Linux) | `h264_qsv`, `hevc_qsv`, `av1_qsv` | `-preset <preset>` |
| `vaapi` | Intel / AMD GPUs (Linux) | `h264_vaapi`, `hevc_vaapi`, `av1_vaapi` | `-vaapi_device /dev/dri/renderD128` + `-vf [filters,]format=nv12,hwupload` |
| `v4l2` / `v4l2m2m` | Raspberry Pi 4/5 & ARM SBCs | `h264_v4l2m2m` | `-b:v 4M` |

---

## 2. Command Usage & Driver Setup

### 2.1 NVIDIA NVENC
Requires NVIDIA drivers and an FFmpeg build with NVENC enabled (`ffmpeg -encoders | grep nvenc`):

```bash
# H.264 NVENC
dvd-ripper --cli D:\ --search "Aliens" --transcode --hwaccel nvenc --codec h264

# HEVC or AV1 NVENC (RTX 40-series+ required for av1_nvenc)
dvd-ripper --cli D:\ --search "Aliens" --transcode --hwaccel nvenc --codec hevc
dvd-ripper --cli D:\ --search "Aliens" --transcode --hwaccel nvenc --codec av1
```

### 2.2 Intel QuickSync (QSV)
Requires Intel Media SDK / oneVPL drivers and QSV support in FFmpeg:

```bash
dvd-ripper --cli D:\ --search "Aliens" --transcode --hwaccel qsv --codec hevc
```

### 2.3 Intel / AMD VAAPI (Linux)
Requires VAAPI drivers (`intel-media-driver` or `mesa-va-drivers`) and read/write permissions on `/dev/dri/renderD128` (typically via the `render` or `video` group):

```bash
dvd-ripper --cli /dev/sr0 --search "Aliens" --transcode --hwaccel vaapi --codec hevc
```

### 2.4 Raspberry Pi / ARM V4L2 M2M
Requires an ARM Linux kernel and FFmpeg build with `h264_v4l2m2m` support:

```bash
dvd-ripper --cli /dev/sr0 --search "Aliens" --transcode --hwaccel v4l2
```

---

## 3. Profile Overrides (`mobile` & `plex`) vs. Hardware Encoding

In [`FfmpegCommandBuilder::build`](../src/infrastructure/ffmpeg/builder.rs), the `mobile` and `plex` presets intentionally select software encoding for deterministic compatibility across client devices:
- `--profile mobile`: Forces software `libx264` (`scale=-2:720`, default CRF `24`, AAC `128k`) and disables VAAPI `hwupload`.
- `--profile plex`: Forces the software `VideoCodecResolver` (`libx264`, `libx265`, or `libsvtav1`, default CRF `20`, AAC `192k`) and disables VAAPI `hwupload`.
- `--profile archival` or `--codec copy`: Performs lossless stream copy (`-c copy`) with no video encoding.
- **Default / Custom Profile** (the default when `--profile` is omitted or set to `default` alongside `--transcode`): Applies `--hwaccel` (`nvenc`, `qsv`, `vaapi`, `v4l2`/`v4l2m2m`).
- **Two-Stage Engines (`makemkv+ffmpeg` and `native` Stage 2)**: `apply_standard_transcode_encoding` also honors `options.hwaccel` (`nvenc`, `qsv`, `vaapi`, `v4l2`/`v4l2m2m`) with `-crf` (default `20`).

---

## 4. VAAPI Hardware Filter Graph Adaptation

When `--hwaccel vaapi` is active, [`format_hwaccel_vf_chain`](../src/infrastructure/ffmpeg/builder.rs) automatically orders software video filters before hardware surface upload:
- If no software filters are enabled: emits `-vf format=nv12,hwupload`.
- If software filters (`--detelecine`, `--deinterlace`, `--auto-crop`, `--denoise`, `--tonemap`) are enabled: appends `,format=nv12,hwupload` to the end of the filter chain (for example, `-vf bwdif=mode=send_frame:parity=auto:deint=all,hqdn3d=4:3:6:4.5,format=nv12,hwupload`).

For full filter chain ordering and Auto-CRF details, see [`PRO_VIDEO_PIPELINE_AND_AUTO_CRF.md`](PRO_VIDEO_PIPELINE_AND_AUTO_CRF.md).

---

## 5. Configuration & `--hwaccel-fallback` Wiring Status

In `dvd-ripper.toml`:
```toml
hwaccel = "nvenc"
hwaccel_fallback = false
```

- **CLI / Config / GUI Flag**: `--hwaccel-fallback` (and `hwaccel_fallback` in `dvd-ripper.toml`, `TranscodeOptions`, and the **`⚡ GPU Acceleration`** toggle in the Desktop GUI) is parsed, persisted, and propagated through `TranscodeOptions` and `VideoEncodingSpec`.
- **Current Runtime Behavior**: Automatic retry from a failing GPU encoder back to CPU software encoding is **not yet wired** into `FfmpegCommandBuilder` or `process_runner.rs`. To enable GPU encoding in CLI/TOML workflows, explicitly set `--hwaccel <nvenc|qsv|vaapi|v4l2>` (or `hwaccel = "nvenc"` in `dvd-ripper.toml`), and switch back to `--hwaccel copy` if your FFmpeg build or driver lacks the selected hardware encoder.
