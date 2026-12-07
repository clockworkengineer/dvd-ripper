# Universal Embedded Web Dashboard & Remote Controller — `dvd-ripper`

`dvd-ripper` embeds a lightweight, self-contained HTML5/CSS3/JavaScript web dashboard (`EMBEDDED_DASHBOARD_HTML` in [`src/api/dashboard.rs`](../src/api/dashboard.rs)), enabling remote pool monitoring, live progress tracking, acoustic profile switching, candidate selection, batch queue management, searchable history, rip triggering, cancellation, and tray ejection from any modern desktop or mobile browser.

---

## 1. Accessing the Dashboard

Start `dvd-ripper` in daemon mode (`--daemon`):

```bash
dvd-ripper --daemon --drive-pool "D:\,E:\"
```

Open a browser to:
- **`http://127.0.0.1:8080/`**, **`http://127.0.0.1:8080/index.html`**, or **`http://127.0.0.1:8080/dashboard`**
- From another device on your LAN (when bound with `--api-bind 0.0.0.0:8080 --api-key <KEY>`): **`http://<SERVER_IP>:8080/dashboard`**
- Self-contained OpenAPI 3.0 viewer: **`http://<SERVER_IP>:8080/docs`** (also linked directly from the dashboard header)

---

## 2. Dashboard Interface & Capabilities

The dashboard is organized into a top header bar (with live connection health badge, status badge, collapsible `❓ Quick Help`, and `📖 API Docs` link) and **four** stacked cards:

```text
┌───────────────────────────────────────────────────────────────────────────┐
│ 📀 DVD & Blu-ray Ripper Appliance  [LIVE (SSE)] [Idle] [❓ Help] [📖 Docs] │
├───────────────────────────────────────────────────────────────────────────┤
│ Optical Drive Pool Status        [🔄 Refresh Queue] [🔄 Refresh History]  │
│ ┌───────────────────────────────────────────────────────────────────────┐ │
│ │ 💿 Optical Drive D:\                                     [ Ripping ]  │ │
│ │ Drive: D:\ | Disc: THE_MATRIX | Title: The Matrix | FPS: 45 | 2.4x    │ │
│ │ Progress                                                      64.2%   │ │
│ │ [====================>                                             ]  │ │
│ │ [▶ Start Rip]  [⏹ Cancel]  [⏏ Eject Tray]                             │ │
│ └───────────────────────────────────────────────────────────────────────┘ │
│ Drive Acoustic Profile: [🔇 Silent (4x)] [*⚖️ Balanced (8x)*] [🚀 Turbo]  │
├───────────────────────────────────────────────────────────────────────────┤
│ 🔍 Match Title Online (OMDb / IMDb)                                       │
│ [ Search movie or TV show (press / to focus)... ]      [🔍 Match Title]   │
│   Kill Bill: Vol. 1 (2003)                                                │
│   IMDb ID: tt0266697 | Type: movie                    [Select for D:\]    │
├───────────────────────────────────────────────────────────────────────────┤
│ 📋 Batch Job Queue                                              1 queued  │
│   The Matrix (Movie • D:\)   Status: Queued                   [✖ Remove]  │
├───────────────────────────────────────────────────────────────────────────┤
│ 📜 Ripping History         [ Filter by title, status... ] [🗑 Clear]      │
│   The Matrix (Movie)                                           Completed  │
│   Films/The Matrix (1999)/The Matrix.mp4             2026-11-03 14:12:00  │
└───────────────────────────────────────────────────────────────────────────┘
```

### 2.1 Live Drive Pool Monitoring & Error Callouts
- **Connection Health Badge (`#connection-badge`)**: Displays `LIVE (SSE)` when Server-Sent Events are connected, `POLLING` when falling back to 3-second polling, and `OFFLINE — Reconnecting...` if the appliance host becomes unreachable.
- **Multi-Drive Awareness**: Renders an independent card for every drive returned in the `pool` array from `GET /api/status` (falling back to the primary drive object when `pool` is empty).
- **Plain-Language Error Callouts**: When a drive status indicates an error or failure, the card renders a high-contrast `.error-callout` box with diagnostic recovery guidance.
- **Encoding Telemetry**: Displays the drive path, detected disc volume label, selected title, percentage progress bar, and — when actively transcoding — live FPS and speed multiplier.

### 2.2 Live Remote Control, Non-Blocking Toasts & In-Page Modals
The dashboard uses **zero** blocking browser `alert()` or `confirm()` dialogs:
- **Non-Blocking Toast Stack (`showToast`)**: Corner notifications (`info`, `success`, `warning`, `error`) auto-dismiss after 5 seconds or on click.
- **In-Page Confirmation Modal (`openConfirmModal`)**: Destructive actions (**Cancel Rip**, **Eject Tray**, **Remove Queued Job**, **Clear History**) open a styled modal dismissible via `Esc`, Cancel button, or backdrop click.
- **Per-Drive Card Controls**:
  - **`▶ Start Rip`**: Calls `POST /api/rip?drive=<DRIVE>` with an inline `⏳ Starting...` loading state. Enabled only when a disc is present, a title has been selected (`has_selected_movie === true`), and the drive is not already ripping.
  - **`⏹ Cancel`**: Calls `POST /api/cancel?drive=<DRIVE>` after in-page modal confirmation.
  - **`⏏ Eject Tray`**: Calls `POST /api/eject?drive=<DRIVE>` after in-page modal confirmation.
- **Pool-Level Acoustic Profile Controls**:
  - Highlights the active profile button (`.btn-active`) across `🔇 Silent (4x)`, `⚖️ Balanced (8x)`, and `🚀 Turbo (16x)` (`POST /api/acoustic?profile=...`).

### 2.3 Interactive Title Search, Batch Job Queue & Searchable History
- **Match Title Online**: Press `/` anywhere to focus `#search-input`, press `Enter` or click **🔍 Match Title** (`GET /api/search?q=...`, showing `⏳ Searching...` while in flight), and click **Select** / **Select for `<Drive>`** (`POST /api/select`).
- **Batch Job Queue Card**: Loads queued jobs via `GET /api/queue/list`, displays live queue count, and supports removing jobs via `POST /api/queue/remove` behind the confirmation modal.
- **Ripping History Card**: Loads records from `GET /api/history`, provides live client-side filtering (`#history-filter` by title, status, or path), and includes **`🗑 Clear History`** (`POST /api/history/clear` with confirmation modal).

---

## 3. Real-Time Telemetry: Hybrid SSE + 3-Second Polling

The embedded dashboard combines `EventSource('/api/events')` (with `onopen`, `onerror`, and `onmessage` handlers updating the live connection health badge) with `setInterval(pollStatus, 3000)` (`GET /api/status`) so multi-drive `pool` arrays stay synchronized and the UI degrades cleanly if SSE disconnects or the server restarts.

---

## 4. Responsive Layout, Shortcuts & Air-Gapped Operation

- **Keyboard Shortcuts**: `/` focuses title search; `Esc` closes any open confirmation modal; `Enter` submits search.
- **Flexbox Dark Mode**: Responsive `max-width: 960px` dark slate layout (`#0f172a` background, `#1e293b` cards, `#38bdf8` accent) with XSS-safe `escapeHtml` rendering.
- **100% Air-Gapped / Zero External Dependencies**: Both `/dashboard` and `/docs` are completely self-contained with zero external CDN scripts or stylesheets.

---

## See Also
- [API_REFERENCE.md](API_REFERENCE.md) — Full REST endpoint and SSE specification
- [DAEMON_APPLIANCE_MODE.md](DAEMON_APPLIANCE_MODE.md) — Headless daemon setup and workflows
- [MULTI_DRIVE_POOL.md](MULTI_DRIVE_POOL.md) — Multi-drive pool configuration
- [TELEMETRY_AND_EVENT_STREAMS.md](TELEMETRY_AND_EVENT_STREAMS.md) — Internal event pipeline, SSE, Prometheus, and notifications
- [DOCKER_DEPLOYMENT.md](DOCKER_DEPLOYMENT.md) — Exposing port `8080` from Docker containers
