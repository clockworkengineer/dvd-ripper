# Optical Disc Scratch & Error Recovery Guide - `dvd-ripper`

This guide explains how `dvd-ripper` handles physically scratched, damaged, oxidized (disc rot), or copy-protected optical media, detailing the format-aware engine fallback cascade, Native IFO circuit breakers, MakeMKV low-level SCSI access, and practical disc recovery workflows.

---

## 1. The Physics of Optical Read Failures

DVD-Video discs are read using a focused 650 nm red laser tracking a spiral groove of pits and lands. Common causes of read interruptions include:
- **Radial Scratches**: Perpendicular to the spiral track; frequently corrected by hardware Reed-Solomon Product Code (RS-PC) error correction.
- **Circumferential Scratches**: Follow the spiral track curve, obscuring hundreds of consecutive sectors and exhausting drive ECC.
- **Deliberate Bad Sectors (Copy Protection)**: Sony ARccOS and RipGuard intentionally press unreadable sectors into unreferenced gaps or dummy navigation cells to stall naive rippers.
- **Disc Rot & Delamination**: Oxidation of the reflective layer creating unreadable pinholes.

### Why Operating Systems Hang on Bad Sectors
When a drive hits a damaged sector, firmware performs repeated focus sweeps and retries. On Windows, `cdrom.sys` can block a synchronous `ReadFile` call for **10–30 seconds per unreadable 2 KB sector**, meaning naive retries across a single 64 KiB block (32 sectors) can stall I/O for several minutes.

---

## 2. Format-Aware Multi-Engine Auto-Fallback Cascade

When `--engine auto` (the default) is active, [`TranscoderRegistry::build_transcoder_for_disc`](../src/infrastructure/engines/registry.rs) assembles a disc-format-aware [`AutoFallbackTranscoder`](../src/infrastructure/engines/fallback.rs) cascade:

### DVD-Video Cascade
```text
[DVD-Video Input]
      │
      ▼
┌──────────────────────────────────────────┐
│ 1. FFmpeg dvdvideo Demuxer ('ffmpeg')    │ ──(Success)──▶ Final Output
└──────────────────────────────────────────┘
      │ (Fails on PGC/IFO/bad-sector error)
      ▼
┌──────────────────────────────────────────┐
│ 2. Native IFO Cell Extractor ('native')  │ ──(Success)──▶ Final Output
└──────────────────────────────────────────┘
      │ (Trips 8-block circuit breaker / error)
      ▼
┌──────────────────────────────────────────┐
│ 3. HandBrakeCLI ('handbrake', if avail.) │ ──(Success)──▶ Final Output
└──────────────────────────────────────────┘
      │ (If unavailable or fails)
      ▼
┌──────────────────────────────────────────┐
│ 4. MakeMKV ('makemkv' / 'makemkv+ffmpeg',│ ──(Success)──▶ Final Output
│    if installed)                         │
└──────────────────────────────────────────┘
```
*(In Step 4, `makemkv+ffmpeg` is chosen automatically when `options.transcode` is `true`; lossless `makemkv` is chosen when transcoding is disabled.)*

### Blu-ray (`BDMV`) Cascade
For Blu-ray discs, DVD-only `ffmpeg` and `native` engines are skipped automatically:
1. **MakeMKV** (`makemkv` or `makemkv+ffmpeg`, if installed).
2. **HandBrakeCLI** (`handbrake`) — appended **only** if the Blu-ray is unencrypted (`!is_encrypted`) and installed.

See [`BLURAY_AND_OPTICAL_FORMATS.md`](BLURAY_AND_OPTICAL_FORMATS.md) for Blu-ray specifics.

---

## 3. Native IFO Cell Extractor Circuit Breakers

When FFmpeg's `dvdvideo` demuxer fails (for example, `Unable to read next block of PGC` or `Invalid IFO for title 0`), `auto` mode falls back to [`NativeIfoTranscoder`](../src/infrastructure/engines/native_cell_extractor.rs). Its sector reader (`extract_pgc_cells_to_file`) uses three safeguards:

### 3.1 Responsive Cooperative Cancellation
- Before every 64 KiB chunk read and before every individual 2048-byte sector read during bad-sector stepping, the loop checks `flag.load(Ordering::SeqCst)`.
- Triggering cancellation via the GUI **⏹ Cancel** button, REST `POST /api/cancel`, or CLI `Ctrl+C` deletes the partial output file and aborts immediately without waiting for remaining sectors.

### 3.2 Single-Sector Stepping & 2-Sector Short-Circuit (Sector Skipping)
- Normal extraction reads 32 sectors (64 KiB) per chunk from `VTS_xx_1..9.VOB`.
- If a 64 KiB chunk read fails, the extractor switches to 2048-byte single-sector reads for that chunk, writing readable sectors and **skipping** unreadable damaged sectors (no zero-byte MPEG-2 filler padding is written).
- **Short-Circuit**: If **2 consecutive single-sector reads fail** inside the same 64 KiB chunk, stepping stops immediately for the remainder of that chunk rather than incurring up to 30 additional OS timeout cycles.

### 3.3 Consecutive Damaged Block Bailout (8-Chunk Threshold)
- If **8 consecutive 64 KiB chunks** (~512 KiB) hit read errors, `extract_pgc_cells_to_file` closes and removes the partial file and aborts with the exact error:
  ```text
  Native IFO extractor encountered severe physical disc damage (8 consecutive unreadable blocks). Passing to next fallback engine...
  ```
- `AutoFallbackTranscoder` catches this non-cancellation error and advances to the next available engine in the cascade (`handbrake` if installed, followed by `makemkv` / `makemkv+ffmpeg`).

---

## 4. MakeMKV Low-Level Optical Access

When installed, MakeMKV (`makemkvcon`) provides hardware-level optical bus communication:
- Bypasses filesystem-level VOB reading with direct optical device access (SPTI on Windows, SG on Linux).
- Handles CSS, AACS, and BD+ decryption natively while mitigating drive retry stalls on bad sectors.
- Automatically discovered in standard OS paths via [`ExternalBinarySpec`](../src/infrastructure/engines/binary_resolver.rs) (e.g., `C:\Program Files (x86)\MakeMKV\makemkvcon64.exe`, `/Applications/MakeMKV.app/Contents/MacOS/makemkvcon`, `/usr/bin/makemkvcon`), or configurable in **⚙ Settings**.

---

## 5. Practical Steps for Recovering Badly Scratched Discs

### 1. Lower Optical Spindle Speed (`--acoustic-profile silent`)
High rotational speeds (16x+) amplify vibration and focus-tracking errors on scratched or slightly warped discs:
- **CLI**: `dvd-ripper --cli D:\ --acoustic-profile silent`
- **Config (`dvd-ripper.toml`)**: `acoustic_profile = "silent"`
- **Web Dashboard / REST API**: Click **Silent (4x)** in the Web Dashboard or send `POST /api/acoustic?profile=silent&drive=D:`.

*(Note: Acoustic profile selection is available via CLI, `dvd-ripper.toml`, the Web Dashboard, and REST API — not in the Desktop GUI.)*

### 2. Verify Fault-Tolerant FFmpeg Demuxing (`--ignore-errors`)
`ignore_errors` defaults to **`true`** in both the CLI and `dvd-ripper.toml`, automatically passing:
```text
-fflags +genpts+discardcorrupt -err_detect ignore_err
```
to FFmpeg so corrupt MPEG-2 packets and timestamp discontinuities from skipped sectors do not abort the transcode. Ensure you have not set `ignore_errors = false` in your config file.

### 3. Select MakeMKV Directly
For discs with known severe scratching or ARccOS/AACS protection:
- **Desktop GUI**: Click the **`💿 MakeMKV`** or **`🔀 MakeMKV + FFmpeg`** chip in the **Transcoder** chip bar on the **🎬 Rip Disc** tab.
- **CLI**: Pass `--engine makemkv` (lossless) or `--engine makemkv+ffmpeg` (decrypt + compress).

### 4. Use 1:1 ISO Sector Rescue (`--iso --sector-retries`)
For badly damaged discs you want to image once and transcode from SSD/HDD afterward:
```bash
dvd-ripper --cli D:\ --iso -o "C:\Backups\RescuedDisc.iso" --sector-retries 3
```
This runs `ddrescue`-style multi-pass sector recovery and writes a `.iso.map` rescue mapfile alongside the image. See [`ISO_ARCHIVAL_AND_SECTOR_RESCUE.md`](ISO_ARCHIVAL_AND_SECTOR_RESCUE.md).

### 5. Physical Cleaning
- Always wipe optical discs **radially** (straight from the center spindle hole outward to the rim), never in circles.
- Use lukewarm water with a drop of mild dish soap (or 90%+ isopropyl alcohol) and a clean microfiber cloth.
