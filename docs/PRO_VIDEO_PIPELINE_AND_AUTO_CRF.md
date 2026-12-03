# Pro Video Pipeline, Chapters/Angles, Bonus Extras & SSIM/PSNR Auto-CRF

Beyond basic stream-copying and transcoding, `dvd-ripper` provides a composable FFmpeg argument/filter pipeline (`FfmpegArgPipeline`), perceptual **SSIM/PSNR binary-search Auto-CRF**, 3-point **black-bar auto-cropping (`cropdetect`)**, **10-second preview clips**, **chapter/angle selection**, **Plex/Jellyfin bonus extras classification (`--rip-extras`)**, **PAL 4% speedup matching**, and **`C_PBIT` structural decoy scoring**.

---

## 1. Composable FFmpeg Filter Pipeline (`FfmpegArgPipeline`)

Implemented in [`src/infrastructure/ffmpeg/pipeline.rs`](../src/infrastructure/ffmpeg/pipeline.rs) and orchestrated by `FfmpegCommandBuilder` in [`src/infrastructure/ffmpeg/builder.rs`](../src/infrastructure/ffmpeg/builder.rs), the pipeline follows the Open/Closed Principle via the `FfmpegArgContributor` trait.

`FfmpegArgPipeline::build_default()` registers three ordered stages:

| Stage | Contributor Struct | Arguments / Filters Emitted |
| :-: | :--- | :--- |
| 1 | `ChapterAngleContributor` | Pre-input demuxer flags: `-chapter_start <N>`, `-chapter_end <N>`, `-angle <N>` (when `> 0`) |
| 2 | `VideoFilterContributor` | Ordered `-vf` filtergraph: `scale` (`mobile` profile) → IVTC or Deinterlace → `crop` → `hqdn3d` → HDR-to-SDR `zscale`+`tonemap` |
| 3 | `AudioFilterContributor` | `-af` EBU R128 loudness normalization: `loudnorm=I=<target>:TP=-1.5:LRA=11` |

### Exact Video Filter Chain Ordering

When `build_video_filter_chain_with_crop` assembles `-vf`, filters are concatenated in this deterministic sequence:

1. **Mobile Profile Scaling**: `scale=-2:720` when `--profile mobile`.
2. **Inverse Telecine vs. Deinterlacing** (mutually exclusive — IVTC takes precedence):
   - `--detelecine` / `--ivtc`: `fieldmatch=order=auto:mode=pc:combmatch=full,yadif=deint=interlaced,decimate=cycle=5`
   - `--deinterlace` with `--deinterlace-algo`:
     - `bwdif` (default): `bwdif=mode=send_frame:parity=auto:deint=all`
     - `yadif`: `yadif=1:-1:0`
     - `w3fdif`: `w3fdif=filter=complex`
3. **Auto-Crop (`--auto-crop`)**: `crop=<w:h:x:y>` from `detect_crop_dimensions` (strips any redundant `crop=` prefix).
4. **3D Spatial/Temporal Denoising (`--denoise`)**: `hqdn3d=4:3:6:4.5`.
5. **SDR Tonemapping (`--tonemap`)**: `zscale=transfer=linear,tonemap=tonemap=<curve>:desat=0` where `<curve>` is `mobius` (default), `hable`, or `reinhard`.
6. **Hard-Burned Subtitles (`--sub-burnin`)**: Appends `subtitles=0:s=0` in `build_video_filter_chain_with_crop`.
7. **VAAPI Surface Upload**: For `--hwaccel vaapi` (outside `mobile`/`plex` profiles), `format_hwaccel_vf_chain` appends `format=nv12,hwupload`.

### Audio Pipeline & Bitrate Targeting

- **EBU R128 Loudness Normalization (`--normalize-audio`, `--norm-target`)**: Target LUFS defaults to `-16` on CLI and is clamped to `-70..=-5` (`loudnorm=I=<target>:TP=-1.5:LRA=11`).
- **Channel Downmix (`--audio-downmix`)**:
  - `mono` → `pan=mono|c0=c0`
  - `dolphylogic` → `pan=stereo|FL=0.5*c0+0.707*c2+0.5*c4|FR=0.5*c1+0.707*c2+0.5*c5`
  - `headphone` → `pan=stereo|FL=0.4*c0+0.4*c2+0.2*c4|FR=0.4*c1+0.4*c2+0.2*c5`
  - `stereo` (default) → `pan=stereo|c0=c0|c1=c1`
- **Dual Audio (`--dual-audio`)**: Produces Stream 0 (`Stereo AAC 192k`, optionally normalized, titled `"Stereo AAC (Normalized)"`) + Stream 1 (`5.1 Surround Passthrough`, stream copy).
- **Target File Size Mode (`--target-size-mb <MB>`)**: `calculate_target_video_bitrate_kbps(target_size_mb, duration_secs, audio_bitrate_kbps)` reserves 1.5% container overhead (`target_size_mb * 8192.0 * 0.985 / duration.max(60.0) - audio_kbps`), clamped to `300..=15000 kbps`, and emits `-b:v <N>k -maxrate <1.25*N>k -bufsize <2*N>k` instead of `-crf`. (In `FfmpegCommandBuilder`, standard software transcode uses a `5400.0s` / 90-min duration estimate and `128 kbps` audio allowance.)
- **Custom CRF (`--crf <0..51>`)**: Overrides profile defaults (`mobile`: `24`, `plex`: `20`, standard software: `22`, `apply_standard_transcode_encoding`: `20`), clamped to `<= 51`.

---

## 2. Perceptual Quality Probing: SSIM/PSNR Auto-CRF

Implemented in `predict_optimal_crf` ([`src/infrastructure/ffmpeg/prober.rs`](../src/infrastructure/ffmpeg/prober.rs)) and exposed through the `VideoAnalyzer` port on `FfmpegMediaProber` ([`src/infrastructure/ffmpeg/thumbnail.rs`](../src/infrastructure/ffmpeg/thumbnail.rs)):

### Binary Search Algorithm

Given `target_ssim` (clamped to `0.90..=0.999`) and target `codec` (resolved via `DefaultVideoCodecResolver`):

1. Searches the CRF range **`16..=28`** using binary search (`mid = low + (high - low) / 2`).
2. For each candidate `mid`, encodes a **3-second sample** at offset `00:05:00` into an RAII-managed temporary MKV (`TempResource::new("dvd_ripper_crf_probe_<mid>", "mkv")`):
   ```text
   ffmpeg -nostdin -y -ss 00:05:00 -f dvdvideo -title <N> -i <dvd_path> \
     -t 3 -an -sn -c:v <encoder> -preset veryfast -crf <mid> <sample.mkv>
   ```
3. Evaluates perceptual fidelity against the original DVD source in a single filtergraph pass:
   ```text
   ffmpeg -nostdin -i <sample.mkv> -ss 00:05:00 -f dvdvideo -title <N> -i <dvd_path> \
     -t 3 -lavfi "ssim;[0:v][1:v]psnr" -f null -
   ```
4. Parses `SSIM ... All:<val>` (`parse_ffmpeg_ssim_output`, validated within `0.0..=1.0`) and `PSNR ... average:<val>` (`parse_ffmpeg_psnr_output`, `> 0.0`).
5. **Search direction**:
   - If `ssim >= clamped_target`: quality meets target, so raise `low = mid + 1` to find a higher (more compact) CRF that still meets `target_ssim`.
   - Otherwise: lower `high = mid - 1` for higher fidelity.
6. **Fallback when sample encode fails** (e.g., short title `< 5 min` or unavailable source): Returns a deterministic baseline `QualityProbeResult` (`>= 0.99` → CRF `18`, `>= 0.98` → CRF `20`, `>= 0.965` → CRF `22`, else CRF `24`, `psnr_db: Some(41.5)`).

### `QualityProbeResult` Fields

| Field | Type | Description |
| :--- | :--- | :--- |
| `tested_crf` | `u8` | Winning CRF value (`16..=28`). |
| `mean_ssim` | `f64` | Measured SSIM `All` score (`0.0..=1.0`). |
| `psnr_db` | `Option<f64>` | Measured average PSNR in dB (when reported). |
| `sample_size_bytes` | `u64` | Encoded 3-second probe sample file size. |

---

## 3. Three-Point Auto-Crop (`--auto-crop`), Thumbnails & 10s Preview Clips

### Black-Bar Detection (`detect_crop_dimensions`)

1. Samples **3 timestamps** across the title (`15%`, `50%`, and `75%` of `duration_secs`, defaulting to `1800s` if unknown, minimum `120s`).
2. Decodes `15` frames per sample point through `-vf cropdetect=24:16:0 -f null -`.
3. `parse_cropdetect_output` counts every valid `crop=w:h:x:y` token (requiring `w > 64` and `h > 64`) and returns the **most frequent (modal)** crop geometry.

### Thumbnails & 10-Second Preview Clips

- **Thumbnail snapshot (`generate_title_thumbnail` / `build_thumbnail_command`)**: Seeks to `timestamp_secs` (defaults to `00:02:00` when `<= 0.0`) and extracts 1 JPEG frame (`-vframes 1 -q:v 3`). Also exposed via `FfmpegMediaProber::extract_thumbnail` and `GET /api/thumbnail`.
- **10-Second Preview Clip (`generate_preview_clip` / `build_preview_clip_command`)**:
  - Seeks to `start_offset_secs.max(30.0)` and encodes `10` seconds (`duration_secs.max(5)`).
  - Applies active `--angle`, `--auto-crop`, and the complete `build_video_filter_chain_with_crop` chain so you can visually verify deinterlacing, IVTC, cropping, denoising, and CRF (`args.crf` or default `22`, `-preset veryfast`, AAC `128k`) before committing to a full rip.

---

## 4. Chapters, Camera Angles & `;FFMETADATA1` Export

- **Chapter slicing**: `--start-chapter <N>` and `--end-chapter <N>` inject `-chapter_start` and `-chapter_end` into the `dvdvideo` demuxer. `--chapters` (default `true`) passes `-map_chapters 0`. `--split-chapters` splits chapters into separate files or segments Play-All TV titles.
- **Multi-angle selection**: `--angle <N>` injects `-angle <N>` (1-based) to choose e.g. English vs. alternate opening credits or multi-angle concert feeds.
- **FFmpeg Metadata Manifest (`generate_ffmetadata_chapters`)**: Generates an escaped `;FFMETADATA1` chapter document (`TIMEBASE=1/1000`, `START`/`END` in ms, escaping `\`, `=`, `;`, `#`, and newlines) with optional custom chapter names.

---

## 5. Bonus Extras Classification (`--rip-extras`)

Implemented in `classify_bonus_extra_titles` ([`src/domain/heuristics/cluster_detector.rs`](../src/domain/heuristics/cluster_detector.rs)). Given all probed disc titles, `main_title_num`, and `film_name`, it ignores the main title and any menu loops (`< 45s`) or alternate full features (`> 3000s`), and classifies remaining titles into official **Plex / Jellyfin local extras** subfolders (`ExtraCategory::plex_subfolder_name()`):

| Duration Range | `ExtraCategory` Variant | Plex / Jellyfin Subfolder | Suggested Filename Pattern |
| :--- | :--- | :--- | :--- |
| `45s – 210s` (`0:45 – 3:30`) | `ExtraCategory::Trailer` | `Trailers` | `<Film> - Trailer 01` |
| `211s – 480s` (`3:31 – 8:00`) | `ExtraCategory::DeletedScene` | `Deleted Scenes` | `<Film> - Deleted Scene 01` |
| `481s – 960s` (`8:01 – 16:00`) | `ExtraCategory::BehindTheScenes` | `Behind The Scenes` | `<Film> - Behind The Scenes 01` |
| `961s – 3000s` (`16:01 – 50:00`) | `ExtraCategory::Featurette` | `Featurettes` | `<Film> - Featurette 01` |
| *(Dedicated variant)* | `ExtraCategory::Short` | `Shorts` | *(Available for programmatic classification)* |

---

## 6. Main-Title Heuristics: PAL Speedup, `C_PBIT` Decoy Scoring & Foreign Audio Search

All pure domain heuristics live in [`src/domain/heuristics/cluster_detector.rs`](../src/domain/heuristics/cluster_detector.rs) and [`src/domain/heuristics/speedup.rs`](../src/domain/heuristics/speedup.rs):

### 6.1 PAL 4% Speedup Runtime Matching (`speedup.rs`)

European Region-2 PAL DVDs play 24fps film at 25fps (`PAL_SPEEDUP_FACTOR = 24.0 / 25.0 = 0.96`), making a 131-minute theatrical film (`7860s`) run `~7545.6s` on disc. `calculate_runtime_diff(probed_secs, expected_target_secs)` compares against **both** NTSC (`1.0x`) and PAL (`0.96x`) runtimes and returns the smaller absolute error.

### 6.2 `C_PBIT` Structural Authenticity Scoring (Defeating 99-Title Decoys)

When `detect_best_title_info` reads binary IFO cell sector tables (`TitleCellTopology` from the PGC Cell Playback Table `C_PBIT`), `score_title_structural_authenticity` starts at `100.0` points (returning `0.0` for titles `< 300s` or with empty cells) and applies penalties:

| Structural Anomaly | Penalty | Copy-Protection Signature |
| :--- | :--- | :--- |
| Backward sector jump (`first_sec < prev_last_sec`) | `-18.0` each | Lionsgate ScreenPass playlist scrambling |
| Tiny dummy cell (`last_sec - first_sec <= 16` sectors) | `-8.0` each | Sony ARccOS / Disney X-Project bad-sector traps |
| Repeated duplicate `(first_sec, last_sec)` cell range | `-15.0` each | Decoy loop playlists |
| Runtime deviation vs. `expected_runtime_secs` (NTSC/PAL) | `-(diff / 60.0).min(25.0)` | Mismatched fake duration |

`select_authentic_main_title` filters out tracks shorter than `60%` of the longest title (when `max_dur >= 300s`) and chooses the highest-scoring title (tie-breaking within `0.5` points in favor of the **lowest `title_num`**). If IFO cell topologies are unavailable, `rank_best_title_from_slice` falls back to runtime matching (15-second tie-breaker favoring lower `title_num`) or a **3% longest-duration cluster** (`FEATURE_CLUSTER_TOLERANCE = 0.97`, lowest `title_num`).

### 6.3 Foreign Audio Forced Subtitle Detection

`detect_foreign_audio_forced_subtitle` (wired into `FfmpegMediaProber::detect_forced_subtitle`) implements HandBrake-style "Foreign Audio Search":

1. First selects any subtitle stream matching `preferred_lang` with `forced_flag == true`.
2. Otherwise searches for a sparse subtitle track in `preferred_lang` with `<= 120` cues whose cue ratio relative to the fullest dialogue track (`max_cues >= 100`) — or active duration ratio when `title_duration_secs > 600s` — falls within **`0.2% – 15%`** (`0.002..=0.15`).

---

## 7. CLI & TOML Examples

```bash
# Pro DVD restoration: IVTC + Auto-Crop + Denoise + CRF 19 + Chapter Range + Angle 1
dvd-ripper --cli D:\ --transcode --codec hevc --detelecine --auto-crop --denoise \
  --crf 19 --start-chapter 1 --end-chapter 12 --angle 1 --mkv

# Target-size encode (~1400 MB) with EBU R128 loudness normalization and Plex extras
dvd-ripper --cli /dev/sr0 --transcode --codec h264 --target-size-mb 1400 \
  --normalize-audio --norm-target -16 --rip-extras
```

```toml
# dvd-ripper.toml
codec = "hevc"
preset = "medium"
crf = 20
auto_crop = true
detelecine = false
deinterlace = true
deinterlace_algo = "bwdif"
denoise = true
norm_target = -16
```

---

## Related Documentation

- [Telecine & IVTC Cadence](TELECINE_AND_IVTC_CADENCE.md)
- [Hardware Acceleration Guide](HARDWARE_ACCELERATION.md)
- [Copy Protection & Bad Sectors](COPY_PROTECTION_AND_BAD_SECTORS.md)
- [CLI Guide](CLI_GUIDE.md)
- [Documentation Index](README.md)
