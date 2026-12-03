# TV Series Multi-Disc Box Set Guide - `dvd-ripper`

`dvd-ripper` provides a **TV Series Batch & Multi-Disc Box Set Auto-Stitching Engine** spanning [`tv_detector.rs`](../src/domain/heuristics/tv_detector.rs), [`boxset.rs`](../src/infrastructure/storage/boxset.rs), and [`rip_tv_batch.rs`](../src/application/rip_tv_batch.rs) to digitize multi-disc season box sets seamlessly across DVD and Blu-ray releases.

---

## 1. Overview & Problem Solved

When ripping multi-disc TV season box sets:
- **Disc 1** typically holds Episodes 1–4 (`S01E01`–`S01E04`).
- **Disc 2** holds Episodes 5–8 (`S01E05`–`S01E08`).
- **Disc 3** holds Episodes 9–12 (`S01E09`–`S01E12`).

With **Auto BoxSet Mode (`--auto-boxset`)**, `dvd-ripper` persists cumulative episode counts per `(show_name, season)` in `~/.dvd-ripper/boxsets.json` (`%USERPROFILE%\.dvd-ripper\boxsets.json` on Windows) via `FileBoxSetEpisodeTracker`. When you insert Disc 2, starting episode numbering advances automatically without manual `--start-episode` math.

---

## 2. How Episode Detection & Ripping Works

### 2.1 Median-Duration Episode Filtering (`filter_tv_episode_titles`)
[`src/domain/heuristics/tv_detector.rs`](../src/domain/heuristics/tv_detector.rs) automatically separates genuine episodes from disc clutter:
- Discards short intros, studio logos, and menus shorter than `DEFAULT_MIN_TV_EPISODE_SECS` (`600s` = 10 minutes).
- Computes the **median duration** of eligible titles:
  - Rejects composite **"Play All"** tracks longer than `1.6 × median` (`PLAY_ALL_THRESHOLD_MULTIPLIER`).
  - Rejects shorter **bonus featurettes** shorter than `0.65 × median` (`BONUS_FEATURE_THRESHOLD_MULTIPLIER`).
- Preserves single-episode special discs (`total_eligible == 1`) without discarding them.

### 2.2 Monolithic "Play-All" Chapter Segmentation (`detect_tv_episodes_from_chapters`)
Some TV DVDs author an entire disc as one long monolithic title where individual episodes are separated only by chapter markers. When `RipTvBatchUseCase` detects that all selected episodes share the same `title_num`, it probes chapters via `StreamProber` and clusters chapters around `DEFAULT_CHAPTER_EPISODE_TARGET_SECS` (`1380s` ≈ 23 min), merging short trailing bumper/credit chapters into the final episode and extracting each episode using `(start_chapter, end_chapter)` bounds.

### 2.3 Episode Range Filtering (`--start-episode` & `--end-episode`)
Limit extraction to a specific episode subset on a disc using `--start-episode <N>` and `--end-episode <M>`. `RipTvBatchUseCase` filters the episode list to `start_episode <= episode_num <= end_episode`.

### 2.4 TVMaze Episode Title Enrichment
When episode title lookup is enabled, `RipTvBatchUseCase` queries [`TvmazeMetadataProvider`](../src/infrastructure/metadata/tvmaze.rs) to resolve canonical episode names, producing filenames such as:
```text
TV/The Office (2005)/Season 01/The Office - S01E01 - Pilot.mp4
```
See [`METADATA_AND_DISC_CACHING.md`](METADATA_AND_DISC_CACHING.md) for metadata lookup details.

### 2.5 Inter-Episode Optical Hardware Settle Pause
Between consecutive episodes on a physical disc (`idx > 0` when `source_dvd.exists()`), `RipTvBatchUseCase` inserts a **2-second (`2000 ms`) hardware pause** so optical drive handles and laser seek state settle cleanly before opening the next title.

---

## 3. Enabling TV Batch & Auto BoxSet Mode

### Via Command-Line Interface (CLI)
```bash
# Auto-stitch all episodes across discs in Season 1 (positional input)
dvd-ripper --cli D:\ --tv --season 1 --auto-boxset --all-episodes --search "The Office"

# Rip a specific episode range (Episodes 2 through 4)
dvd-ripper --cli D:\ --tv --season 1 --start-episode 2 --end-episode 4 --all-episodes --search "The Office"
```

### Via Desktop Graphical User Interface (GUI)
In [`src/gui/tabs/tv_tab.rs`](../src/gui/tabs/tv_tab.rs):
1. Open the **`📺 TV Box Sets`** tab.
2. Enter the show title (e.g., `The Office`), **Season #**, **Start Ep #**, and optional **End Ep #**.
3. Check **`📦 Auto BoxSet Mode`** (and optionally **Extract All Discovered Episodes**).
4. Select a compatible engine in the disc-format-aware **Transcoder** chip bar (for Blu-ray box sets, see [`BLURAY_AND_OPTICAL_FORMATS.md`](BLURAY_AND_OPTICAL_FORMATS.md)).
5. Click **`🔍 Scan Disc for Episodes`**, verify the discovered tracks, and start the batch rip.

### Via Configuration File (`dvd-ripper.toml`)
`AppConfig` uses **flat top-level keys** (do not wrap keys in a TOML table header):

```toml
auto_boxset = true
out_dir = "C:\\Media"
tv_dir = "TV"
```

---

## 4. Multi-Disc Workflow Walkthrough

### Disc 1 Insertion
1. Insert Disc 1 of *The Office (Season 1)* into `D:\`.
2. Run:
   ```bash
   dvd-ripper --cli D:\ --tv --season 1 --auto-boxset --all-episodes --search "The Office"
   ```
3. `dvd-ripper` extracts Episodes 1–4 into `TV/The Office (2005)/Season 01/` and persists `last_episode = 4`, `total_discs_ripped = 1` in `boxsets.json`.

### Disc 2 Insertion
1. Swap in Disc 2 and run the exact same command:
   ```bash
   dvd-ripper --cli D:\ --tv --season 1 --auto-boxset --all-episodes --search "The Office"
   ```
2. `dvd-ripper` reads `last_episode = 4`, automatically offsets `start_episode` to `5`, rips `S01E05`–`S01E08`, and updates `boxsets.json` to `last_episode = 8`, `total_discs_ripped = 2`.

---

## 5. Inspecting & Resetting Box Set Tracking

### Via REST API (`src/api.rs`)
List all tracked box sets:
```bash
curl "http://localhost:8080/api/boxset"
```

Reset a specific show and season counter:
```bash
curl -X POST "http://localhost:8080/api/boxset/reset?show=The%20Office&season=1"
```

### Via Persistent JSON Store (`boxsets.json`)
Located at `%USERPROFILE%\.dvd-ripper\boxsets.json` (Windows) or `~/.dvd-ripper/boxsets.json` (Linux/macOS):

```json
[
  {
    "show_name": "The Office",
    "season": 1,
    "last_episode": 8,
    "total_discs_ripped": 2,
    "updated_at": "2026-08-18 15:45:10"
  }
]
```

---

## 6. Custom TV Directory Taxonomy (`--tv-dir`)

Customize the TV subfolder name (default `TV`) using `--tv-dir` or `tv_dir` in `dvd-ripper.toml`:

```bash
dvd-ripper --cli D:\ --tv --season 1 --auto-boxset --all-episodes \
  --search "The Office" --out-dir "C:\Media" --tv-dir "Series"
```

Resulting directory layout:
```text
C:\Media\Series\The Office (2005)\Season 01\The Office - S01E01.mp4
C:\Media\Series\The Office (2005)\Season 01\The Office - S01E02.mp4
```

For full naming and taxonomy details, see [`CUSTOM_MEDIA_TAXONOMY_AND_NAMING.md`](CUSTOM_MEDIA_TAXONOMY_AND_NAMING.md).
