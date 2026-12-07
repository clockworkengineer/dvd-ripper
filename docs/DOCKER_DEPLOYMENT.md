# Docker & Container Appliance Deployment Guide

`dvd-ripper` ships with a multi-stage [`Dockerfile`](../Dockerfile) and [`docker-compose.yml`](../docker-compose.yml) designed to run a lightweight, headless optical-ripping appliance on Linux homelab servers, NAS appliances (**Unraid**, **TrueNAS SCALE**, **OpenMediaVault**), and SBCs.

---

## 1. Container Image Architecture

The multi-stage [`Dockerfile`](../Dockerfile) builds a stripped headless binary (no GUI/X11 dependencies) and packages it into a minimal `debian:bookworm-slim` runtime:

| Stage | Base Image | Purpose |
| :--- | :--- | :--- |
| **1. Builder** | `rust:1.88-bookworm` | Compiles `dvd-ripper` (MSRV 1.88, Rust Edition 2024) with `cargo build --release --no-default-features --features cli --bin dvd-ripper` and dependency layer caching. |
| **2. Runtime** | `debian:bookworm-slim` | Installs `ffmpeg`, `libdvd-pkg`, `ca-certificates`, `udev`, and `curl`, copies `/usr/local/bin/dvd-ripper`, runs as unprivileged `dvdripper` (UID 1000, `cdrom` group), exposes port **`8080`**, defines a `/api/health` `HEALTHCHECK`, declares `/output` and `/config` volumes, and runs with OCI license `MIT OR Apache-2.0`. |

- **Entrypoint & Default Command**:
  ```dockerfile
  EXPOSE 8080
  ENTRYPOINT ["dvd-ripper"]
  CMD ["/dev/sr0", "--daemon", "--out-dir", "/output"]
  ```
  Notice that `/dev/sr0` is passed as a **positional argument** (`dvd-ripper [OPTIONS] [INPUT]`) rather than a named option flag.

---

## 2. Quickstart with Docker Compose

### 2.1 Prepare Host Directories & Config

```bash
mkdir -p config output
cp dvd-ripper.toml.example config/dvd-ripper.toml
```

Edit `config/dvd-ripper.toml` for your appliance defaults:

```toml
# config/dvd-ripper.toml
out_dir = "/output"
films_dir = "Films"
tv_dir = "TV"
engine = "auto"
codec = "hevc"
preset = "medium"
crf = 20
auto_rip = true
min_free_gb = 15
checksum = true
acoustic_profile = "silent"

# Optional integrations
# api_key = "replace-with-strong-secret"
# mqtt_broker = "192.168.1.50:1883"
# webhook_url = "https://discord.com/api/webhooks/..."
# plex_url = "http://192.168.1.100:32400"
# plex_token = "your-plex-token"
```

### 2.2 `docker-compose.yml`

```yaml
services:
  dvd-ripper:
    build:
      context: .
      dockerfile: Dockerfile
    image: dvd-ripper:latest
    container_name: dvd-ripper
    restart: unless-stopped
    read_only: true
    tmpfs:
      - /tmp:noexec,nosuid,size=512m
    cap_drop:
      - ALL
    security_opt:
      - no-new-privileges:true
    pids_limit: 256
    mem_limit: 2g
    ports:
      # Bind to host loopback by default; place behind a TLS reverse proxy for LAN access
      - "127.0.0.1:8080:8080"
    devices:
      # Pass through primary optical drive
      - /dev/sr0:/dev/sr0
    volumes:
      # Completed MKV / MP4 / ISO output library
      - ./output:/output
      # Persistent TOML config, history, queue & disc cache
      - ./config:/config
    environment:
      - RUST_LOG=info
      # Optional: supply your own TMDB v3 API key for metadata lookups
      # - TMDB_API_KEY=your_tmdb_key
    command:
      - "/dev/sr0"
      - "--daemon"
      - "--out-dir"
      - "/output"
      - "--config"
      - "/config/dvd-ripper.toml"
```

### 2.3 Build & Launch

```bash
docker compose up -d --build
docker compose logs -f dvd-ripper
```

Once running, the embedded server in [`src/daemon.rs`](../src/daemon.rs) binds port **`8080`**:

- **Web Dashboard**: `http://<host>:8080/`
- **Interactive API Docs (RapiDoc)**: `http://<host>:8080/docs`
- **OpenAPI Spec**: `http://<host>:8080/api/openapi.json`
- **Live Status (JSON)**: `http://<host>:8080/api/status`
- **SSE Event Stream**: `http://<host>:8080/api/events`
- **Prometheus Metrics**: `http://<host>:8080/metrics`

---

## 3. Optical Drive & Hardware Passthrough

### 3.1 Single & Multi-Drive Pools

Identify optical block devices and SCSI generic nodes on the Linux host:

```bash
ls -la /dev/sr* /dev/sg*
lsscsi -g
```

To monitor multiple drives simultaneously with [`DaemonDriveWatcher`](../src/daemon.rs), pass each device into the container and supply `--drive-pool` (alias `--drives`) or rely on positional `auto` discovery:

```yaml
    devices:
      - /dev/sr0:/dev/sr0
      - /dev/sr1:/dev/sr1
      # Include matching SCSI generic devices if using MakeMKV inside a custom image
      # - /dev/sg0:/dev/sg0
      # - /dev/sg1:/dev/sg1
    command:
      - "auto"
      - "--daemon"
      - "--drive-pool"
      - "/dev/sr0,/dev/sr1"
      - "--out-dir"
      - "/output"
      - "--config"
      - "/config/dvd-ripper.toml"
```

### 3.2 `libdvdcss2` Decryption Note

Debian's `libdvd-pkg` package is a downloader/builder wrapper for `libdvdcss2` (it is not pre-built into Debian mirrors for licensing reasons). If FFmpeg's `dvdvideo` demuxer reports encrypted sector errors on commercial CSS DVDs inside the container, complete the one-time `dpkg-reconfigure` step in a derived image or container shell:

```dockerfile
FROM dvd-ripper:latest
RUN DEBIAN_FRONTEND=noninteractive dpkg-reconfigure libdvd-pkg
```

Alternatively, bind-mount or install `makemkvcon` for CSS + Blu-ray AACS/BD+ hardware decryption (remember to pass through `/dev/sg*` alongside `/dev/sr*` for MakeMKV).

### 3.3 Hardware Transcoding (VAAPI / QSV / NVENC)

- **Intel Quick Sync (QSV) / AMD & Intel VAAPI**: Pass through `/dev/dri` so FFmpeg can access `/dev/dri/renderD128`:
  ```yaml
  devices:
    - /dev/sr0:/dev/sr0
    - /dev/dri:/dev/dri
  ```
  Then configure `--hwaccel vaapi` or `--hwaccel qsv` (add `--hwaccel-fallback` to drop back cleanly to CPU encoding if a surface fails).
- **NVIDIA NVENC**: Use the NVIDIA Container Toolkit (`runtime: nvidia` or `deploy.resources.reservations.devices` with `capabilities: [gpu]`) and `--hwaccel nvenc`.

---

## 4. Healthchecks & Prometheus Monitoring

### Container Healthcheck

`GET /api/status` and `GET /metrics` are accessible without authentication even when `--api-key` is configured, whereas `GET /api/health` requires `Authorization: Bearer <KEY>` when `--api-key` is active (see [`src/api.rs`](../src/api/mod.rs)).

```yaml
    healthcheck:
      # Works both with and without --api-key enabled
      test: ["CMD", "curl", "-fsS", "http://127.0.0.1:8080/api/status"]
      interval: 30s
      timeout: 5s
      retries: 3
      start_period: 10s
```

If you prefer probing `/api/health` with API key protection enabled, pass the header:

```yaml
      test: ["CMD-SHELL", "curl -fsS -H \"Authorization: Bearer ${DVD_API_KEY}\" http://127.0.0.1:8080/api/health"]
```

### Prometheus Scrape Configuration

[`src/api.rs`](../src/api/mod.rs) exposes 5 native Prometheus metrics at `GET /metrics`:

- `dvd_ripper_completed_rips_total` (counter)
- `dvd_ripper_failed_rips_total` (counter)
- `dvd_ripper_active_jobs` (gauge — `0` or `1` for primary drive)
- `dvd_ripper_queued_jobs` (gauge)
- `dvd_ripper_progress_percent` (gauge)

```yaml
# prometheus.yml
scrape_configs:
  - job_name: "dvd-ripper"
    scrape_interval: 15s
    metrics_path: /metrics
    static_configs:
      - targets: ["dvd-ripper:8080"]
```

---

## 5. NAS Platform Notes (Unraid & TrueNAS SCALE)

### Unraid

1. Locate your optical drive paths via Unraid terminal (`ls -l /dev/sr* /dev/sg*`).
2. In the Docker template, add **Device** mappings for `/dev/sr0` (and `/dev/sgX` if using MakeMKV) and **Path** mappings:
   - `/mnt/user/media` → `/output`
   - `/mnt/user/appdata/dvd-ripper` → `/config`
3. Map **Port** `8080` → `8080` (TCP) in Bridge mode, or use Host networking if you want seamless LAN discovery without port remapping.
4. Set **Post Arguments** to: `/dev/sr0 --daemon --out-dir /output --config /config/dvd-ripper.toml --auto-rip`.
5. If your drive sleeps or ejects inconsistently across Unraid reboots, add `/dev/cdrom` or verify the `/dev/sr*` index after attaching USB enclosures.

### TrueNAS SCALE

1. Deploy as a **Custom App** (or Docker Compose stack in TrueNAS SCALE 24.10+ Electric Eel).
2. Under **Storage**, mount host datasets for `/config` and `/output` (ensure the container UID has write permissions on the target dataset, or set `user: "1000:1000"` matching the dataset owner and the host `cdrom` GID via `group_add`).
3. Under **Devices**, pass through `/dev/sr0` (and `/dev/dri` if using an Intel iGPU for Quick Sync / VAAPI).
4. Expose container port `8080` via NodePort or reverse proxy (Traefik / Nginx Proxy Manager), and enable `--api-key` (or `api_key` in `/config/dvd-ripper.toml`) whenever exposing the dashboard outside a trusted VLAN.

---

## Related Documentation

- [Daemon Appliance Mode](DAEMON_APPLIANCE_MODE.md)
- [Multi-Drive Pool](MULTI_DRIVE_POOL.md)
- [API Reference](API_REFERENCE.md)
- [Web Dashboard & Remote Control](WEB_DASHBOARD_AND_REMOTE_CONTROL.md)
- [Prometheus & Monitoring](PROMETHEUS_AND_MONITORING.md)
- [Notifications & Smart Home](NOTIFICATIONS_AND_SMART_HOME.md)
- [Hardware Acceleration Guide](HARDWARE_ACCELERATION.md)
- [Documentation Index](README.md)
