# Telemetry, Metrics & Real-Time Event Streams — `dvd-ripper`

`dvd-ripper` uses a decoupled observer and notification architecture so progress updates, disc discovery signals, diagnostic logs, and completion events flow cleanly to the native desktop GUI, the embedded web dashboard, Prometheus scrapers, media servers, and smart-home automation systems.

This document details the core event entities, observer traits, Server-Sent Events (SSE) endpoint, Prometheus exposition format, and outbound notification adapters.

---

## 1. Event Pipeline Architecture

```mermaid
flowchart TD
    Engine["Ripping Engines (FFmpeg / Native / HandBrake / MakeMKV)"] -->|"Zero-Allocation Progress Parsing"| Observer["ProgressObserver Port"]
    Prober["Disc Prober & Analysis (DVD / Blu-ray / Audio CD)"] -->|"mpsc::Sender<ProgressEvent>"| GUI["Native Desktop GUI (eframe/egui)"]

    Observer -->|"GUI Bridge"| GUI
    Observer -->|"DriveStatusProgressObserver"| Store["ApplianceStateStore & DrivePool (src/api.rs)"]

    Store -->|"SSE Stream (GET /api/events)"| WebUI["Embedded Web Dashboard (/dashboard)"]
    Store -->|"Prometheus Scrape (GET /metrics)"| Prom["Prometheus / Grafana"]

    Lifecycle["RipLifecycleExecutor & Daemon"] -->|"NotificationEvent"| Notifiers["CompositeNotifier"]
    PostProc["PostProcessingPipeline (8 Stages)"] --> MediaScan["MediaServerScanPostProcessor"]

    Notifiers --> MQTT["MQTT 3.1.1 Broker (Home Assistant)"]
    Notifiers --> Webhook["HTTP Webhooks (Bearer / X-Webhook-Secret)"]
    Notifiers --> MediaSrv["MediaServerNotifier (Plex / Jellyfin / Emby)"]
    MediaScan --> MediaSrv
```

---

## 2. Core Event Entities & Ports

### 2.1 The `ProgressEvent` Enum (18 Variants)
Defined in [`../src/domain/entities/job.rs`](../src/domain/entities/job.rs), `ProgressEvent` carries all asynchronous discovery, analysis, preview, and transcoding events across `std::sync::mpsc` channels (primarily to the desktop GUI):

```rust
#[derive(Debug, Clone)]
pub enum ProgressEvent {
    Log(String),
    Metadata(FilmMetadata),
    SearchResults(Vec<SearchCandidate>),
    TvEpisodesDetected(Vec<TvEpisodeInfo>),
    TvEpisodeStarted {
        title_num: u32,
    },
    TvEpisodeCompleted {
        title_num: u32,
        output_path: PathBuf,
    },
    BenchmarkFinished(DriveBenchmarkReport),
    BenchmarkFailed(String),
    DetectionFailed(String),
    AutoCrfReady {
        crf: u8,
        mean_ssim: f64,
    },
    DetectedTitle {
        title_num: u32,
        duration_secs: f64,
    },
    TitleThumbnailReady {
        title_num: u32,
        image_bytes: Vec<u8>,
    },
    TitleStreamsProbed(TitleStreamDetails),
    DiscFormatDetected {
        format: OpticalDiscFormat,
        volume_label: Option<String>,
        drive_path: String,
        is_encrypted: bool,
    },
    PreviewClipReady(PathBuf),
    Progress {
        percent: f64,
        fps: String,
        speed: String,
    },
    Success(PathBuf),
    Error(String),
}
```

### 2.2 The `ProgressObserver` Port
Defined in [`../src/domain/ports/transcoder.rs`](../src/domain/ports/transcoder.rs), all five ripping engines report progress through this trait:

```rust
pub trait ProgressObserver: Send + Sync {
    fn on_progress(&self, percent: f64, fps: &str, speed: &str);
    fn on_log(&self, line: &str);
    fn on_title_start(&self, _title_num: u32) {}
    fn on_title_complete(&self, _title_num: u32, _output_path: &Path) {}
}
```

In appliance/daemon mode, `DriveStatusProgressObserver` (`src/api.rs`) implements `ProgressObserver` to forward live `percent`, `fps`, and `speed` updates into `ApplianceStateStore::global().pool` and the primary appliance status.

---

## 3. Server-Sent Events (SSE) Engine (`/api/events`)

When running in daemon mode (`--daemon`) — or when starting the server programmatically via `dvd_ripper::api::start_embedded_api_server` — live status snapshots are streamed at **`GET /api/events`**.

### 3.1 Concurrency & DoS Hardening
- **Max Concurrent Connections**: Bounded to 32 simultaneous clients (`MAX_CONCURRENT_API_CONNECTIONS = 32`). Excess clients receive `HTTP/1.1 503 Service Unavailable`.
- **Socket Timeouts**: 10-second read and write timeouts (`Duration::from_secs(10)`).
- **Request Caps**: `MAX_HEADER_SIZE = 64 KB` (`431`) and `MAX_REQUEST_BODY_SIZE = 1 MB` (`413`).
- **Stream Lifecycle**: Each `GET /api/events` request emits **10 consecutive `DriveStatusInfo` JSON snapshots** spaced **500 ms** apart, then closes cleanly so browser `EventSource` clients reconnect automatically without tying up worker threads indefinitely.
- **Library Broadcast Helper**: `SseBroadcastEngine` (`src/api.rs`) provides a `subscribe()` / `broadcast_json_event()` fan-out helper that prunes disconnected channels automatically.

### 3.2 SSE Event Wire Format
Each frame serializes the primary `DriveStatusInfo` struct as a `data:` event:

```http
HTTP/1.1 200 OK
Content-Type: text/event-stream
Cache-Control: no-cache
Connection: keep-alive

data: {"drive":"D:\\","disc":"INCEPTION","status":"Ripping","current_title":"Inception","progress":42.5,"fps":"58.2","speed":"2.3x","has_selected_movie":true,"is_series":false,"year":2010}

data: {"drive":"D:\\","disc":"INCEPTION","status":"Ripping","current_title":"Inception","progress":43.1,"fps":"58.4","speed":"2.3x","has_selected_movie":true,"is_series":false,"year":2010}

```

---

## 4. Prometheus Metrics Exporter (`/metrics`)

`dvd-ripper` natively renders **5 Prometheus metrics** via `PrometheusMetricsExporter` / `render_prometheus_metrics()` (`src/api.rs`) at `GET /metrics` (`Content-Type: text/plain; version=0.0.4; charset=utf-8`):

```prometheus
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

See [PROMETHEUS_AND_MONITORING.md](PROMETHEUS_AND_MONITORING.md) for Grafana queries, scrape configs, and container probes.

---

## 5. Outbound Notification Adapters (`CompositeNotifier`)

Lifecycle events (`NotificationEvent`: `RipStarted`, `RipProgress`, `RipSuccess`, `RipFailed`, `RipCancelled`, `DiscDetected` in [`../src/domain/ports/notification.rs`](../src/domain/ports/notification.rs)) are fanned out through `CompositeNotifier` (`src/infrastructure/notifications/composite.rs`).

### 5.1 Media Server Library Scans
Implemented in [`../src/infrastructure/notifications/media_servers.rs`](../src/infrastructure/notifications/media_servers.rs) (and invoked during post-processing by `MediaServerScanPostProcessor`), each server receives an HTTP `POST` with up to 3 retry attempts (300 ms / 600 ms / 900 ms backoff):

- **Plex**: `POST /library/sections/all/refresh?X-Plex-Token={token}`
- **Jellyfin**: `POST /Items/Root/Refresh?api_key={key}`
- **Emby**: `POST /Library/Refresh?api_key={key}`

See [MEDIA_SERVER_INTEGRATION.md](MEDIA_SERVER_INTEGRATION.md) for CLI and TOML configuration.

### 5.2 MQTT 3.1.1 Home Automation
Implemented in [`../src/infrastructure/notifications/mqtt.rs`](../src/infrastructure/notifications/mqtt.rs) (`MqttNotifier`):

- **State & Progress Topics** (prefix `dvd-ripper` in CLI/daemon mode via `AppContainer::build_from_args`, or `dvd_ripper` when calling `publish_mqtt_status` directly):
  - `dvd-ripper/state`
  - `dvd-ripper/progress`
- **Home Assistant Auto-Discovery Config Topics** (2 sensors):
  - `homeassistant/sensor/dvd_ripper_status/config`
  - `homeassistant/sensor/dvd_ripper_progress/config`

### 5.3 Authenticated HTTP Webhooks
Implemented in [`../src/infrastructure/notifications/webhook.rs`](../src/infrastructure/notifications/webhook.rs) and [`../src/infrastructure/notifications/rich_webhooks.rs`](../src/infrastructure/notifications/rich_webhooks.rs):

- Dispatches JSON `POST` payloads to `--webhook-url` (automatically rendering Discord rich embed cards when the URL matches `discord.com/api/webhooks/` or `discordapp.com/api/webhooks/`, and the unified JSON alert payload otherwise).
- When `--webhook-secret <SECRET>` is configured, outbound requests include **both** authentication headers:
  ```http
  Authorization: Bearer <SECRET>
  X-Webhook-Secret: <SECRET>
  ```

---

## See Also
- [NOTIFICATIONS_AND_SMART_HOME.md](NOTIFICATIONS_AND_SMART_HOME.md) — Complete webhook, Discord/Telegram, and MQTT 3.1.1 / Home Assistant guide
- [API_REFERENCE.md](API_REFERENCE.md) — REST API routes and SSE details
- [PROMETHEUS_AND_MONITORING.md](PROMETHEUS_AND_MONITORING.md) — Prometheus and Grafana integration
- [POST_PROCESSING_PIPELINE.md](POST_PROCESSING_PIPELINE.md) — 8-stage post-processing pipeline (`MediaServerScanPostProcessor`, audit logs, script hooks)
- [BLURAY_AND_OPTICAL_FORMATS.md](BLURAY_AND_OPTICAL_FORMATS.md) — `OpticalDiscFormat` (`DiscFormatDetected` events for DVD, Blu-ray, Audio CD)
