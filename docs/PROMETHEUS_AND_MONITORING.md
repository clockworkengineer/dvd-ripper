# Prometheus Metrics & Health Monitoring Guide — `dvd-ripper`

`dvd-ripper` exposes a native, zero-dependency Prometheus text exposition endpoint and container-ready health probes (`src/api.rs`) for homelab observability (Prometheus / Grafana), Unraid / TrueNAS appliances, Docker Compose, and Kubernetes deployments.

---

## 1. Endpoints Overview

| Endpoint | HTTP Method | Content-Type | Auth Required? | Purpose |
|---|---|---|---|---|
| `/metrics` | `GET` | `text/plain; version=0.0.4; charset=utf-8` | No (Public) | Standard Prometheus text metrics exposition. |
| `/api/status` | `GET` | `application/json` | No (Public) | Primary appliance status + multi-drive `pool` snapshot. |
| `/api/health` | `GET` | `application/json` | **Yes (if API key set)** | Liveness & readiness probe (`{"status":"healthy","appliance_state":"..."}`). |
| `/api/pool/status` | `GET` | `application/json` | **Yes (if API key set)** | Detailed per-drive multi-drive pool telemetry (alias: `/api/drives/status`). |

> [!NOTE]
> **Authentication Behavior for `/api/health`**: In `src/api.rs`, every route under `/api/*` except `/api/status` and `/api/openapi.json` is gated by `validate_api_key_header` when an API key is active via `api::set_api_key`. When no API key is configured, `/api/health` is publicly accessible; when an API key is active, supply `Authorization: Bearer <KEY>` or `?api_key=<KEY>` (or probe `/api/status` / `/metrics` for unauthenticated liveness checks).

---

## 2. Metric Catalog & Semantics

The embedded web server exposes **5 metrics** at `http://<host>:8080/metrics` (`render_prometheus_metrics()` in `src/api.rs`):

```text
# HELP dvd_ripper_completed_rips_total Total number of successful DVD ripping jobs
# TYPE dvd_ripper_completed_rips_total counter
dvd_ripper_completed_rips_total 14

# HELP dvd_ripper_failed_rips_total Total number of failed DVD ripping jobs
# TYPE dvd_ripper_failed_rips_total counter
dvd_ripper_failed_rips_total 1

# HELP dvd_ripper_active_jobs Current number of active DVD ripping processes
# TYPE dvd_ripper_active_jobs gauge
dvd_ripper_active_jobs 1

# HELP dvd_ripper_queued_jobs Current number of pending ripping jobs in queue
# TYPE dvd_ripper_queued_jobs gauge
dvd_ripper_queued_jobs 3

# HELP dvd_ripper_progress_percent Current ripping job progress percentage
# TYPE dvd_ripper_progress_percent gauge
dvd_ripper_progress_percent 72.8
```

### Metric Details
1. **`dvd_ripper_completed_rips_total`** (`counter`):
   - Monotonic `AtomicU64` counter in `ApplianceStateStore` incremented by `increment_completed_rips()` whenever a rip triggered via `execute_rip_for_drive` completes successfully.
2. **`dvd_ripper_failed_rips_total`** (`counter`):
   - Monotonic `AtomicU64` counter in `ApplianceStateStore` incremented by `increment_failed_rips()` whenever a rip fails with an error.
3. **`dvd_ripper_active_jobs`** (`gauge`):
   - Reports **`0` or `1`**, computed from `DriveStatusInfo::is_active_rip()` on the **primary appliance status** (`snapshot_metrics()`). To inspect per-drive concurrency across all drives in a multi-drive pool, query `GET /api/pool/status` (see [MULTI_DRIVE_POOL.md](MULTI_DRIVE_POOL.md)).
4. **`dvd_ripper_queued_jobs`** (`gauge`):
   - Current count of entries persisted in `FileJobQueueRepository` (`src/infrastructure/storage/job_queue.rs`, backed by `job_queue.json`).
5. **`dvd_ripper_progress_percent`** (`gauge`):
   - Floating-point percentage (`0.0` to `100.0`, formatted to one decimal place) of the primary appliance status.

---

## 3. Prometheus Scrape Configuration

Add the following scrape job to your `prometheus.yml`:

```yaml
scrape_configs:
  - job_name: "dvd_ripper"
    scrape_interval: 10s
    scrape_timeout: 5s
    static_configs:
      - targets: ["192.168.1.100:8080"]
        labels:
          instance: "nas-optical-appliance"
          environment: "production"
```

---

## 4. Grafana Dashboard Examples

### 4.1 Rip Progress Gauge Panel
- **Query (PromQL)**:
  ```promql
  dvd_ripper_progress_percent
  ```
- **Visualization**: Gauge (`0` to `100%`) with threshold coloring:
  - `0 – 50%`: Blue
  - `50 – 90%`: Yellow
  - `90 – 100%`: Green

### 4.2 Active Rip Indicator & Queue Depth
- **Queries (PromQL)**:
  ```promql
  dvd_ripper_active_jobs
  dvd_ripper_queued_jobs
  ```
- **Visualization**: Stat / Time Series panels.

### 4.3 Daily Rip Throughput & Failure Rate
- **Queries (PromQL)**:
  ```promql
  increase(dvd_ripper_completed_rips_total[24h])
  increase(dvd_ripper_failed_rips_total[24h])
  ```
- **Visualization**: Time Series / Stat panels.

---

## 5. Container & Kubernetes Health Probes

The repository's [`../Dockerfile`](../Dockerfile) installs `curl` and exposes port `8080`, enabling native HTTP healthchecks against `/api/health`.

### 5.1 Docker Compose Healthcheck
Matches [`../docker-compose.yml`](../docker-compose.yml) and [DOCKER_DEPLOYMENT.md](DOCKER_DEPLOYMENT.md):

```yaml
services:
  dvd-ripper:
    build:
      context: .
      dockerfile: Dockerfile
    image: dvd-ripper:latest
    ports:
      - "8080:8080"
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:8080/api/health"]
      interval: 30s
      timeout: 5s
      retries: 3
      start_period: 10s
```

*(If an API key is enabled via `api::set_api_key`, include `-H "Authorization: Bearer ${API_KEY}"` in the `curl` test or target `http://localhost:8080/api/status`.)*

### 5.2 Kubernetes Pod Spec
```yaml
livenessProbe:
  httpGet:
    path: /api/health
    port: 8080
  initialDelaySeconds: 15
  periodSeconds: 20
readinessProbe:
  httpGet:
    path: /api/health
    port: 8080
  initialDelaySeconds: 5
  periodSeconds: 10
```

---

## See Also
- [DOCKER_DEPLOYMENT.md](DOCKER_DEPLOYMENT.md) — Docker, Compose, device passthrough, and Unraid/TrueNAS setup
- [API_REFERENCE.md](API_REFERENCE.md) — Complete REST API and `/metrics` / `/api/health` schemas
- [TELEMETRY_AND_EVENT_STREAMS.md](TELEMETRY_AND_EVENT_STREAMS.md) — Internal event streams, SSE, and notification adapters
- [NOTIFICATIONS_AND_SMART_HOME.md](NOTIFICATIONS_AND_SMART_HOME.md) — MQTT 3.1.1 / Home Assistant sensors and webhooks
