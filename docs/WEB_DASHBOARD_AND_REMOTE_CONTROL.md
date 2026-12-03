# Universal Embedded Web Dashboard & Remote Controller — `dvd-ripper`

`dvd-ripper` embeds a lightweight, self-contained HTML5/CSS3/JavaScript web dashboard (`EMBEDDED_DASHBOARD_HTML` in `src/api.rs`), enabling remote pool monitoring, live progress tracking, acoustic profile switching, candidate selection, rip triggering, cancellation, and tray ejection from any modern desktop or mobile browser on the local network.

---

## 1. Accessing the Dashboard

Start `dvd-ripper` in daemon mode (`--daemon`):

```bash
dvd-ripper --daemon --drive-pool "D:\,E:\"
```

Open a browser to:
- **`http://localhost:8080/`**, **`http://localhost:8080/index.html`**, or **`http://localhost:8080/dashboard`**
- From another device on your LAN: **`http://<SERVER_IP>:8080/dashboard`**
- Interactive API docs (RapiDoc): **`http://<SERVER_IP>:8080/docs`**

---

## 2. Dashboard Interface & Capabilities

The dashboard is organized into a top header bar and three stacked cards:

```text
┌─────────────────────────────────────────────────────────────────────────┐
│ 📀 DVD Ripper Embedded Appliance                              [ONLINE]  │
├─────────────────────────────────────────────────────────────────────────┤
│ Optical Drive Pool Status                        [🔄 Refresh History]   │
│ ┌─────────────────────────────────────────────────────────────────────┐ │
│ │ 💿 Optical Drive D:\                                   [ Ripping ]  │ │
│ │ Drive: D:\ | Disc: THE_MATRIX | Title: The Matrix | FPS: 45 | 2.4x  │ │
│ │ Progress                                                    64.2%   │ │
│ │ [====================>                                           ]  │ │
│ │ [▶ Start Rip]  [⏹ Cancel]  [⏏ Eject Tray]                           │ │
│ └─────────────────────────────────────────────────────────────────────┘ │
│ Drive Acoustic Profile: [🔇 Silent (4x)] [⚖️ Balanced (8x)] [🚀 Turbo]  │
├─────────────────────────────────────────────────────────────────────────┤
│ 🔍 IMDb Metadata Search & Candidate Selection                           │
│ [ Search title or show name (e.g. Kill Bill, Aliens)... ] [🔍 Search]   │
│   Kill Bill: Vol. 1 (2003)                                              │
│   IMDb ID: tt0266697 | Type: movie                  [Select for D:\]    │
├─────────────────────────────────────────────────────────────────────────┤
│ Ripping History                                                         │
│   The Matrix (Movie)                                         Completed  │
│   Films/The Matrix (1999)/The Matrix.mp4           2026-11-03 14:12:00  │
└─────────────────────────────────────────────────────────────────────────┘
```

### 2.1 Live Drive Pool Monitoring
- **Multi-Drive Awareness**: Renders an independent card for every drive returned in the `pool` array from `GET /api/status` (falling back to the primary drive object when `pool` is empty).
- **Hybrid Real-Time Updates**: Combines Server-Sent Events (`GET /api/events`, pushing primary-drive snapshots every 500 ms) with a 3-second `GET /api/status` polling timer (`setInterval(pollStatus, 3000)`) that keeps all multi-drive pool cards synchronized.
- **Encoding Telemetry**: Displays the drive path, detected disc volume label, selected title, percentage progress bar, and — when actively transcoding — live FPS and speed multiplier.

### 2.2 Live Remote Control Buttons
- **Per-Drive Card Controls**:
  - **`▶ Start Rip`**: Calls `POST /api/rip?drive=<DRIVE>`. Enabled only when a disc is present, a title has been selected (`has_selected_movie === true`), and the drive is not already ripping.
  - **`⏹ Cancel`**: Calls `POST /api/cancel?drive=<DRIVE>` (after browser confirmation) to cooperatively stop the active worker for that drive.
  - **`⏏ Eject Tray`**: Calls `POST /api/eject?drive=<DRIVE>` (after browser confirmation) to eject the tray and reset the drive to `"Idle"`.
- **Pool-Level Acoustic Profile Controls**:
  - Displayed once at the bottom of the **Optical Drive Pool Status** card:
    - `🔇 Silent (4x)` → `POST /api/acoustic?profile=silent`
    - `⚖️ Balanced (8x)` → `POST /api/acoustic?profile=balanced`
    - `🚀 Turbo (16x)` → `POST /api/acoustic?profile=turbo`
  - From the dashboard UI, these pool-level buttons invoke `setAcoustic(profile)` without a specific `drive` parameter (applying to the server's default drive). To target an individual drive in a multi-drive pool, call `POST /api/acoustic?profile=<PROFILE>&drive=<DRIVE>` via the REST API.

### 2.3 Interactive Title Search & Candidate Selection
When an ambiguous volume label (e.g. `DVD_VIDEO`) is detected in controlled workflow mode:
1. Enter a movie or TV show title in the search bar and press **Enter** or click **🔍 Search IMDb** (`GET /api/search?q=...`).
2. Review the **text-only** candidate rows showing **title**, **release year**, **IMDb ID**, and **type** (`type_field` — movie or series; poster images are not rendered in the embedded web UI).
3. Click **Select** (single-drive mode) or **Select for `<Drive>`** (multi-drive pool mode) to call `POST /api/select` and unlock the **▶ Start Rip** button for that drive.

### 2.4 Ripping History Feed
Loads recent entries from `GET /api/history` on initial page load and whenever **🔄 Refresh History** is clicked, displaying each record's `title`, `media_type`, `output_path`, `status` (green for `Success`/`Completed`, red otherwise), and `timestamp`.

---

## 3. Real-Time Telemetry: Hybrid SSE + 3-Second Polling

The embedded dashboard script uses **both** `EventSource` and `setInterval` together:

```javascript
fetchHistory();
if (!!window.EventSource) {
    const evtSource = new EventSource('/api/events');
    evtSource.onmessage = function(e) {
        try {
            const data = JSON.parse(e.data);
            if (data && data.status) {
                renderStatusData(data);
            }
        } catch(err) {}
    };
}
setInterval(pollStatus, 3000);
pollStatus();
```

- **`EventSource('/api/events')`**: Delivers low-latency 500 ms status updates (10 snapshots per stream, after which the browser automatically reconnects) for the primary appliance status.
- **`setInterval(pollStatus, 3000)`**: Polls `GET /api/status` every 3 seconds so multi-drive `pool` arrays stay up to date across all drive cards and the UI remains functional even in browsers or proxies where SSE is disabled.

---

## 4. Responsive Layout & Offline Operation

- **Flexbox Layout**: Built with CSS **Flexbox** (`display: flex`, `flex-wrap: wrap`, `justify-content: space-between`) inside a centered `max-width: 900px` container so cards, search controls, and button bars adapt cleanly across phones, tablets, and desktop browsers.
- **Dark Mode Palette**: High-contrast dark slate theme (`#0f172a` background, `#1e293b` cards, `#38bdf8` accent) tailored for low-light media closets and living rooms.
- **Zero Runtime Dependencies**: The dashboard at `/` and `/dashboard` is 100% self-contained inline HTML, CSS, and vanilla JavaScript with zero external CDN scripts or CSS frameworks — it loads instantaneously on air-gapped LANs. *(Note: the separate `/docs` RapiDoc page loads `rapidoc-min.js` from unpkg.)*

---

## See Also
- [API_REFERENCE.md](API_REFERENCE.md) — Full REST endpoint and SSE specification
- [DAEMON_APPLIANCE_MODE.md](DAEMON_APPLIANCE_MODE.md) — Headless daemon setup and workflows
- [MULTI_DRIVE_POOL.md](MULTI_DRIVE_POOL.md) — Multi-drive pool configuration
- [TELEMETRY_AND_EVENT_STREAMS.md](TELEMETRY_AND_EVENT_STREAMS.md) — Internal event pipeline, SSE, Prometheus, and notifications
- [DOCKER_DEPLOYMENT.md](DOCKER_DEPLOYMENT.md) — Exposing port `8080` from Docker containers
