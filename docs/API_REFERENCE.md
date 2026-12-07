# REST API & Telemetry Reference — `dvd-ripper`

The `dvd-ripper` embedded web server ([`src/api/mod.rs`](../src/api/mod.rs), [`src/api/dashboard.rs`](../src/api/dashboard.rs), [`src/api/openapi.rs`](../src/api/openapi.rs)) binds to loopback **`127.0.0.1:8080`** by default (configurable via `--api-bind <ADDR>` or `api_bind` in `dvd-ripper.toml`) when daemon mode (`--daemon`) is active or when started programmatically via `dvd_ripper::api::start_embedded_api_server`. Non-loopback binds require `--api-key` unless `--allow-unauthenticated-lan` is explicitly passed. It exposes HTTP REST endpoints, an embedded HTML5 dashboard, a self-contained zero-CDN OpenAPI 3.0 documentation viewer (`/docs`), an OpenAPI 3.0 JSON specification, a Server-Sent Events (SSE) status stream, and a Prometheus metrics endpoint.

---

## 1. Authentication & Security

### 1.1 API Key Authentication
`dvd-ripper` accepts `--api-key <KEY>` on the CLI and `api_key = "..."` in `dvd-ripper.toml`, and validates incoming requests against the key stored in `ApplianceStateStore::global().api_key`.

> [!NOTE]
> In library or custom appliance integrations, enforcement is activated by calling `dvd_ripper::api::set_api_key(key)`. When no key is stored (the default loopback-only state), local requests are accepted without credentials.

When an API key is active, **every route under `/api/*` except `/api/status` requires authentication — including `/api/health` and `/api/openapi.json`**.

#### Accepted Authentication Methods (`api::extract_auth_key`)
1. **HTTP Bearer Token Header (Recommended)**:
   ```http
   Authorization: Bearer YOUR_API_KEY
   ```
2. **`X-API-Key` Header**:
   ```http
   X-API-Key: YOUR_API_KEY
   ```
3. **Query Parameter (SSE `/api/events` only)**:
   ```http
   GET /api/events?api_key=YOUR_API_KEY
   ```
   *(Restricted to `/api/events` because browser `EventSource` cannot attach custom headers.)*

Requests with a missing or invalid API key receive `401 Unauthorized` (and repeated failures from the same IP trigger per-IP rate limiting with `429 Too Many Requests`):
```json
{
  "success": false,
  "message": "Unauthorized: Invalid or missing API key header (Authorization: Bearer <KEY>)"
}
```

#### Public (Unauthenticated) Routes
- `/`, `/index.html`, `/dashboard` (Embedded Web UI)
- `/docs` (Self-contained local OpenAPI viewer)
- `/metrics` (Prometheus text exposition)
- `/api/status` (Appliance & drive pool status snapshot)

### 1.2 Security, DoS Limits & Response Headers
- **Bounded Concurrency**: Enforces `MAX_CONCURRENT_API_CONNECTIONS = 32` (excess receives `503 Service Unavailable`), plus dedicated concurrency slots for SSE (`8`), thumbnails (`2`), and benchmarks (`1`).
- **HTTP Request-Smuggling & Slowloris Defense**:
  - Rejects `Transfer-Encoding` (`501 Not Implemented`), duplicate/invalid `Content-Length` (`400 Bad Request`), and NUL bytes in headers.
  - Enforces a 10-second wall-clock request deadline (`408 Request Timeout`) and socket read/write timeouts.
- **Request Size Caps (`read_http_request_safely`)**:
  - `MAX_HEADER_SIZE = 64 KB` (65,536 bytes) — oversized headers receive `431 Request Header Fields Too Large`.
  - `MAX_REQUEST_BODY_SIZE = 1 MB` (1,048,576 bytes) — oversized bodies receive `413 Payload Too Large`.
  - Malformed JSON payloads sent to JSON `POST` routes receive `400 Bad Request`.
- **CSRF Protection**: State-mutating `POST` routes reject cross-origin requests via `Sec-Fetch-Site: cross-site` and `Referer` checks.
- **Constant-Time Token Comparison**: API keys are verified using `api::constant_time_eq` to mitigate timing side-channel attacks.
- **Minimized Health & Redacted Errors**: `/api/health` returns `{"status":"healthy"}` without internal host telemetry, and unhandled `500` errors are redacted.
- **Standard Security Response Headers (`build_http_response_bytes`)**:
  ```http
  Content-Security-Policy: ...
  Referrer-Policy: no-referrer
  X-Content-Type-Options: nosniff
  X-Frame-Options: DENY
  Connection: close
  ```

See [Security Hardening & Threat Model](SECURITY_HARDENING_AND_THREAT_MODEL.md) for full threat-model coverage.

---

## 2. API Endpoints

### 2.1 Appliance Status, Health & Multi-Drive Pool

#### `GET /api/status`
Returns the current primary appliance status (`DriveStatusInfo`) augmented with the full `"pool"` array of all monitored drives.

**Optional Query Parameter**:
- `?drive={DRIVE}`: Returns the `DriveStatusInfo` for that specific drive from the pool (without `"pool"`). If the requested drive is not registered in the pool, returns a freshly initialized `DriveStatusInfo` for that drive path along with `"pool"`.

**Response `200 OK` (JSON, default without `?drive`)**:
```json
{
  "drive": "D:\\",
  "disc": "KILL_BILL_VOL1",
  "status": "Ready (Selected: Kill Bill: Vol. 1)",
  "current_title": "Kill Bill: Vol. 1",
  "progress": 45.2,
  "fps": "28.5",
  "speed": "2.4x",
  "has_selected_movie": true,
  "is_series": false,
  "year": 2003,
  "pool": [
    {
      "drive": "D:\\",
      "disc": "KILL_BILL_VOL1",
      "status": "Ready (Selected: Kill Bill: Vol. 1)",
      "current_title": "Kill Bill: Vol. 1",
      "progress": 45.2,
      "fps": "28.5",
      "speed": "2.4x",
      "has_selected_movie": true,
      "is_series": false,
      "year": 2003
    }
  ]
}
```

#### `GET /api/pool/status` (Alias: `GET /api/drives/status`)
Returns the operational status of every drive registered in the multi-drive pool (`DrivePool`), sorted alphabetically by drive path.

**Response `200 OK` (JSON)**:
```json
{
  "drives": [
    {
      "drive": "D:\\",
      "disc": "ALIENS_DISC1",
      "status": "Ripping",
      "current_title": "Aliens",
      "progress": 68.4,
      "fps": "52.0",
      "speed": "8.2x",
      "has_selected_movie": true,
      "is_series": false,
      "year": 1986
    },
    {
      "drive": "E:\\",
      "disc": "",
      "status": "Idle",
      "current_title": "",
      "progress": 0.0,
      "fps": "0",
      "speed": "0x",
      "has_selected_movie": false,
      "is_series": false,
      "year": null
    }
  ],
  "count": 2
}
```

#### `GET /api/drives`
Detects and lists optical drive paths attached to the host OS (`detect_dvd_drives`).

**Response `200 OK` (JSON)**:
```json
{
  "drives": [
    "D:\\",
    "E:\\"
  ],
  "count": 2
}
```

#### `GET /api/health`
Health-check probe for Docker, Kubernetes, and systemd monitoring. Requires API key authentication when an API key is active via `api::set_api_key`.

**Response `200 OK` (JSON)**:
```json
{
  "status": "healthy",
  "appliance_state": "Idle"
}
```

#### `GET /api/events`
Server-Sent Events (`Content-Type: text/event-stream`, `Cache-Control: no-cache`, `Connection: keep-alive`) stream emitting **10 consecutive `DriveStatusInfo` JSON snapshots** of the primary appliance status at **500 ms intervals** before closing the connection (browser `EventSource` clients automatically reconnect).

**Stream Event Output**:
```text
data: {"drive":"D:\\","disc":"THE_MATRIX","status":"Ripping","current_title":"The Matrix","progress":42.8,"fps":"65.2","speed":"2.6x","has_selected_movie":true,"is_series":false,"year":1999}

```

*(Library consumers can also use `dvd_ripper::api::SseBroadcastEngine` to manage custom multi-subscriber SSE channels.)*

#### `GET /api/ws`
WebSocket HTTP upgrade handshake stub returning `HTTP/1.1 101 Switching Protocols` (`Upgrade: websocket`, `Connection: Upgrade`, static `Sec-WebSocket-Accept` header). Full bidirectional WebSocket frame streaming is not implemented; use `GET /api/events` (SSE) or `GET /api/status` for live status updates.

---

### 2.2 Metadata Search & Selection

#### `GET /api/search?q={QUERY}`
Queries the metadata search cascade (`fetch_search_candidates` — TMDB / OMDb / IMDb Suggest) and returns an array of `SearchCandidate` objects. Returns `[]` when `q` is empty.

**Response `200 OK` (JSON)**:
```json
[
  {
    "title": "Kill Bill: Vol. 1",
    "year": 2003,
    "imdb_id": "tt0266697",
    "type_field": "movie",
    "poster_url": "https://m.media-amazon.com/images/M/..."
  }
]
```

#### `POST /api/select`
Resolves full metadata for an IMDb ID (`lookup_omdb_by_id`) and binds it to the target drive, transitioning that drive to `"Ready (Selected: <Title>)"`.

**Parameters (Query String or JSON Body)**:
- `imdb_id` (string, **required**): IMDb identifier (e.g. `tt0266697`).
- `drive` (string, optional): Target optical drive path; defaults to the server's configured drive.

**Response `200 OK` (JSON)**:
```json
{
  "success": true,
  "drive": "D:\\",
  "title": "Kill Bill: Vol. 1",
  "year": 2003,
  "is_series": false
}
```

- Returns `400 Bad Request` (`{"success": false, "message": "Missing imdb_id parameter"}`) if `imdb_id` is omitted.
- Returns `404 Not Found` (`{"success": false, "message": "Failed to find metadata for IMDb ID"}`) if the lookup fails.

---

### 2.3 Ripping & Appliance Control

#### `POST /api/rip`
Spawns a background rip worker thread (`execute_rip_for_drive`) for the specified drive once a disc is present and a movie/show has been selected.

**Parameters (Query String or JSON Body)**:
Only `drive` and `iso` are parsed from the request; all other encoding and post-processing settings are loaded from `dvd-ripper.toml` / `~/.dvd-ripper/config.toml` (for TV series, `out_dir` defaults to `"TV"`, `all_episodes = true`, and `auto_boxset = true`):
```json
{
  "drive": "D:\\",
  "iso": false
}
```
- `drive` (string, optional): Target optical drive path; defaults to the server's configured drive.
- `iso` (boolean, optional — query `iso=true`/`iso=1` or JSON `true`): When `true`, performs a 1:1 archival ISO disc dump instead of transcoding/remuxing.

**Response `200 OK` (JSON)**:
```json
{
  "success": true,
  "drive": "D:\\",
  "message": "Started ripping on drive D:\\"
}
```

**Response `400 Bad Request` (JSON)** (e.g., no disc inserted or no title selected):
```json
{
  "success": false,
  "drive": "D:\\",
  "message": "No movie/show selected for drive 'D:\\'. Please select a title first."
}
```

#### `POST /api/cancel`
Signals cooperative cancellation to an active rip worker.

**Parameters (Query String or JSON Body)**:
- `drive` (string, optional): Cancels only the specified drive via `DrivePool::cancel`. If omitted, cancels **all** active drives in the pool (`cancel_all_drive_rips`) and trips the global cancel flag.

**Response `200 OK` (JSON, when `drive` is specified)**:
```json
{
  "success": true,
  "drive": "D:\\",
  "message": "Cancellation signal sent to drive D:\\"
}
```

**Response `200 OK` (JSON, when `drive` is omitted)**:
```json
{
  "success": true,
  "count": 2,
  "message": "Cancellation signal sent to all active ripping jobs"
}
```

#### `POST /api/eject`
Ejects the optical tray for the target drive (`eject_disc`) and resets that drive's status to `"Idle"`.

**Parameters (Query String or JSON Body)**:
- `drive` (string, optional): Target optical drive path.

**Response `200 OK` (JSON)**:
```json
{
  "success": true,
  "drive": "D:\\"
}
```

#### `POST /api/acoustic`
Applies a rotational speed / acoustic profile to the target optical drive via `ScsiSpeedController::apply_profile`.

**Parameters (Query String or JSON Body)**:
- `profile` (string, optional, default `"balanced"`): `silent` (4x), `balanced` (8x), or `turbo` (max speed).
- `drive` (string, optional): Target optical drive path.

**Response `200 OK` (JSON)**:
```json
{
  "success": true,
  "profile": "silent",
  "drive": "D:\\",
  "message": "Drive acoustic profile set to silent"
}
```

#### `POST /api/trigger`
Reads the current optical volume label from the target drive (falling back to `"DVD_DISC"`) and marks the disc as detected on the primary appliance status. Useful in polling-restricted or udev-triggered environments.

**Parameters (Query String or JSON Body)**:
- `drive` (string, optional): Target optical drive path.

**Response `200 OK` (JSON)**:
```json
{
  "success": true,
  "disc": "KILL_BILL_VOL1"
}
```

#### `GET /api/thumbnail`
Extracts and returns a live JPEG frame snapshot (`Content-Type: image/jpeg`) from a DVD title using FFmpeg (`FFMPEG` env var or `"ffmpeg"`).

**Query Parameters**:
- `title` (integer, optional, default `1`): 1-based DVD title number.
- `time` (number, optional, default `120.0`): Seek timestamp in seconds.
- `drive` (string, optional): Target optical drive path; defaults to the server's configured drive.

Returns raw JPEG bytes (`200 OK`, `image/jpeg`) or `500 Internal Server Error` JSON (`{"success": false, "message": "..."}`).

---

### 2.4 Job Queue Management

#### `GET /api/queue/list`
Returns all persistent `JobItem` records from `job_queue.json` (`FileJobQueueRepository`). Optional fields (`spool_path`, `output_path`, `title_number`, `season`, `episode`) are omitted when `null`.

**Response `200 OK` (JSON)**:
```json
[
  {
    "id": "job_a1b2c3d4",
    "title": "Aliens",
    "media_type": "Movie",
    "drive": "D:\\",
    "status": "Queued",
    "timestamp": "2026-08-17 16:30:00",
    "progress": 0.0,
    "priority": 1
  }
]
```

#### `POST /api/queue/add`
Enqueues a single ripping job on the server's default drive.

**Parameters (Query String or JSON Body)**:
- `title` (string, optional, default `"Unknown"`): Display title.
- `type` (string, optional, default `"Movie"`): Media type string (e.g. `"Movie"`, `"TV"`).

**Response `200 OK` (JSON)**:
```json
{
  "success": true,
  "job_id": "job_a1b2c3d4"
}
```

#### `POST /api/queue/remove`
Removes a queued job by ID.

**Parameters (Query String or JSON Body)**:
- `id` (string, required): Job ID (e.g. `job_a1b2c3d4`).

**Response `200 OK` (JSON)**:
```json
{
  "success": true
}
```

#### `POST /api/queue/batch`
Enqueues multiple ripping jobs from a JSON array body. Each object reads `"title"` (default `"Unknown"`), `"media_type"` (default `"Movie"`), and optional `"drive"` (defaults to server drive).

**Request Body (JSON)**:
```json
[
  { "title": "Firefly - S01E01", "media_type": "TV", "drive": "D:\\" },
  { "title": "Firefly - S01E02", "media_type": "TV", "drive": "D:\\" }
]
```

**Response `200 OK` (JSON)**:
```json
{
  "success": true,
  "job_ids": ["job_a1b2c3d4", "job_e5f60718"],
  "count": 2
}
```

---

### 2.5 Ripping History & Disc Metadata Cache

#### `GET /api/history`
Returns persistent `RipRecord` entries from `ripping_history.json` (newest first). Optional metadata fields (`disc_label`, `year`, `duration_secs`, `file_size_bytes`, `video_codec`, `audio_lang`, `subtitles_enabled`) are omitted when `None`.

**Response `200 OK` (JSON)**:
```json
[
  {
    "title": "Kill Bill: Vol. 1",
    "media_type": "Movie",
    "output_path": "Films/Kill Bill Vol. 1 (2003)/Kill Bill Vol. 1 (2003).mp4",
    "timestamp": "2026-11-03 14:12:00",
    "status": "Completed",
    "disc_label": "KILL_BILL_VOL1",
    "year": 2003,
    "duration_secs": 420.5,
    "file_size_bytes": 4831838208,
    "video_codec": "h264"
  }
]
```

#### `POST /api/history/clear`
Clears all records in `ripping_history.json`.

**Response `200 OK` (JSON)**:
```json
{
  "success": true,
  "message": "Ripping history cleared"
}
```

#### `GET /api/disc-cache`
Returns all `CachedDiscEntry` records stored in `disc_cache.json` (`DiskFingerprintCache::list_all_entries`), sorted by `cached_at` descending. See [METADATA_AND_DISC_CACHING.md](METADATA_AND_DISC_CACHING.md) for fingerprint hashing and cache lifecycle details.

**Response `200 OK` (JSON)**:
```json
[
  {
    "fingerprint": "disc_a9b8c7d6e5f43210",
    "volume_label": "KILL_BILL_VOL1",
    "metadata": {
      "title": "Kill Bill: Vol. 1",
      "year": 2003,
      "runtime_secs": 6660.0,
      "plot": "After awakening from a four-year coma...",
      "poster_url": "https://m.media-amazon.com/images/M/...",
      "poster_bytes": null,
      "is_series": false,
      "genre": "Action, Crime, Thriller",
      "director": "Quentin Tarantino",
      "actors": "Uma Thurman, David Carradine",
      "rating": "8.2",
      "total_seasons": null
    },
    "title_number": 1,
    "is_tv": false,
    "season": null,
    "cached_at": "2026-11-03T14:10:00+00:00"
  }
]
```

---

### 2.6 Multi-Disc Box Set & Drive Diagnostics

#### `GET /api/boxset`
Returns an array of `BoxSetRecord` objects tracking cumulative multi-disc TV episode numbering (`boxsets.json`).

**Response `200 OK` (JSON)**:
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

#### `POST /api/boxset/reset`
Resets the cumulative episode counter for a show and season.

**Parameters (Query String or JSON Body)**:
- `show` (string, required): Show title.
- `season` (integer, optional, default `1`): Season number.

**Response `200 OK` (JSON)**:
```json
{
  "success": true,
  "show": "The Office",
  "season": 1
}
```

#### `POST /api/benchmark`
Runs a 10-second optical drive read/demux throughput benchmark (`FfmpegDriveBenchmarkService::benchmark`) on the requested drive (`drive` defaults to `"auto"`).

**Response `200 OK` (JSON)**:
```json
{
  "drive_path": "D:\\",
  "test_duration_secs": 10,
  "read_bytes": 125829120,
  "read_speed_mbps": 12.58,
  "demux_speed_mbps": 18.2,
  "fps": "45.0",
  "rating_summary": "Standard DVD Read Speed (8x Speed)"
}
```

On failure, returns `500 Internal Server Error` with `{"error": "<details>"}`.

---

### 2.7 Interactive API Docs, OpenAPI v3 Specification & Prometheus Metrics

#### `GET /docs`
Serves an embedded dark-theme **RapiDoc** interactive documentation page (`Content-Type: text/html`) backed by `/api/openapi.json`. Public (no API key required).

#### `GET /api/openapi.json`
Returns the embedded OpenAPI 3.0.0 JSON specification (`OPENAPI_V3_JSON`). Public (no API key required).

> [!NOTE]
> **Embedded OpenAPI Spec Scope**: `OPENAPI_V3_JSON` documents the 22 core REST routes under `/api/*`. Additional server routes — including `/api/drives/status` (alias of `/api/pool/status`), `/api/queue/batch`, `/api/trigger`, `/api/ws`, `/docs`, `/dashboard`, and `/metrics` — are handled by the server router but are not listed in the static OpenAPI document.

#### `GET /metrics`
Returns Prometheus text exposition format metrics (`Content-Type: text/plain; version=0.0.4; charset=utf-8`). Public (no API key required).

```text
# HELP dvd_ripper_completed_rips_total Total number of successful DVD ripping jobs
# TYPE dvd_ripper_completed_rips_total counter
dvd_ripper_completed_rips_total 12

# HELP dvd_ripper_failed_rips_total Total number of failed DVD ripping jobs
# TYPE dvd_ripper_failed_rips_total counter
dvd_ripper_failed_rips_total 0

# HELP dvd_ripper_active_jobs Current number of active DVD ripping processes
# TYPE dvd_ripper_active_jobs gauge
dvd_ripper_active_jobs 1

# HELP dvd_ripper_queued_jobs Current number of pending ripping jobs in queue
# TYPE dvd_ripper_queued_jobs gauge
dvd_ripper_queued_jobs 2

# HELP dvd_ripper_progress_percent Current ripping job progress percentage
# TYPE dvd_ripper_progress_percent gauge
dvd_ripper_progress_percent 64.5
```

See [PROMETHEUS_AND_MONITORING.md](PROMETHEUS_AND_MONITORING.md) for scrape configurations, Grafana queries, and health probes.

---

### 2.8 Embedded Web Dashboard

#### `GET /`, `GET /index.html`, `GET /dashboard`
Serves the self-contained HTML5/CSS3/JavaScript web dashboard (`EMBEDDED_DASHBOARD_HTML`). See [WEB_DASHBOARD_AND_REMOTE_CONTROL.md](WEB_DASHBOARD_AND_REMOTE_CONTROL.md) for UI layout, SSE + polling behavior, and remote control workflows.

---

### 2.9 Outbound Webhooks & Smart-Home Notifications

In addition to inbound REST requests, `dvd-ripper` dispatches outbound HTTP webhooks (including automatic Discord rich embeds and Telegram HTML builders) and MQTT 3.1.1 Home Assistant telemetry. See [NOTIFICATIONS_AND_SMART_HOME.md](NOTIFICATIONS_AND_SMART_HOME.md) for complete payload schemas, `Authorization: Bearer` / `X-Webhook-Secret` headers, and MQTT topic definitions.

---

## 3. Appliance State Machine Transitions

Each `DriveStatusInfo` entry transitions through the following `status` values during daemon and REST API operation:

- `"Idle"`: Drive is empty, ejected, or reset after completion.
- `"Detected - Search Required"`: Optical disc inserted (`set_disc_detected`). In controlled workflow mode, ripping stays paused until a title is selected via `POST /api/select`.
- `"Ready (Selected: <Title>)"`: Candidate metadata bound to the drive (`set_selected_metadata`); ready to start ripping via `POST /api/rip`.
- `"Ripping"`: Background extraction worker is actively running.
- `"Completed"`: Rip succeeded (`progress: 100.0`). Held for 3 seconds before automatically resetting to `"Idle"`.
- `"Cancelled"`: Ripping job was cooperatively terminated via `POST /api/cancel`.
- `"Failed"`: Ripping aborted with an error (also records a failure entry in `ripping_history.json` and increments `dvd_ripper_failed_rips_total`).

---

## See Also
- [DAEMON_APPLIANCE_MODE.md](DAEMON_APPLIANCE_MODE.md) — Headless multi-drive daemon lifecycle and systemd deployment
- [MULTI_DRIVE_POOL.md](MULTI_DRIVE_POOL.md) — Concurrent multi-drive pool orchestration
- [WEB_DASHBOARD_AND_REMOTE_CONTROL.md](WEB_DASHBOARD_AND_REMOTE_CONTROL.md) — Embedded browser UI guide
- [PROMETHEUS_AND_MONITORING.md](PROMETHEUS_AND_MONITORING.md) — Prometheus metrics, Grafana panels, and container probes
- [NOTIFICATIONS_AND_SMART_HOME.md](NOTIFICATIONS_AND_SMART_HOME.md) — Webhooks (Discord/Telegram/Slack/Ntfy/Gotify) and MQTT 3.1.1 / Home Assistant
- [DOCKER_DEPLOYMENT.md](DOCKER_DEPLOYMENT.md) — Containerized appliance setup
- [METADATA_AND_DISC_CACHING.md](METADATA_AND_DISC_CACHING.md) — Metadata lookup waterfall and `disc_cache.json`
