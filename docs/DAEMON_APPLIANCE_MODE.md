# Headless Appliance Daemon & Automation Guide

`dvd-ripper` provides a **Headless Appliance Daemon Mode** (`--daemon`) designed for unattended media servers, network-attached storage (NAS) devices (Unraid, TrueNAS, Proxmox VE), dedicated Linux backup appliances, and home automation systems.

When launched with `--daemon`, `dvd-ripper` operates as a background service: polling optical drives for disc insertion, identifying disc formats (DVD-Video, Blu-ray, Audio CD), resolving metadata, publishing telemetry over MQTT 3.1.1 and HTTP webhooks, and exposing an embedded HTTP REST API and HTML5 web dashboard on port **8080**.

---

## 1. Launching Daemon Mode

```bash
# Basic Daemon Mode (Controlled Selection Workflow: waits for Web UI/API confirmation)
dvd-ripper --daemon

# Explicit single optical drive (positional [INPUT])
dvd-ripper --daemon /dev/sr0 --out-dir /media/storage

# Multi-Drive Pool Monitoring (monitors D: and E: concurrently)
dvd-ripper --daemon --drive-pool "D:\,E:\"

# Unattended Auto-Rip Mode (automatically identifies metadata, rips, and auto-ejects)
dvd-ripper --daemon --auto-rip

# Multi-Drive Appliance with Auto-Rip, MQTT, and Webhook Telemetry
dvd-ripper --daemon --drive-pool "D:\,E:\" --auto-rip \
  --mqtt-broker 192.168.1.50:1883 \
  --webhook-url https://discord.com/api/webhooks/... \
  --min-free-gb 20
```

> [!NOTE]
> `--mqtt-broker` accepts `HOST:PORT` or `HOST` (defaulting to port `1883`) — pass a raw host/port without a URI scheme prefix. In the CLI binary (`src/main.rs`), the daemon polls each optical drive every **10 seconds**.

---

## 2. Multi-Drive Concurrent Watcher Architecture

When `run_daemon_with_container` (`src/daemon.rs`) starts, `dvd-ripper`:
1. Resolves the optical drives to monitor via `resolve_daemon_drives`:
   - If `--drive-pool` (or its alias `--drives`) is set, uses that comma-separated list.
   - Else if the positional `[INPUT]` is `"auto"` and physical optical drives are detected (`detect_dvd_drives`), monitors **all** detected drives.
   - Otherwise, monitors the single explicit `[INPUT]` path.
2. Initializes the thread-safe, poison-resilient **`DrivePool`** (`src/application/drive_pool.rs`, stored in `ApplianceStateStore::global().pool`) with per-drive `DriveStatusInfo` entries and independent cancellation flags.
3. Launches the embedded HTTP REST API and Web Dashboard server on port **8080** (`0.0.0.0:8080`).
4. Spawns an independent background watcher thread (`spawn_drive_watcher`) for each drive, running a **`DaemonDriveWatcher`** instance that polls `DiscInspector::read_volume_label` and deduplicates repeated reads with `last_processed_label` until the disc is removed or swapped.
5. On every new disc arrival (`process_detected_disc`):
   - Classifies the physical media via `detect_optical_disc_format` into `OpticalDiscFormat` (`DvdVideo`, `BluRay` with `.mpls` playlist probing, or `AudioCd` with RedBook track probing — see [BLURAY_AND_OPTICAL_FORMATS.md](BLURAY_AND_OPTICAL_FORMATS.md)).
   - Marks the drive as `"Detected - Search Required"` in `DrivePool` (`api::set_drive_disc_detected`).
   - Dispatches `NotificationEvent::DiscDetected { label, drive }` through `container.notifier` (`CompositeNotifier`).

```mermaid
graph TD
    Daemon["src/daemon.rs (run_daemon_with_container)"] --> Pool["DrivePool (src/application/drive_pool.rs)"]
    Daemon --> API["src/api.rs (Port 8080 REST API & Web Dashboard)"]
    Daemon --> Watcher1["DaemonDriveWatcher (/dev/sr0 or D:\\)"]
    Daemon --> Watcher2["DaemonDriveWatcher (/dev/sr1 or E:\\)"]
    Watcher1 --> DiscCheck1{"New Volume Label?"}
    Watcher2 --> DiscCheck2{"New Volume Label?"}
    DiscCheck1 -- Yes --> Format1["OpticalDiscFormat Detection + DiscDetected Event"]
    Format1 --> AutoCheck1{"--auto-rip Enabled?"}
    AutoCheck1 -- Yes --> Probe1["probe_disc_use_case() -> Fallback Search"]
    AutoCheck1 -- No --> Wait1["State: 'Detected - Search Required'"]
    Wait1 --> WebUI1["Web UI / POST /api/select"]
    Probe1 --> Rip1["api::execute_rip_for_drive (Worker Thread)"]
    WebUI1 --> Rip1
    Rip1 --> Post1["PostProcessingPipeline (NFO, Artwork, Scans, Eject)"]
```

---

## 3. Workflow Lifecycles: Controlled vs. Unattended Auto-Rip

### 3.1 Controlled Selection Workflow (Default)
To prevent ripping with a misidentified title when discs carry generic volume labels (e.g. `DVD_VIDEO`, `UNTITLED`), `dvd-ripper` pauses after disc detection:

```text
[Idle] ──(Disc Inserted)──> [Detected - Search Required] ──(POST /api/select)──> [Ready (Selected: <Title>)] ──(POST /api/rip)──> [Ripping] ──(Complete)──> [Completed] ──(3s)──> [Idle]
```

1. **`Idle`**: Drive is empty or reset after a previous rip/ejection.
2. **`Detected - Search Required`**: `DaemonDriveWatcher` detects a new volume label, logs the `OpticalDiscFormat`, and dispatches `NotificationEvent::DiscDetected` over configured MQTT and webhook notifiers. Ripping remains paused.
3. **Candidate Search & Selection**:
   - Search candidates via the Web UI Dashboard (`http://localhost:8080`) or `GET /api/search?q=Aliens`.
   - Bind the chosen title to the drive via `POST /api/select?imdb_id=tt0090605&drive=D:\`, transitioning the drive to **`Ready (Selected: Aliens)`**.
4. **`Ripping`**: Trigger extraction from the Web UI **▶ Start Rip** button or `POST /api/rip?drive=D:\`.
5. **`Completed` → `Idle`**: `ExecuteRipPlanUseCase` completes the rip and runs the 8-stage `PostProcessingPipeline` (artwork, `.nfo`, SHA-256 checksum, audit log, history purge, script hook, Plex/Jellyfin/Emby scan, and optical tray eject — see [POST_PROCESSING_PIPELINE.md](POST_PROCESSING_PIPELINE.md)). The drive status shows `"Completed"` for 3 seconds before returning to `"Idle"`.

### 3.2 Unattended Auto-Rip Mode (`--auto-rip`)
When launched with `--auto-rip`, `process_detected_disc` attempts fully automatic identification and extraction:

```text
[Idle] ──(Disc Inserted)──> [probe_disc_use_case() / Search Fallback] ──(Match Found)──> [Ripping] ──(PostProcessingPipeline)──> [Idle]
```

1. **Disc Detection & Format Classification**: `DaemonDriveWatcher` detects the inserted disc, classifies `OpticalDiscFormat` (`DvdVideo`, `BluRay`, or `AudioCd`), updates `DrivePool`, and emits `NotificationEvent::DiscDetected`.
2. **Metadata Resolution (`probe_disc_use_case()`)**: Runs `container.probe_disc_use_case().execute(&PhysicalOpticalDrive::new(drive, &args.ffmpeg))`, which computes the disc fingerprint, checks the offline `DiskFingerprintCache` (`disc_cache.json`), and queries the metadata waterfall (TMDB → OMDb → IMDb Suggest — see [METADATA_AND_DISC_CACHING.md](METADATA_AND_DISC_CACHING.md)).
3. **Volume-Label Search Fallback**: If `probe_disc_use_case()` does not return metadata, the daemon cleans and normalizes the volume label (`clean_volume_label` → `normalize_volume_label_title`), calls `fetch_search_candidates`, and selects the top candidate if available.
4. **Automatic Background Rip**: When a title matches, the daemon calls `api::set_drive_selected_metadata` and immediately launches `api::execute_rip_for_drive` in a background worker thread. Upon completion, the `PostProcessingPipeline` runs configured media server scans, hooks, and tray ejection.
5. **Safe Fallback on Unknown Discs**: If neither `probe_disc_use_case()` nor the search fallback produces a match, the drive remains in `"Detected - Search Required"` awaiting manual selection via the Web UI or REST API.

---

## 4. Home Assistant MQTT 3.1.1 Integration

`dvd-ripper` includes a zero-dependency binary MQTT 3.1.1 publisher in `src/infrastructure/notifications/mqtt.rs` (`MqttNotifier`) with **Home Assistant Auto-Discovery**.

- **Configuration**: Pass `--mqtt-broker 192.168.1.50:1883` on the CLI or set `mqtt_broker = "192.168.1.50:1883"` in `dvd-ripper.toml`.
- **Auto-Discovery Topics** (2 sensors):
  - `homeassistant/sensor/dvd_ripper_status/config`
  - `homeassistant/sensor/dvd_ripper_progress/config`
- **Telemetry Topics** (default CLI/daemon prefix `dvd-ripper`):
  - `dvd-ripper/state` — JSON payload containing `appliance`, `status`, `disc`, `progress`, and `timestamp`.
  - `dvd-ripper/progress` — JSON payload `{"progress": 64.5}`.

For full MQTT 3.1.1 packet framing, Home Assistant discovery payloads, and automation YAML examples, see **[NOTIFICATIONS_AND_SMART_HOME.md](NOTIFICATIONS_AND_SMART_HOME.md)**.

---

## 5. HTTP Webhook Notifications

Configure `--webhook-url <URL>` (and optionally `--webhook-secret <SECRET>`, sent via `Authorization: Bearer <SECRET>` and `X-Webhook-Secret: <SECRET>`) to dispatch real-time HTTP POST JSON alerts compatible with **Discord** (automatic rich embed cards), **Slack**, **Ntfy**, **Telegram**, and **Gotify**.

### Standard Unified Webhook JSON Payload (`build_webhook_payload`)
```json
{
  "appliance": "dvd-ripper",
  "status": "Detected",
  "disc": "ALIENS_DISC1",
  "message": "New DVD disc inserted into drive D:\\. Awaiting movie search & selection.",
  "content": "📀 DVD Ripper [ALIENS_DISC1] - Detected: New DVD disc inserted into drive D:\\. Awaiting movie search & selection.",
  "text": "📀 DVD Ripper [ALIENS_DISC1] - Detected: New DVD disc inserted into drive D:\\. Awaiting movie search & selection.",
  "title": "DVD Ripper Alert",
  "timestamp": "2026-08-21 16:04:12"
}
```

For Discord rich embeds, Telegram HTML formatting, and secret header details, see **[NOTIFICATIONS_AND_SMART_HOME.md](NOTIFICATIONS_AND_SMART_HOME.md)**.

---

## 6. Embedded Web REST API & Appliance Dashboard

While daemon mode is running, access the web control panel at **`http://localhost:8080`** (or `/dashboard`) and interactive API documentation at **`http://localhost:8080/docs`**:

- **Multi-Drive Dashboard**: Displays status cards for every drive in `DrivePool` with progress bars, disc labels, and remote controls.
- **Pool Status (`GET /api/pool/status` or `GET /api/drives/status`)**: Returns `{"drives": [...], "count": N}` with each drive's `DriveStatusInfo`.
- **Per-Drive Candidate Selection (`POST /api/select?imdb_id=...&drive=D:\`)**: Binds resolved metadata to a specific drive.
- **Per-Drive Rip Execution (`POST /api/rip?drive=D:\`)**: Launches background ripping for that drive (add `&iso=true` for 1:1 archival ISO dumping).
- **Per-Drive Cancellation (`POST /api/cancel?drive=D:\`)**: Cancels only the targeted drive's worker (omit `drive` to cancel all active drives).
- **Per-Drive Tray Ejection (`POST /api/eject?drive=D:\`)**: Ejects the targeted drive and resets its status to `"Idle"`.

See [API_REFERENCE.md](API_REFERENCE.md) and [WEB_DASHBOARD_AND_REMOTE_CONTROL.md](WEB_DASHBOARD_AND_REMOTE_CONTROL.md) for complete schemas.

---

## 7. Production Linux & Docker Deployment

### 7.1 Systemd Service Setup
1. Copy [`../contrib/dvd-ripper.service`](../contrib/dvd-ripper.service) to `/etc/systemd/system/dvd-ripper.service` and adjust the drive path / `--out-dir` as needed.
2. Enable and start the service:
   ```bash
   sudo systemctl daemon-reload
   sudo systemctl enable --now dvd-ripper.service
   ```
3. Inspect daemon logs:
   ```bash
   journalctl -u dvd-ripper.service -f
   ```
4. *(Single-drive hosts only)* Optionally install [`../contrib/99-dvd-ripper.rules`](../contrib/99-dvd-ripper.rules) into `/etc/udev/rules.d/` — see the comments in that file before using it on multi-drive pools.

### 7.2 Docker & Container Appliances
For containerized deployment with `/dev/sr0` device passthrough, port `8080`, `libdvdcss2`, and `docker-compose.yml`, see **[DOCKER_DEPLOYMENT.md](DOCKER_DEPLOYMENT.md)**.

---

## 8. Prometheus Telemetry & Health Probes

The daemon exposes standard Prometheus metrics at `GET http://localhost:8080/metrics`:

- `dvd_ripper_completed_rips_total`: Counter of successfully completed rips.
- `dvd_ripper_failed_rips_total`: Counter of failed rip attempts.
- `dvd_ripper_active_jobs`: Gauge (`0` or `1`) indicating whether the primary appliance drive is actively ripping.
- `dvd_ripper_queued_jobs`: Gauge of pending jobs in `FileJobQueueRepository` (`job_queue.json`).
- `dvd_ripper_progress_percent`: Gauge (`0.0`–`100.0`) of the primary active job's progress.

---

## See Also
- [PROMETHEUS_AND_MONITORING.md](PROMETHEUS_AND_MONITORING.md) — Prometheus scraping, Grafana panels, and health probes
- [MULTI_DRIVE_POOL.md](MULTI_DRIVE_POOL.md) — Multi-drive pool topologies and per-drive API control
- [NOTIFICATIONS_AND_SMART_HOME.md](NOTIFICATIONS_AND_SMART_HOME.md) — Webhooks and MQTT 3.1.1 / Home Assistant reference
- [POST_PROCESSING_PIPELINE.md](POST_PROCESSING_PIPELINE.md) — 8-stage post-processing pipeline and script hooks
- [METADATA_AND_DISC_CACHING.md](METADATA_AND_DISC_CACHING.md) — Metadata lookup waterfall and offline `disc_cache.json`
- [BLURAY_AND_OPTICAL_FORMATS.md](BLURAY_AND_OPTICAL_FORMATS.md) — Blu-ray (`BDMV`), DVD-Video, and Audio CD handling
- [DOCKER_DEPLOYMENT.md](DOCKER_DEPLOYMENT.md) — Docker and Compose appliance guide
