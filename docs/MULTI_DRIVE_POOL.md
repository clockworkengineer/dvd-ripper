# Multi-Drive Pool & High-Throughput Appliance Guide — `dvd-ripper`

`dvd-ripper` features a **Multi-Drive Concurrent Pool Engine** (`DrivePool` in `src/application/drive_pool.rs`) capable of orchestrating simultaneous ripping operations across multiple physical or virtual optical disc drives. This allows automated disc-ripping stations, robotic autoloaders, and multi-drive NAS towers to maximize throughput across DVD-Video, Blu-ray (`BDMV`), and Audio CD media (see [BLURAY_AND_OPTICAL_FORMATS.md](BLURAY_AND_OPTICAL_FORMATS.md)).

---

## 1. Multi-Drive Hardware Topologies

`dvd-ripper` scales across optical hardware configurations:

```mermaid
graph TD
    Daemon["dvd-ripper --daemon --drive-pool 'D:,E:,F:'"]

    subgraph Pool ["DrivePool Coordinator (src/application/drive_pool.rs)"]
        WatcherD["DaemonDriveWatcher: D:\\"]
        WatcherE["DaemonDriveWatcher: E:\\"]
        WatcherF["DaemonDriveWatcher: F:\\"]
    end

    subgraph Hardware ["Physical Optical Hardware"]
        Drive1["Internal SATA Drive 1 (/dev/sr0 or D:\\)"]
        Drive2["Internal SATA Drive 2 (/dev/sr1 or E:\\)"]
        Drive3["USB External Drive 3 (/dev/sr2 or F:\\)"]
    end

    subgraph Workers ["Concurrent Extraction Workers"]
        Worker1["Worker 1 -> Films/Aliens (1986)/"]
        Worker2["Worker 2 -> Films/Predator (1987)/"]
        Worker3["ISO Worker 3 -> Films/The Matrix (1999)/The Matrix (1999).iso"]
    end

    Daemon --> Pool
    WatcherD <--> Drive1
    WatcherE <--> Drive2
    WatcherF <--> Drive3
    WatcherD --> Worker1
    WatcherE --> Worker2
    WatcherF --> Worker3
```

- **SATA Internal Arrays**: Multi-bay servers with 2 to 6 5.25" optical drives.
- **USB Multi-Drive Hubs**: Raspberry Pi or Mini PC connected to powered USB DVD/Blu-ray hubs.
- **Automated Disc Autoloaders**: Robotic disc loaders paired with `--no-eject` and external post-processing hooks (see [POST_PROCESSING_PIPELINE.md](POST_PROCESSING_PIPELINE.md)).

---

## 2. Launching Multi-Drive Pool Mode

### 2.1 Automatic Multi-Drive Discovery (`auto`)
When you launch daemon mode without `--drive-pool` and leave the positional `[INPUT]` at its default value (`auto`), `resolve_daemon_drives` (`src/daemon.rs`) calls `detect_dvd_drives()` and automatically adds **every detected optical drive** on the host to the pool:

```bash
# Automatically discover and monitor all attached optical drives
dvd-ripper --daemon
```

### 2.2 Explicit Drive List (`--drive-pool` / `--drives`)
To target a specific subset or ordering of drives, pass a comma-separated list via `--drive-pool` (or its CLI alias `--drives`):

```bash
# Windows (specifying drives D:, E:, and F:)
dvd-ripper --daemon --drive-pool "D:,E:,F:"

# Using the --drives alias on Linux / Unix
dvd-ripper --daemon --drives "/dev/sr0,/dev/sr1"

# Unattended multi-drive automated ripping with free-space guard
dvd-ripper --daemon --drive-pool "D:,E:" --auto-rip --min-free-gb 25
```

### 2.3 TOML Configuration (`dvd-ripper.toml`)
```toml
# Comma-separated list of optical drive paths
drive_pool = "D:,E:,F:"

# Enable unattended ripping across all drives
auto_rip = true

# Minimum free disk space guard across target storage (GB)
min_free_gb = 20
```

---

## 3. Concurrency & Collision Safety

When operating multiple optical drives concurrently, `dvd-ripper` enforces per-drive isolation:

1. **Independent Watcher Threads**: Each drive runs its own `DaemonDriveWatcher` loop (`spawn_drive_watcher`), ensuring slow disc spin-up or metadata lookups on one drive never stall another.
2. **Per-Drive Cancellation Tokens (`DrivePool::active_drives`)**: `DrivePool` (`src/application/drive_pool.rs`) maintains a thread-safe, poison-resilient map `active_drives: Arc<Mutex<HashMap<PathBuf, Arc<AtomicBool>>>>` alongside per-drive status entries (`statuses: Arc<Mutex<HashMap<String, DriveStatusInfo>>>`). Calling `POST /api/cancel?drive=E:\` triggers `DrivePool::cancel` on `E:\` alone, leaving `D:\` running uninterrupted. Calling `POST /api/cancel` without a `drive` parameter invokes `DrivePool::cancel_all_and_list` to stop every active drive.
3. **Collision-Safe Output Naming**: Enabling `--no-overwrite` appends numeric suffixes (`Title_1.mp4`, `Title_2.mp4`) if two discs target the same output filename simultaneously.
4. **Per-Drive Tray & Acoustic Control**: Eject (`POST /api/eject?drive=D:\`) and acoustic speed profiles (`POST /api/acoustic?profile=silent&drive=D:\`) target the specified drive handle independently.

---

## 4. REST API & Web Dashboard Monitoring

In multi-drive mode, inspect and control every drive programmatically via the REST API or visually in the embedded Web Dashboard (`http://localhost:8080/dashboard`).

### 4.1 Query Pool Status (`GET /api/pool/status` or `GET /api/drives/status`)
```bash
curl http://localhost:8080/api/pool/status
```

**JSON Response (`200 OK`)**:
```json
{
  "drives": [
    {
      "drive": "D:\\",
      "disc": "KILL_BILL_VOL1",
      "status": "Ripping",
      "current_title": "Kill Bill: Vol. 1",
      "progress": 74.2,
      "fps": "54.1",
      "speed": "8.4x",
      "has_selected_movie": true,
      "is_series": false,
      "year": 2003
    },
    {
      "drive": "E:\\",
      "disc": "KILL_BILL_VOL2",
      "status": "Completed",
      "current_title": "Kill Bill: Vol. 2",
      "progress": 100.0,
      "fps": "0",
      "speed": "0x",
      "has_selected_movie": true,
      "is_series": false,
      "year": 2004
    },
    {
      "drive": "F:\\",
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
  "count": 3
}
```

### 4.2 Per-Drive Remote Operations
- **Query a Single Drive's Status**:
  ```http
  GET /api/status?drive=D:\
  ```
- **Bind Metadata to Drive E:**:
  ```http
  POST /api/select?imdb_id=tt0378194&drive=E:\
  ```
- **Trigger Ripping on Drive E:** (append `&iso=true` for a 1:1 archival ISO dump):
  ```http
  POST /api/rip?drive=E:\
  ```
- **Cancel Ripping on Drive D:** (omit `drive` to cancel all active jobs):
  ```http
  POST /api/cancel?drive=D:\
  ```
- **Eject Tray on Drive F:**:
  ```http
  POST /api/eject?drive=F:\
  ```

---

## See Also
- [DAEMON_APPLIANCE_MODE.md](DAEMON_APPLIANCE_MODE.md) — Headless daemon lifecycle and auto-rip mode
- [API_REFERENCE.md](API_REFERENCE.md) — Complete REST endpoint and JSON schema reference
- [WEB_DASHBOARD_AND_REMOTE_CONTROL.md](WEB_DASHBOARD_AND_REMOTE_CONTROL.md) — Browser-based multi-drive dashboard
- [DOCKER_DEPLOYMENT.md](DOCKER_DEPLOYMENT.md) — Passing multiple `/dev/sr*` devices into Docker containers
- [BLURAY_AND_OPTICAL_FORMATS.md](BLURAY_AND_OPTICAL_FORMATS.md) — DVD-Video, Blu-ray (`BDMV`), and Audio CD support
