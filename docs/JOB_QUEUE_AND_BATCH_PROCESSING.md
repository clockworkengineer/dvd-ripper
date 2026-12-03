# Job Queue & Batch Processing Guide - `dvd-ripper`

`dvd-ripper` includes a persistent, priority-ordered Job Queue and **Fast-Spool to SSD** workflow designed for back-to-back optical disc ingestion, multi-title extraction, and unattended background transcoding.

---

## 1. Overview & Persistence Architecture

Optical disc drives read sequentially in ~5–15 minutes, whereas CPU/GPU video encoding can take significantly longer. The Job Queue decouples disc reading from encoding via [`FileJobQueueRepository`](../src/infrastructure/storage/job_queue.rs):

- **Persistent JSON Storage**: Queued jobs (`JobItem` in [`src/domain/entities/job.rs`](../src/domain/entities/job.rs)) are persisted atomically to `~/.dvd-ripper/job_queue.json` (`%USERPROFILE%\.dvd-ripper\job_queue.json` on Windows) so pending work survives restarts.
- **Fast-Spool to SSD (`--spool` / Spool-Then-Encode)**: Dumps raw optical sectors into `<spool_root>/.spool/<job_id>/spooled_disc.iso` so the physical disc can be ejected immediately and swapped while background encoding runs from fast local SSD storage.
- **Spooled-First Priority Scheduling**: `next_ready_job()` automatically prioritizes jobs in `"Spooled (Ready to Encode)"` state ahead of `"Queued"` jobs awaiting a physical optical drive.
- **Same-Drive Ejection Suppression**: When multiple jobs target the same optical drive (`has_queued_jobs_for_drive`), automatic tray ejection is suppressed between jobs and only fires after the final queued job finishes (unless `--no-eject` is set).
- **Fail-Safe Stop on Error**: If a queued job fails or is cancelled (`ProgressEvent::Error`), queue progression halts immediately (`is_processing_queue = false`) and logs the diagnostic error so you can inspect the failure before continuing.

---

## 2. Using the `📋 Job Queue` Tab in the Desktop GUI

The **`📋 Job Queue`** tab is **Tab 3** in `ActiveTab::ALL` (`🎬 Rip Disc` → `📺 TV Box Sets` → **`📋 Job Queue`** → `⚡ Benchmark` → `📜 History` → `⚙️ Settings`).

### 2.1 Adding Jobs to the Queue
1. Configure your disc in **`🎬 Rip Disc`** (Tab 1) or **`📺 TV Box Sets`** (Tab 2).
2. Add the configured disc to the queue via either:
   - **`➕ Add to Queue`** in the `🔬 Pro Video Pipeline` card (Advanced Mode on `🎬 Rip Disc`), or
   - **`➕ Add Current Disc Configuration to Queue`** on **`📋 Job Queue`** (Tab 3).
3. Optionally check **`⚡ Fast-Spool to SSD & Eject Immediately (Spool-Then-Encode)`** to enable spooling mode (`spool_mode`).

### 2.2 Managing & Running the Queue
The `📋 Job Queue` tab ([`src/gui/tabs/queue_tab.rs`](../src/gui/tabs/queue_tab.rs)) provides:

- **`➕ Add Current Disc Configuration to Queue`**: Appends the active Movie or TV configuration (including title number, season, and starting episode) as a `"Queued"` job.
- **`⚡ Fast-Spool to SSD & Eject Immediately (Spool-Then-Encode)`**: Toggles `spool_mode` for subsequent encoding tasks.
- **`⬆` / `⬇` (Move Up / Move Down)**: Swaps job ordering in `job_queue.json`.
- **`✖` (Remove Job)**: Removes an individual job from the queue.
- **`🗑 Clear Queue`**: Removes all jobs from `job_queue.json`.
- **`▶ Process Next Queued / Spooled Job`**: Pops the highest-priority ready job (spooled first, then queued), starts background transcoding, cleans up `.spool/<job_id>` once dispatched, and automatically advances to the next ready job upon `ProgressEvent::Success`.

### 2.3 Job Lifecycle & Status Values

```text
[Queued] ──(optional spool)──▶ [Spooled (Ready to Encode)] ──▶ [Encoding...] ──▶ (Removed on dispatch / Logged to ripping_history.json)
```

| Status | Meaning |
|---|---|
| `Queued` | Saved in `job_queue.json`, awaiting dispatch. |
| `Spooling Optical Disc...` | Actively dumping optical sectors to `.spool/<job_id>/spooled_disc.iso`. |
| `Spooled (Ready to Encode)` | Local ISO spool complete; prioritized ahead of unspooled `Queued` jobs. |
| `Encoding...` | Popped for transcoding via `ExecuteRipPlanUseCase`; outcome is recorded in `ripping_history.json`. |

---

## 3. Disc Tray Ejection Suppression Logic

When ripping multiple queued jobs from the same physical drive:
1. Clicking **`▶ Process Next Queued / Spooled Job`** sets `is_processing_queue = true`.
2. Before launching each job, `has_queued_jobs_for_drive(&self.input_drive)` checks whether additional unfinished jobs remain for that normalized drive path.
3. If additional jobs exist for the same drive, `no_eject` is temporarily forced to `true` for that run so the disc stays loaded.
4. Once `next_ready_job()` returns `None`, `is_processing_queue` resets to `false` and the tray ejects normally (unless `no_eject` is enabled in Settings).

---

## 4. TV Series Multi-Episode Batching

Multi-episode TV discs are batched directly from **`📺 TV Box Sets`** (Tab 2):
1. Enter the Show Title, Season #, and Start/End Episode range, and click **`🔍 Scan Disc for Episodes`**.
2. Click **`▶ Batch Rip Episodes (...)`** / **`▶ Batch Rip All Episodes (...)`** to rip all selected episodes sequentially in a single batch run (with `📦 Auto BoxSet Mode` tracking across discs).
3. To queue an entire disc alongside other discs, configure the show and click **`➕ Add Current Disc Configuration to Queue`** on **`📋 Job Queue`**.

See the [TV Box Set Guide](TV_BOXSET_GUIDE.md) for chapter segmentation and Play-All heuristics.

---

## 5. CLI & Fast-Spool Batch Execution

In headless CLI mode, combine positional `[INPUT]` with `--spool`, TV batch flags, and `--no-eject`:

```bash
# Fast-spool a movie disc to local SSD before encoding
dvd-ripper --cli D:\ --search "The Matrix" --transcode --spool --out-dir "C:\Media"

# Batch rip episodes 1 through 4 of Season 1 on a TV disc
dvd-ripper --cli D:\ --tv --season 1 --start-episode 1 --end-episode 4 --all-episodes --auto-boxset --no-eject

# Batch rip an entire TV disc with subtitle extraction and external SRT
dvd-ripper --cli D:\ --tv --season 1 --auto-boxset --all-episodes --subtitles --sub-external-srt --out-dir "C:\Media"
```

---

## 6. REST API Queue Endpoints

When running in daemon mode (`dvd-ripper --daemon`), external scripts and home automation tools can manage `job_queue.json` over HTTP (see [REST API Reference](API_REFERENCE.md)):

| Method & Route | Purpose |
|---|---|
| `GET /api/queue/list` | Returns the JSON array of all `JobItem` entries in `job_queue.json`. |
| `POST /api/queue/add` | Enqueues a single job (`title`, `type` query/JSON params). Returns `{"success": true, "job_id": "job_..."}`. |
| `POST /api/queue/batch` | Enqueues an array of jobs (`[{"title": "...", "media_type": "Movie", "drive": "D:\\"}]`). Returns `{"success": true, "job_ids": [...], "count": N}`. |
| `POST /api/queue/remove` | Removes a job by `id`. Returns `{"success": true\|false}`. |

---

## 7. Related Guides

- [Desktop GUI Guide](GUI_GUIDE.md)
- [ISO Archival & Sector Rescue](ISO_ARCHIVAL_AND_SECTOR_RESCUE.md)
- [Ripping History & Logging](RIPPING_HISTORY_AND_LOGGING.md)
- [REST API Reference](API_REFERENCE.md)
- [Documentation Index](README.md)
