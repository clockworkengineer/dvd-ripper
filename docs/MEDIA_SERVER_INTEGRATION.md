# Media Server Integration & Metadata Standards

`dvd-ripper` integrates natively with **Plex**, **Jellyfin**, **Emby**, and **Kodi** through automatic HTTP library refresh triggers, XML `.nfo` metadata sidecar generation, and local cover artwork saving.

---

## 1. Automatic Library Refresh Triggers

When configured, `dvd-ripper` triggers HTTP **`POST`** library refresh requests immediately after a rip completes (via `MediaServerScanPostProcessor` in the 8-stage [Post-Processing Pipeline](POST_PROCESSING_PIPELINE.md), or via `MediaServerNotifier` in `src/infrastructure/notifications/media_servers.rs`). Every target URL is validated with `validate_safe_http_url` and retried up to **3 times** with linear backoff (`300 ms`, `600 ms`, `900 ms`).

### 1.1 Plex Media Server Integration
Configure your Plex base URL and `X-Plex-Token`:

- **Via CLI Flags**:
  ```bash
  dvd-ripper D:\ --search "Aliens" --plex-url "http://192.168.1.100:32400" --plex-token "YOUR_PLEX_TOKEN"
  ```
- **Via Configuration File (`dvd-ripper.toml`)**:
  ```toml
  plex_url = "http://192.168.1.100:32400"
  plex_token = "YOUR_PLEX_TOKEN"
  ```

Upon rip completion, `dvd-ripper` sends (up to 3 attempts):
```http
POST http://192.168.1.100:32400/library/sections/all/refresh?X-Plex-Token=YOUR_PLEX_TOKEN
```

---

### 1.2 Jellyfin Media Server Integration
Configure your Jellyfin base URL and API key:

- **Via CLI Flags**:
  ```bash
  dvd-ripper D:\ --search "Aliens" --jellyfin-url "http://192.168.1.100:8096" --jellyfin-key "YOUR_JELLYFIN_API_KEY"
  ```
- **Via Configuration File (`dvd-ripper.toml`)**:
  ```toml
  jellyfin_url = "http://192.168.1.100:8096"
  jellyfin_key = "YOUR_JELLYFIN_API_KEY"
  ```

Upon rip completion, `dvd-ripper` sends (up to 3 attempts):
```http
POST http://192.168.1.100:8096/Items/Root/Refresh?api_key=YOUR_JELLYFIN_API_KEY
```

---

### 1.3 Emby Media Server Integration
Configure your Emby base URL and API key:

- **Via CLI Flags**:
  ```bash
  dvd-ripper D:\ --search "Aliens" --emby-url "http://192.168.1.100:8096" --emby-key "YOUR_EMBY_API_KEY"
  ```
- **Via Configuration File (`dvd-ripper.toml`)**:
  ```toml
  emby_url = "http://192.168.1.100:8096"
  emby_key = "YOUR_EMBY_API_KEY"
  ```

Upon rip completion, `dvd-ripper` sends (up to 3 attempts):
```http
POST http://192.168.1.100:8096/Library/Refresh?api_key=YOUR_EMBY_API_KEY
```

---

## 2. NFO Metadata Sidecar File Generation (`.nfo`)

NFO sidecars are written by `src/infrastructure/storage/nfo_writer.rs` alongside the output video file using the same filename stem (e.g. `Films/Aliens (1986)/Aliens (1986).nfo`). All text values are XML-escaped via `quick_xml_escape`.

Enable NFO generation from the CLI with `--nfo`, and optionally attach comma-separated custom tags via `--tags "Sci-Fi, Classic"` (or `tags = "Sci-Fi, Classic"` in `dvd-ripper.toml`).

> [!NOTE]
> **`--nfo` is a CLI flag** (there is no `nfo` key in `AppConfig` / `dvd-ripper.toml`). In addition, `dvd-ripper` has two distinct NFO generation paths:
> 1. **`NfoPostProcessor`** (`src/infrastructure/post_processors/nfo.rs`, invoked when `--nfo` is passed through CLI/GUI/Daemon): calls `generate_nfo_file_detailed` with `title`, `year`, `media_type`, and `--tags` (`plot`, `rating`, and `director` are omitted).
> 2. **`RipLifecycleExecutor`** (`src/application/lifecycle.rs`, invoked when a use case such as `RipSingleTitleUseCase` or `RipTvBatchUseCase` receives a populated `FilmMetadata` struct): calls `generate_nfo_file`, which writes `title`, `year`, `plot`, `rating`, `director`, and comma-separated `genre` entries as `<tag>` elements.

### 2.1 Minimal NFO Output (`NfoPostProcessor` via `--nfo --tags "Sci-Fi, Action"`)
```xml
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<movie>
  <title>Aliens</title>
  <year>1986</year>
  <tag>Sci-Fi</tag>
  <tag>Action</tag>
</movie>
```

### 2.2 Full Metadata NFO Output (`RipLifecycleExecutor` / `generate_nfo_file`)
```xml
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<movie>
  <title>Aliens</title>
  <year>1986</year>
  <plot>Fifty-seven years after surviving the apocalyptic attack on Nostromo, Ellen Ripley is rescued by a deep-space recovery team...</plot>
  <rating>8.4</rating>
  <director>James Cameron</director>
  <tag>Action</tag>
  <tag>Adventure</tag>
  <tag>Sci-Fi</tag>
</movie>
```

*(When `media_type` contains `"tv"` — such as TV series rips — the root XML element switches from `<movie>` to `<tvshow>`. Absent optional fields are omitted rather than emitted empty.)*

---

## 3. Folder & Cover Artwork Standards

When metadata resolution retrieves poster image bytes (see [METADATA_AND_DISC_CACHING.md](METADATA_AND_DISC_CACHING.md)), `ArtworkPostProcessor` (`src/infrastructure/post_processors/artwork.rs`) writes two standard artwork files in the same directory as the output video (skipping any file that already exists):

- `cover.jpg`: Standard poster artwork recognized by Plex, Jellyfin, Emby, and Kodi.
- `folder.jpg`: Directory thumbnail used by Windows Explorer and network SMB shares.

---

## See Also
- [POST_PROCESSING_PIPELINE.md](POST_PROCESSING_PIPELINE.md) — Full 8-stage post-processing pipeline (`ArtworkPostProcessor`, `NfoPostProcessor`, `MediaServerScanPostProcessor`, checksums, script hooks)
- [METADATA_AND_DISC_CACHING.md](METADATA_AND_DISC_CACHING.md) — TMDB / OMDb / IMDb Suggest / TVMaze lookup waterfall and offline disc cache
- [NOTIFICATIONS_AND_SMART_HOME.md](NOTIFICATIONS_AND_SMART_HOME.md) — Webhooks and MQTT 3.1.1 / Home Assistant alerts
- [MEDIA_ORGANIZATION.md](MEDIA_ORGANIZATION.md) — Directory taxonomy, filename sanitization, and subtitle sidecar conventions
- [BLURAY_AND_OPTICAL_FORMATS.md](BLURAY_AND_OPTICAL_FORMATS.md) — Blu-ray (`BDMV`), DVD-Video, and Audio CD output layouts
