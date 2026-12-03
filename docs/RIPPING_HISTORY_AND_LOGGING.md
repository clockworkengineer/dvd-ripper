# Persistent Ripping History, Audit Logs & Runtime Logging Guide

`dvd-ripper` maintains three complementary observability streams:
1. **Persistent Ripping History (`ripping_history.json`)** via [`JsonHistoryRepository`](../src/infrastructure/storage/json_history.rs) and [`RipRecord`](../src/domain/entities/job.rs).
2. **Structured Audit Logging (`--audit-log <PATH>`)** in JSON-Lines (`.jsonl`) format via [`AuditLogPostProcessor`](../src/infrastructure/post_processors/audit_log.rs).
3. **Plain-Text Diagnostic File Logging (`dvd-ripper.log`)** for desktop GUI console/transcoder diagnostics.

---

## 1. History Storage Location & Resolution Order

`JsonHistoryRepository::resolve_history_path` resolves `ripping_history.json` in this exact order:

1. **Explicit Custom Path**: Used directly when a custom path is provided programmatically.
2. **Local Working Directory (Checked First)**: `./ripping_history.json` — if this file already exists in the current working directory, it is used.
3. **User Home App Data Directory (Default)**: `~/.dvd-ripper/ripping_history.json` (`%USERPROFILE%\.dvd-ripper\ripping_history.json` on Windows) when no local `./ripping_history.json` exists.

Records are stored in **newest-first order** (`history.insert(0, record)`) and persisted via atomic write-and-rename (`save_json_file`).

---

## 2. `RipRecord` JSON Schema Specification

Each completed, cancelled, or failed operation prepends a [`RipRecord`](../src/domain/entities/job.rs) entry to `ripping_history.json`:

```json
[
  {
    "title": "Kill Bill: Vol. 1",
    "media_type": "Movie",
    "output_path": "Films/Kill Bill Vol. 1 (2003)/Kill Bill Vol. 1 (2003).mp4",
    "timestamp": "2026-08-21 16:04:12",
    "status": "Completed",
    "disc_label": "KILL_BILL_VOL1",
    "year": 2003,
    "duration_secs": 6660.0,
    "file_size_bytes": 4831838208,
    "video_codec": "h264",
    "audio_lang": "eng",
    "subtitles_enabled": true
  }
]
```

### Field Definitions

| Field Name | Type | Required | Description |
|---|---|---|---|
| `title` | String | Yes | Resolved movie or TV show title name. *(Deserialization also accepts the legacy alias `"title_name"` for backward compatibility.)* |
| `media_type` | String | Yes | Media classification (e.g., `"Movie"`, `"TV Series"`). |
| `output_path` | String | Yes | Relative or absolute path to the generated output file or directory. |
| `timestamp` | String | Yes | Local execution timestamp formatted as `"YYYY-MM-DD HH:MM:SS"`. |
| `status` | String | Yes | Outcome string (e.g., `"Success"`, `"Completed"`, `"Cancelled"`, or error summary). |
| `disc_label` | String | Optional | Optical volume label read from the disc (omitted when `None`). |
| `year` | Integer | Optional | Release year (omitted when `None`). |
| `duration_secs` | Float | Optional | Extracted video runtime in seconds (omitted when `None`). |
| `file_size_bytes` | Integer | Optional | Output file size in bytes (omitted when `None`). |
| `video_codec` | String | Optional | Codec identifier (`"copy"`, `"h264"`, `"hevc"`, `"av1"`; omitted when `None`). |
| `audio_lang` | String | Optional | Preferred audio language code (omitted when `None`). |
| `subtitles_enabled` | Boolean | Optional | Whether subtitles were enabled (omitted when `None`). |

---

## 3. Accessing & Managing History

### 3.1 Via Desktop GUI (`📜 History` Tab)
1. Open the **`📜 History`** tab (Tab 5).
2. Filter entries live using the **`🔍 Filter Records`** search box (matches `title`, `status`, or `output_path`; click `✖` to reset).
3. Click **`↗ Open`** on any entry to reveal the output file's enclosing directory in your OS file manager.
4. Click **`🗑 Clear History`** to clear all records (guarded by the **`🗑 Confirm Clear History`** modal, which never deletes output video files).

### 3.2 Via REST API
- **List Ripping History**: `GET /api/history`
- **Clear Ripping History**: `POST /api/history/clear`

### 3.3 Via Command-Line JSON Tools (`jq`)
```bash
# Count completed/successful rips
jq 'map(select(.status == "Completed" or .status == "Success")) | length' ~/.dvd-ripper/ripping_history.json

# List titles and output paths
jq -r '.[] | "\(.timestamp) | \(.status) | \(.title) -> \(.output_path)"' ~/.dvd-ripper/ripping_history.json
```

---

## 4. Structured Audit Logs (`--audit-log`) & History Retention (`--auto-cleanup-days`)

### 4.1 JSON-Lines Enterprise Audit Log (`--audit-log`)
When `--audit-log <PATH>` (or `audit_log = "rip_audit.jsonl"` in `config.toml`) is set, [`AuditLogPostProcessor`](../src/infrastructure/post_processors/audit_log.rs) appends one JSON object per line upon rip completion—ready for ingestion by Splunk, Elastic, Loki, or Vector:

```json
{"details":{"dvd_path":"D:\\","output_file":"C:\\Media\\Films\\The Matrix (1999)\\The Matrix (1999).mp4","title":"The Matrix","year":1999},"event_type":"RipCompleted","timestamp":"2026-08-21 16:04:12"}
```

```bash
dvd-ripper --cli D:\ --search "The Matrix" --transcode --audit-log /var/log/dvd-ripper/audit.jsonl
```

### 4.2 Automated History Retention (`--auto-cleanup-days`)
When `--auto-cleanup-days <N>` (or `auto_cleanup_days = 30` in `config.toml`) is configured, the post-processing pipeline invokes `purge_expired_rip_records(max_days, None)` ([`src/infrastructure/storage/json_history.rs`](../src/infrastructure/storage/json_history.rs)), removing `RipRecord` entries whose `"YYYY-MM-DD HH:MM:SS"` timestamp is older than `N` days while preserving newer records.

See [Post-Processing Pipeline](POST_PROCESSING_PIPELINE.md) for all 8 post-processing stages.

---

## 5. Diagnostic Runtime File Logging (`dvd-ripper.log`)

While `ripping_history.json` tracks per-rip outcomes, the Desktop GUI also provides optional plain-text runtime logging for engine diagnostics and FFmpeg stderr output.

### 5.1 Defaults & Behavior
- **Enabled by Default**: **`false`** (`file_log_enabled = false`).
- **Default Filepath**: `~/.dvd-ripper/dvd-ripper.log` (`%USERPROFILE%\.dvd-ripper\dvd-ripper.log` on Windows).
- **In-Memory Ring Buffer**: Even when file logging is disabled, the GUI retains the latest 500 log lines in the collapsible `Console Logs (N)` drawer.

### 5.2 Configuring File Logging

#### Via TOML Configuration (`~/.dvd-ripper/config.toml`)
```toml
# Enable plain-text diagnostic file logging (default: false)
file_log_enabled = true

# Optional custom destination log file path
log_file = "C:\\Users\\User\\.dvd-ripper\\dvd-ripper.log"
```

#### Via Desktop GUI (`⚙️ Settings` Tab)
1. Open the **`⚙️ Settings`** tab.
2. Scroll to **`📝 Application Logging`**.
3. Check **`Enable Logging to File`** to enable disk appending (persisted immediately to `~/.dvd-ripper/config.toml`).
4. Edit **Log File Path** or click **`📂 Browse...`** to pick a custom `.log` / `.txt` file.
5. Click **`📄 Open Log File`** to open the log in your OS default text editor.

### 5.3 Example Diagnostic Output
```text
[2026-11-16 16:30:29] Detected DVD-Video in 'D:\'
[2026-11-16 16:30:29] Ripping Film: Game of Thrones - S02E09 - Blackwater
[2026-11-16 16:30:30] frame=   48 fps= 46 q=27.0 size= 512KiB time=00:00:01.92
[2026-11-16 16:35:12] [Auto-Fallback] Engine 'ffmpeg' failed. Falling back to 'native'...
```

---

## 6. Related Guides

- [Post-Processing Pipeline](POST_PROCESSING_PIPELINE.md)
- [Configuration Guide](CONFIGURATION.md)
- [REST API Reference](API_REFERENCE.md)
- [Documentation Index](README.md)
