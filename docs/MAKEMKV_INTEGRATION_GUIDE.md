# MakeMKV Robot-Mode Integration Guide - `dvd-ripper`

`dvd-ripper` integrates with the MakeMKV command-line engine (`makemkvcon`) to provide hardware-level optical decryption, CSS/AACS/BD+ bus key extraction, Blu-ray `.mpls` playlist probing, and lossless Matroska (`.mkv`) remuxing.

This guide documents the robot-mode IPC architecture, pipe deadlock avoidance, progress and title probing protocol parsing, `ExternalBinarySpec` discovery, supervised process execution, and the two-stage `makemkv+ffmpeg` compression pipeline.

---

## 1. Architectural Overview

MakeMKV is integrated as a concrete implementation of the domain `Transcoder` port ([`MakeMkvTranscoder`](../src/infrastructure/engines/makemkv.rs)), sharing process supervision via [`run_supervised_process_lines`](../src/infrastructure/engines/process.rs) and cross-platform binary discovery via [`ExternalBinarySpec`](../src/infrastructure/engines/binary_resolver.rs):

```mermaid
sequenceDiagram
    participant App as Application / Controller
    participant MkvAdapter as MakeMkvTranscoder
    participant Sup as run_supervised_process_lines + ChildGuard
    participant MkvCon as makemkvcon Process
    participant Obs as ProgressObserver

    App->>MkvAdapter: transcode(job, observer, cancel_flag)
    MkvAdapter->>Sup: Spawn makemkvcon -r --messages=-stdout --progress=-stdout mkv ...
    Sup-->>MkvCon: PID Supervision & Stdout Pipe
    loop Line-by-Line IPC
        MkvCon->>Sup: MSG:3007 (Direct disc access mode)
        Sup->>Obs: on_progress(0%, "N/A", "Scanning disc structure & decrypting CSS keys...")
        MkvCon->>Sup: PRGC:5014,0,"Saving 1 titles"
        MkvCon->>Sup: PRGV:32768,65536,65536 (50% progress)
        Sup->>Obs: on_progress(50%, "N/A", "Saving 1 titles")
    end
    MkvCon->>Sup: Process Exit (0)
    MkvAdapter->>MkvAdapter: Locate freshest new .mkv -> Rename to target .mkv
    MkvAdapter-->>App: Ok(())
```

---

## 2. Process Invocation & Pipe Deadlock Prevention

### 2.1 The Deadlock Problem
In default CLI configurations, `makemkvcon` writes interactive output or multiplexes streams with `--progress=-same`. In Windows GUI and headless service contexts where stdout/stderr pipes have finite OS buffers, unconsumed secondary pipes can deadlock the child process.

### 2.2 The Solution: Dedicated Robot Stdout Streaming
`dvd-ripper` launches `makemkvcon` with stdout-only robot streaming while discarding stdin and stderr (`Stdio::null()`):

```bash
makemkvcon -r --messages=-stdout --progress=-stdout mkv dev:D: 0 "C:\Media\DVD Rips\Films\Inception (2010)"
```

- `-r`: Enables robot mode (machine-parsable lines instead of terminal UI).
- `--messages=-stdout`: Routes `MSG:` diagnostic lines to stdout.
- `--progress=-stdout`: Routes `PRGV:`, `PRGC:`, and `PRGT:` updates directly to stdout.
- `mkv`: Commands MakeMKV to remux into Matroska (`.mkv`).
- `<SOURCE>`: Formatted by `MakeMkvTranscoder::format_source_arg`:
  - Existing MakeMKV URIs (`disc:`, `dev:`, `file:`, `iso:`) are passed verbatim.
  - `.iso` files → `iso:<path>`.
  - Windows drive letters (`D:` / `D:\`) → `dev:D:`.
  - Unix block devices (`/dev/sr0`, `/dev/rdisk2`) → `dev:<device>`.
  - `VIDEO_TS` or existing directory paths → `file:<path>` (falling back to `disc:0` if unresolved).
- `<TITLE>`: Passes 0-based title index (`(job.title_number - 1).to_string()`) whenever `job.title_number > 0`, and passes `"all"` **only** when `job.title_number == 0`.
- `<OUT_DIR>`: Parent directory of `job.output_path`.

---

## 3. Real-Time Protocol Parsing & Blu-ray Title Probing

### 3.1 Progress Percentages (`PRGV`)
Progress lines follow the format `PRGV:current,total,max` (for example, `PRGV:32768,65536,65536`). Dividing by `max` (typically `65536`) produces linear progress clamped to `0.0..=99.9` until process completion reports `100.0`:

```rust
pub fn parse_progress_line(line: &str) -> Option<f64> {
    if !line.starts_with("PRGV:") {
        return None;
    }
    let mut parts = line[5..].split(',');
    let first = parts.next()?.trim().parse::<f64>().ok()?;
    let second = parts.next()?.trim().parse::<f64>().ok()?;
    if let Some(third_str) = parts.next() {
        let max = third_str.trim().parse::<f64>().ok()?;
        if max > 0.0 {
            let val = if first > 0.0 { first } else { second };
            return Some(((val / max) * 100.0).clamp(0.0, 99.9));
        }
    } else if second > 0.0 {
        return Some(((first / second) * 100.0).clamp(0.0, 99.9));
    }
    None
}
```

Numeric progress updates are forwarded only once the saving phase begins (`is_saving = true`) and are monotonically tracked (`max_saving_pct = max_saving_pct.max(pct)`) so sub-task resets do not make the progress bar jump backward.

### 3.2 Operation Titles & Disc Scanning Phases (`PRGC` / `PRGT` / `MSG`)
- `PRGC:` / `PRGT:`: Parsed by `MakeMkvTranscoder::parse_operation_title` (extracting the quoted description, e.g., `PRGC:5014,0,"Saving 1 titles"`). Any phase containing `"saving"` flips `is_saving = true`.
- `MSG:3007`: Reports `"Scanning disc structure & decrypting CSS keys..."`.
- `MSG:3028`: Reports `"Analyzing DVD titles..."`.
- `MSG:5014`: Reports `"Saving title to MKV..."` and sets `is_saving = true`.
- Other `MSG:` lines are forwarded to `observer.on_log("[MakeMKV] ...")`.

### 3.3 Disc Title Probing & Blu-ray `.mpls` Deduplication (`probe_disc_titles`)
[`MakeMkvTranscoder::probe_disc_titles`](../src/infrastructure/engines/makemkv.rs) (and its standalone wrapper `probe_disc_titles_with_makemkv`) runs:

```bash
makemkvcon -r --messages=-stdout --progress=-stdout info <source>
```

It feeds captured stdout lines into `MakeMkvTranscoder::parse_makemkv_info_lines`:
1. Extracts `TINFO:<title_idx>,<attr_id>,<code>,"<val>"` records:
   - Attribute `9`: title duration (parsed via `infrastructure::ffmpeg::parse_duration`).
   - Attribute `16`: source filename (e.g., `"00800.mpls"` or `"00045.m2ts"`).
2. **Blu-ray `.mpls` Deduplication**: If **any** title on the disc originates from an `.mpls` playlist (standard Blu-ray authoring), raw `.m2ts` stream duplicates are filtered out so each logical movie or episode appears once.
3. Converts MakeMKV's 0-based `title_idx` into `dvd-ripper`'s 1-based `DvdTitleInfo { title_num: idx + 1, duration_secs }`.

See [`BLURAY_AND_OPTICAL_FORMATS.md`](BLURAY_AND_OPTICAL_FORMATS.md) for how `probe_disc_titles` integrates into Blu-ray disc inspection.

---

## 4. Output Discovery, Renaming & Multi-Episode TV Ripping

When ripping movies or multi-episode TV box sets (`RipTvBatchUseCase` dispatches sequential per-title jobs with 1-based `title_number > 0`):

1. **Pre-Run Snapshot**: Before spawning `makemkvcon`, `MakeMkvTranscoder` records all existing `.mkv` files in `out_dir` and captures `rip_start_time`.
2. **Title Indexing**: Passes `(job.title_number - 1)` for a specific title (`title_number > 0`), or `"all"` only if `title_number == 0`.
3. **File Discovery & MTime Selection**: MakeMKV writes internal filenames such as `title00.mkv`, `title_t00.mkv`, or `<DISCLABEL>_t00.mkv`. After exit, `MakeMkvTranscoder` finds `.mkv` files that are either newly created (not in the pre-run snapshot) or modified at/after `rip_start_time`, sorted by modification time so the freshest file is chosen. A secondary fallback scans for MakeMKV prefixes (`title*`, `t0*`, `*_t*`).
4. **Target Renaming & Stale Partial Cleanup**:
   - Computes `dest` (ensuring a `.mkv` extension if `job.output_path` was `.mp4`).
   - Deletes any pre-existing `dest` file to avoid Windows `ERROR_ALREADY_EXISTS`.
   - Removes any stale partial file at `job.output_path` when `job.output_path != dest` (e.g., an incomplete `.mp4` left behind by an earlier fallback engine attempt). Note that `NativeIfoTranscoder`'s temporary `native_cells_*.vob` files are cleaned up independently by its own RAII `TempResource`.
   - Moves the file via `std::fs::rename` (with automatic `copy` + `remove_file` fallback for cross-filesystem targets).

---

## 5. Cross-Platform Binary Discovery (`ExternalBinarySpec`)

Executable resolution is centralized in [`ExternalBinarySpec`](../src/infrastructure/engines/binary_resolver.rs) via `MAKEMKV_BINARY_SPEC` in [`makemkv.rs`](../src/infrastructure/engines/makemkv.rs):

- **Default Aliases**: `["makemkvcon", "makemkv"]` (triggers `PATH` + OS standard folder search).
- **Liveness Probe**: Runs `makemkvcon -r info` with `accepted_exit_codes: &[1]`, because bare `makemkvcon -r info` returns exit code `1` when invoked without a source argument while confirming the executable works.
- **Standard OS Search Paths**:
  - **Windows** (`%ProgramFiles(x86)%` and `%ProgramFiles%`): `MakeMKV\makemkvcon64.exe`, `MakeMKV\makemkvcon.exe`.
  - **macOS**: `/Applications/MakeMKV.app/Contents/MacOS/makemkvcon`, `/usr/local/bin/makemkvcon`, `/opt/homebrew/bin/makemkvcon`.
  - **Linux / Unix**: `/usr/bin/makemkvcon`, `/usr/local/bin/makemkvcon`.

---

## 6. Supervised Process Execution (`run_supervised_process_lines` & `ChildGuard`)

Both `probe_disc_titles` and `transcode` delegate subprocess lifecycle management to [`run_supervised_process_lines`](../src/infrastructure/engines/process.rs):

- Wraps the spawned child in an RAII `ChildGuard`. If `cancel_flag` becomes `true` or the thread panics/returns early, `ChildGuard::drop` immediately kills and reaps `makemkvcon` so optical drive locks are never leaked.
- Streams lines from `OutputPipe::Stdout` via `BufReader` while checking `cancel_flag` on every line.
- Optionally enforces zero exit status (`check_exit_status = true` for `transcode`; `false` for `probe_disc_titles`) and removes any configured `partial_output` on error or cancellation.

---

## 7. Two-Stage MakeMKV + FFmpeg Pipeline (`MakeMkvFfmpegTranscoder`)

For commercial Blu-ray discs or copy-protected/scratched DVDs where raw lossless MakeMKV files (4–40 GB) are larger than desired, [`MakeMkvFfmpegTranscoder`](../src/infrastructure/engines/makemkv_ffmpeg.rs) (`--engine makemkv+ffmpeg`) chains decryption and compression:

```mermaid
flowchart LR
    A["Encrypted Optical Disc"] -->|"Stage 1: makemkvcon (0%-50%)"| B["Intermediate Lossless MKV"]
    B -->|"Stage 2: ffmpeg (50%-100%)"| C["Final Compressed MP4 / MKV"]
    B -.->|"RAII TempResource Drop"| D["Intermediate file deleted"]
```

1. **Stage 1 — Optical Decryption & Extraction (`0%–50%`)**: Runs `MakeMkvTranscoder` into an RAII temporary file created in the destination directory (`TempResource::in_directory(out_dir, "makemkv_intermediate", "mkv")`) for same-volume locality. Progress is scaled to `0%–50%` with status prefix `[Stage 1/2: MakeMKV Rip]`.
2. **Stage 2 — FFmpeg Compression (`50%–100%`)**: Builds the FFmpeg command via [`build_intermediate_ffmpeg_command`](../src/infrastructure/engines/process.rs) (calling `apply_standard_transcode_encoding`) and streams progress via `stream_ffmpeg_command_with_progress` scaled to `50%–100%` (`[Stage 2/2: FFmpeg Compress]`).
   - **Stream Mapping & Timestamps**: Applies `-fflags +genpts+igndts`, maps primary video (`0:v:0?`), audio (`all_audio`, `audio_track`, `audio_lang`, or `0:a:0?`), MKV subtitles (`0:s?` / language with `-c:s copy` when targeting `.mkv`), and chapters (`-map_chapters 0`).
   - **Encoding & Filter Scope**: Supports video stream copy (`--codec copy`), software encoders (`libx264`, `libx265`, `libsvtav1`), hardware encoders (`nvenc`, `qsv`, `vaapi`, `v4l2`/`v4l2m2m`), `-preset`, `-crf` (default `20`), video filters `-vf` for **deinterlace** (`deinterlace_algo`, defaulting to `yadif`) and **denoise** (`hqdn3d`), plus audio loudness normalization (`loudnorm=I=<target>:TP=-1.5:LRA=11`) and AAC `192k` encoding.
   - *Note*: Advanced primary-pipeline filters (`--auto-crop`, `--detelecine`, `--tonemap`, `--audio-downmix`, `--dual-audio`, `--sub-burnin`) are handled in the primary `FfmpegCommandBuilder` (`dvdvideo` demuxer) and are not currently applied by `build_intermediate_ffmpeg_command`.
3. **RAII Cleanup**: [`TempResource`](../src/infrastructure/storage/temp.rs) automatically deletes `makemkv_intermediate_*.mkv` on success, error, or user cancellation.
4. **Standalone Lossless Mode**: The pure `makemkv` engine remains available whenever 1:1 bit-exact archival remuxing is desired.
