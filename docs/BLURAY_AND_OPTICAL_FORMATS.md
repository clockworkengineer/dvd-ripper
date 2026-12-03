# Blu-ray (`BDMV`), Audio CD (`CDDA`) & Multi-Disc Optical Formats Guide

`dvd-ripper` automatically inspects inserted optical media (physical drives, mounted directories, and disc images) to distinguish **DVD-Video (`VIDEO_TS`)**, **Blu-ray Disc (`BDMV` / `AACS`)**, and **RedBook Audio CD (`CDDA`)** layouts, then routes each disc through compatible ripping engines and command builders.

---

## 1. Optical Media Format Detection

Format detection is implemented in [`src/infrastructure/optical/disc_analysis.rs`](../src/infrastructure/optical/disc_analysis.rs) and represented in the domain layer by `OpticalDiscFormat` ([`src/domain/entities/disc.rs`](../src/domain/entities/disc.rs)).

| `OpticalDiscFormat` Variant | `display_name()` | `short_badge()` | Filesystem Markers Checked |
| :--- | :--- | :--- | :--- |
| `OpticalDiscFormat::BluRay` | `Blu-ray Disc (BDMV)` | `BLU-RAY` | `BDMV/index.bdmv`, `BDMV/INDEX.BDMV`, `bdmv/index.bdmv`, or `BDMV/` / `bdmv/` directory |
| `OpticalDiscFormat::DvdVideo` | `DVD-Video (VIDEO_TS)` | `DVD-VIDEO` | `VIDEO_TS/` or `video_ts/` directory, or `VIDEO_TS.IFO` file |
| `OpticalDiscFormat::AudioCd` | `Audio CD (CDDA)` | `AUDIO CD` | Any top-level `*.cda` entry (case-insensitive) |
| `OpticalDiscFormat::Unknown` | `Unknown / Data Disc` | `NO DISC` | None of the above matched |

### Format & Copy-Protection Inspection Helpers

- **`detect_optical_disc_format(drive_path)`**: Normalizes the input path via `normalize_dvd_path` and checks markers in strict priority order: **Blu-ray → DVD-Video → Audio CD → Unknown**.
- **`detect_bluray_aacs(drive_path)`**: Returns `true` when an `AACS/` or `aacs/` directory exists under the disc root, signaling commercial AACS encryption.
- **`detect_disc_format_and_encryption(drive_path)`**: Returns `(OpticalDiscFormat, bool)` where `is_encrypted` is `format.is_bluray() && detect_bluray_aacs(drive_path)`. Called directly by `AppContainer::build_from_args` ([`src/lib.rs`](../src/lib.rs)) before constructing the active transcoder.
- **`inspect_disc_copy_protection(dvd_path)`** (invoked by `--check-protection`):
  - For **DVD-Video**, counts `.VOB` and `.IFO` files, sums total bytes, flags discs under `50 MiB` as suspiciously small, and inspects `VIDEO_TS.IFO` bytes `0x0014` (`& 0x01`) and `0x0015` for CSS indicators.
  - For **Blu-ray**, detects `BDMV/` and `/AACS`, sets `has_css_indicators = true` when `/AACS` is present (with the note `"AACS copy protection detected in /AACS directory: hardware decryption or MakeMKV required."`), and sums file counts/sizes in `BDMV/STREAM/`.

```bash
# Inspect copy protection and format structure on a mounted drive
dvd-ripper --cli D:\ --check-protection
dvd-ripper --cli /media/bluray --check-protection
```

---

## 2. Format-Aware Engine Routing (`TranscoderRegistry`)

Engine compatibility and fallback routing are centralized in [`src/infrastructure/engines/registry.rs`](../src/infrastructure/engines/registry.rs) via the static `ENGINE_DESCRIPTORS` catalog and `TranscoderRegistry::build_transcoder_for_disc`.

### Engine Compatibility Matrix

| Canonical ID | CLI / Config Aliases | Format Tag | DVD-Video | Unencrypted Blu-ray | AACS Blu-ray | Audio CD |
| :--- | :--- | :--- | :---: | :---: | :---: | :---: |
| `auto` | *(none)* | `DVD + Blu-ray` | Yes | Yes | Yes | Yes |
| `ffmpeg` | `default`, `ffmpeg-default` | `DVD Only` | Yes | No | No | Yes |
| `native` | `ifo`, `cell`, `native-ifo` | `DVD Only` | Yes | No | No | No |
| `handbrake` | `handbrakecli`, `hb` | `DVD + Unencrypted BD` | Yes | Yes | No | No |
| `makemkv` | `makemkvcon`, `mkv` | `DVD + Blu-ray (AACS/BD+)` | Yes | Yes | Yes | No |
| `makemkv+ffmpeg` | `makemkv-ffmpeg`, `makemkv_ffmpeg`, `makemkv-compress` | `DVD + Blu-ray (AACS/BD+)` | Yes | Yes | Yes | No |

> When `OpticalDiscFormat::Unknown` is active (no disc inserted yet), `EngineDescriptor::is_relevant_for` returns `true` for every engine so users can pre-configure defaults in advance.

### `--engine auto` Cascade Logic

```mermaid
flowchart TD
    Start["detect_disc_format_and_encryption(disc_path)"] --> CheckFmt{OpticalDiscFormat}
    CheckFmt -- BluRay --> BDTrans{"options.transcode?"}
    BDTrans -- true --> BDMkvF["1. makemkv+ffmpeg (if makemkvcon available)"]
    BDTrans -- false --> BDMkv["1. makemkv (if makemkvcon available)"]
    BDMkvF --> BDEnc{"is_encrypted (AACS)?"}
    BDMkv --> BDEnc
    BDEnc -- false --> BDHb["2. handbrake (if HandBrakeCLI available)"]
    BDEnc -- true --> BDEnd["AutoFallbackTranscoder (or Err if empty)"]
    BDHb --> BDEnd

    CheckFmt -- "DvdVideo / AudioCd / Unknown" --> DvdBase["1. ffmpeg → 2. native"]
    DvdBase --> DvdHb["3. handbrake (if available)"]
    DvdHb --> DvdMkv["4. makemkv / makemkv+ffmpeg (if available)"]
```

- **Blu-ray (`BDMV`) in `auto` mode**: DVD-only `ffmpeg` (`dvdvideo` demuxer) and `native` (`VIDEO_TS.IFO` extractor) are skipped automatically. If `makemkvcon` is installed, `makemkv+ffmpeg` is selected when transcoding is enabled and `makemkv` when remuxing losslessly. Unencrypted Blu-ray discs also append `handbrake` as a fallback if `HandBrakeCLI` is installed. If neither is available, `build_transcoder_for_disc` returns an error instructing the user to install MakeMKV (`makemkvcon`).
- **DVD-Video in `auto` mode**: Always cascades `ffmpeg → native → [handbrake] → [makemkv | makemkv+ffmpeg]`.
- **Explicit engine override**: Passing `--engine makemkv`, `--engine makemkv+ffmpeg`, or `--engine handbrake` bypasses the `auto` cascade and instantiates that single engine directly (falling back to `ffmpeg` only if an unrecognized name is provided).

### Desktop GUI Engine Selector Behavior

[`src/gui/components/engine_selector.rs`](../src/gui/components/engine_selector.rs) consumes `all_engine_descriptors()`, `is_engine_relevant_for_disc()`, and `engine_incompatibility_reason()` directly so GUI and CLI rules never diverge:

- **Relevant engines** render as active chips; for Blu-ray discs, `makemkv` and `makemkv+ffmpeg` carry a `★` recommendation marker.
- **Incompatible engines** are disabled with strikethrough styling and show a `🚫 Disabled: ...` hover tooltip explaining why (for example, why `ffmpeg` / `native` are DVD-only, or why `handbrake` cannot decrypt AACS).
- **`format_disc_engine_summary`** renders a live contextual summary line beneath the chip bar (including `🔒 AACS copy protection detected • ...` when `/AACS` is present).
- **`recommended_engine_for_disc`** returns `"auto"` for DVD-Video, Blu-ray, and Unknown, and `"ffmpeg"` for Audio CD.

---

## 3. Blu-ray (`BDMV`) Probing, Decryption & Ripping

### 3.1 MakeMKV Robot Probing & `.m2ts` Deduplication

Commercial Blu-ray discs expose both logical playlists (`BDMV/PLAYLIST/*.mpls`) and raw transport streams (`BDMV/STREAM/*.m2ts`). `MakeMkvTranscoder::probe_disc_titles` (and the convenience wrapper `probe_disc_titles_with_makemkv` in [`src/infrastructure/engines/makemkv.rs`](../src/infrastructure/engines/makemkv.rs)) runs:

```text
makemkvcon -r --messages=-stdout --progress=-stdout info <source_uri>
```

1. **Source URI mapping (`format_source_arg`)**:
   - Already prefixed (`disc:`, `dev:`, `file:`, `iso:`) → passed through unchanged.
   - `.iso` / `.ISO` → `iso:<path>`.
   - Windows drive letter (`D:`, `D:\`) → `dev:D:`.
   - Raw device (`/dev/sr0`, `\\.\D:`) → `dev:<path>`.
   - Mounted directory (`VIDEO_TS` or existing directory) → `file:<path>` (fallback `disc:0`).
2. **`TINFO` parsing (`parse_makemkv_info_lines`)**:
   - Reads `TINFO:<title_idx>,<attr_id>,<code>,"<val>"` lines.
   - Attribute `9` provides title duration (`H:MM:SS`, parsed via `infrastructure::ffmpeg::parse_duration`).
   - Attribute `16` provides source filename (e.g., `"00800.mpls"` or `"00045.m2ts"`).
3. **`.mpls` vs `.m2ts` deduplication**:
   - Whenever any probed title originates from an `.mpls` playlist, all non-`.mpls` (raw `.m2ts`) entries are discarded so each logical movie or episode appears once.
   - MakeMKV's 0-based `title_idx` is converted to `dvd-ripper`'s 1-based `DvdTitleInfo.title_num` (`idx + 1`).
4. **Progress parsing during `makemkvcon mkv`**:
   - `PRGV:<current>,<total>,<max>` is scaled against `<max>` (typically `65536`) and clamped to `0.0..=99.9%`.
   - `PRGC:` / `PRGT:` quoted operation names and `MSG:3007` (CSS/disc scan), `MSG:3028` (title analysis), and `MSG:5014` (saving MKV) update live phase telemetry.
   - After `makemkvcon` writes `title00.mkv` / `<DISCLABEL>_t00.mkv` into the output directory, `MakeMkvTranscoder` detects the newly created `.mkv` (comparing against a pre-run snapshot and modification timestamps) and renames or moves it to the target `job.output_path` (with `.mkv` extension).

### 3.2 Filesystem Playlist Inspection (`probe_bluray_playlists`)

For lightweight filesystem inspection without invoking `makemkvcon`, `probe_bluray_playlists(disc_path)` in [`src/infrastructure/optical/disc_analysis.rs`](../src/infrastructure/optical/disc_analysis.rs) scans `BDMV/PLAYLIST/*.mpls` (case-insensitive) and returns sorted `BluRayPlaylistInfo` structs:

| Field | Type | Description |
| :--- | :--- | :--- |
| `playlist_id` | `u32` | Numeric stem parsed from `xxxxx.mpls` (e.g., `00800.mpls` → `800`). |
| `filename` | `String` | Original playlist filename. |
| `estimated_duration_secs` | `f64` | Estimated runtime (`total_stream_bytes / 3_500_000.0`, minimum `60.0s`; falls back to `mpls_len * 2.5` if `STREAM/` is absent). |
| `total_stream_bytes` | `u64` | Sum of file sizes in `BDMV/STREAM/`. |

### 3.3 Direct FFmpeg `bluray:` Command Builder

For unencrypted `BDMV` folders/discs or library integrations using FFmpeg's `libbluray` protocol, [`build_bluray_ffmpeg_command`](../src/infrastructure/ffmpeg/disc_formats.rs) constructs a complete `Command`:

```text
ffmpeg -nostdin -stats -playlist <playlist_id> [-angle <angle>] \
  -i bluray:<disc_path> \
  -map 0:v:0? -map 0:a:0? [-map 0:s?] [-map_chapters 0] \
  <standard encoding or -c copy> -y <output_path>
```

- Maps all audio streams (`-map 0:a?`) when `--all-audio` is set, otherwise `-map 0:a:0?`.
- Maps subtitle streams (`-map 0:s?`) when `--subtitles` is set and chapters (`-map_chapters 0`) when `--chapters` is enabled (default `true`).
- Delegates video/audio encoding flags (or `-c copy` for `archival` / non-transcode mode) to `apply_standard_transcode_encoding`.

### 3.4 Blu-ray CLI & TOML Examples

```bash
# Lossless 1:1 Blu-ray backup via MakeMKV (auto selects makemkv for Blu-ray)
dvd-ripper --cli D:\ --engine auto --mkv --out-dir /media/rips

# Decrypt AACS Blu-ray with MakeMKV, then compress to HEVC with FFmpeg
dvd-ripper --cli /dev/sr0 --engine makemkv+ffmpeg --transcode --codec hevc --crf 20 --mkv

# Specify a custom makemkvcon binary path
dvd-ripper --cli D:\ --engine makemkv --makemkv "C:\Program Files (x86)\MakeMKV\makemkvcon64.exe"
```

```toml
# dvd-ripper.toml
engine = "auto"
makemkv = "/usr/bin/makemkvcon"
handbrake = "/usr/bin/HandBrakeCLI"
codec = "hevc"
crf = 20
```

---

## 4. Audio CD (`CDDA`) Extraction to FLAC & `.m3u8` Playlists

Audio CD helpers live in [`src/infrastructure/optical/disc_analysis.rs`](../src/infrastructure/optical/disc_analysis.rs) and [`src/infrastructure/ffmpeg/disc_formats.rs`](../src/infrastructure/ffmpeg/disc_formats.rs):

### Track Discovery (`probe_audio_cd_tracks`)

Scans a mounted Audio CD directory for `.cda` files (sorted lexicographically), sanitizes `album_artist` (default `"Unknown Artist"`) and `album_title` (default `"Audio CD"`) via `domain::value_objects::sanitize_filename`, and returns `Vec<AudioCdTrackInfo>`:

| Field | Example |
| :--- | :--- |
| `track_number` | `1` (1-based sequential) |
| `filename` | `Track01.cda` |
| `output_flac_name` | `Pink Floyd - Dark Side of the Moon - 01 - Track 01.flac` |

### Lossless FLAC Command Builder (`build_audio_cd_track_command`)

Generates an FFmpeg command for each track with maximum lossless compression level `8` and embedded Vorbis metadata tags:

```text
ffmpeg -nostdin -y -i <source_track> -vn -c:a flac -compression_level 8 \
  -metadata track=<track_num> \
  [-metadata album=<album_title>] \
  [-metadata title=<track_title>] \
  <output_flac>
```

Blank `album_title` or `track_title` arguments are omitted cleanly rather than writing empty metadata tags.

### Extended `.m3u8` Playlist Generator (`generate_m3u8_playlist`)

Accepts `&[(title, duration_secs, path)]` and outputs a portable UTF-8 Extended M3U playlist using only each track's basename (stripping both `/` and `\` directory prefixes) and clamping negative durations to `0`:

```m3u8
#EXTM3U
#EXTINF:68,Speak to Me
01.flac
#EXTINF:169,Breathe
02.flac
```

---

## 5. Multi-Disc Movie Stitching (`-f concat`)

For extended editions and multi-disc films split across Disc 1 and Disc 2, [`src/infrastructure/ffmpeg/disc_formats.rs`](../src/infrastructure/ffmpeg/disc_formats.rs) provides lossless stream-copy concatenation with zero re-encoding:

- **`build_multi_disc_concat_list(part_files)`**: Generates an FFmpeg `concat` demuxer manifest with POSIX-safe single-quote escaping (`'` → `'\''`):
  ```text
  file '/rips/LOTR_Disc1.mkv'
  file '/rips/King'\''s_Return_Disc2.mkv'
  ```
- **`merge_multi_disc_files(ffmpeg_path, part_files, output_path)`**:
  1. Validates at least **2** part files are supplied and that every part file exists on disk.
  2. Ensures the output parent directory exists.
  3. Writes a timestamped temporary manifest in `std::env::temp_dir()` (`dvd_ripper_concat_<nanos>.txt`).
  4. Runs `ffmpeg -nostdin -y -f concat -safe 0 -i <list_path> -c copy <output_path>`.
  5. Removes the temporary manifest file regardless of exit status and returns `Ok(output_path.to_path_buf())` on success.

---

## Related Documentation

- [Ripping Engines Guide](RIPPING_ENGINES.md)
- [MakeMKV Integration Guide](MAKEMKV_INTEGRATION_GUIDE.md)
- [Copy Protection & Bad Sectors](COPY_PROTECTION_AND_BAD_SECTORS.md)
- [CLI Guide](CLI_GUIDE.md)
- [Documentation Index](README.md)
