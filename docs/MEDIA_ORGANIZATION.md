# Media Organization & Output Directory Specification - `dvd-ripper`

> **Applies to**: `dvd-ripper` v0.4.0+  
> **Target Standard**: Plex Media Server, Jellyfin, Emby, & Kodi Compliance  

---

## 1. Overview

`dvd-ripper` organizes ripped optical media into standardized directory structures designed for direct compatibility with **Plex**, **Jellyfin**, **Emby**, and **Kodi**.

Media is separated into two root categories:
- **Feature Films / Movies**: `<out_dir>/<films_dir>/<Movie Title> (<Year>)/<Movie Title> (<Year>).<ext>`
- **Television Series**: `<out_dir>/<tv_dir>/<Show Name> (<Year>)/Season <SS>/<Show Name> - S<SS>E<EE> [- <Episode Title>].<ext>`

Both subfolder names (`films_dir` and `tv_dir`) default to `"Films"` and `"TV"` respectively and can be customized via CLI (`--films-dir`, `--tv-dir`), `config.toml`, or the Desktop GUI Settings tab.

---

## 2. Standard Directory Layouts

### 2.1 Feature Films (`<films_dir>`)

Each movie is placed in its own subfolder named with the sanitized title and 4-digit release year:

```text
<out_dir>/
└── <films_dir>/                                  # Default: "Films" (configurable: "Movies", "Cinema")
    └── <Movie Title> (<Year>)/
        ├── <Movie Title> (<Year>).mp4            # Video file (.mp4 / .mkv / .mpg / .iso)
        ├── <Movie Title> (<Year>).nfo            # Optional XML metadata sidecar (--nfo)
        ├── <Movie Title> (<Year>).eng.srt        # Optional OCR/external subtitle sidecar (.<ocr-lang>.srt)
        ├── <Movie Title> (<Year>).mp4.sha256     # Optional SHA-256 checksum sidecar (--checksum)
        ├── cover.jpg                             # Fetched poster artwork (when poster bytes are available)
        └── folder.jpg                            # Folder thumbnail copy of poster artwork
```

#### Real-World Example
```text
D:\Media\Films\Kill Bill Vol. 1 (2003)\Kill Bill Vol. 1 (2003).mp4
D:\Media\Films\Kill Bill Vol. 1 (2003)\Kill Bill Vol. 1 (2003).nfo
D:\Media\Films\Kill Bill Vol. 1 (2003)\Kill Bill Vol. 1 (2003).eng.srt
D:\Media\Films\Kill Bill Vol. 1 (2003)\Kill Bill Vol. 1 (2003).mp4.sha256
D:\Media\Films\Kill Bill Vol. 1 (2003)\cover.jpg
D:\Media\Films\Kill Bill Vol. 1 (2003)\folder.jpg
```

---

### 2.2 Television Series (`<tv_dir>`)

Multi-episode discs and TV box sets use a two-tier Show and Season hierarchy:

```text
<out_dir>/
└── <tv_dir>/                                               # Default: "TV" (configurable: "Series", "TV Shows")
    └── <Show Name> (<Year>)/
        └── Season <SS>/
            ├── <Show Name> - S<SS>E01 - Pilot.mp4          # Episode 1 (with TVMaze title when online)
            ├── <Show Name> - S<SS>E01 - Pilot.nfo          # Optional <video_stem>.nfo sidecar (--nfo)
            ├── <Show Name> - S<SS>E01 - Pilot.eng.srt      # Optional subtitle sidecar (.<ocr-lang>.srt)
            ├── <Show Name> - S<SS>E01 - Pilot.mp4.sha256   # Optional checksum sidecar (--checksum)
            ├── cover.jpg                                   # Poster artwork saved alongside output
            ├── folder.jpg                                  # Folder artwork copy
            ├── <Show Name> - S<SS>E02.mp4                  # Episode 2
            └── <Show Name> - S<SS>E03.mp4                  # Episode 3
```

---

## 3. Configurable Subfolder Names (`--films-dir` & `--tv-dir`)

### 3.1 CLI Options
```bash
# Saves films to C:\Media\Movies and TV series to C:\Media\Series
dvd-ripper --cli D:\ -d "C:\Media" --films-dir "Movies" --tv-dir "Series"
```

### 3.2 Configuration File (`~/.dvd-ripper/config.toml`)
```toml
out_dir = "C:\\Media"
films_dir = "Movies"
tv_dir = "Series"
```

### 3.3 Desktop GUI Configuration
In the **`⚙️ Settings`** tab under **`📁 Storage & Paths`**, configure **Films Subfolder Name** and **TV Subfolder Name**. Resolved paths update live in **`🎬 Rip Disc`**:
`Rips will be saved to: C:\Media\Movies (Movies) or C:\Media\Series (Series)`.

---

## 4. Intelligent Sibling Directory Resolution

To prevent nested duplicates such as `Films/Films/...` or `Movies/Series/...`, [`src/domain/naming.rs`](../src/domain/naming.rs) resolves sibling roots automatically:

| Configured `out_dir` | `films_dir` | `tv_dir` | Target | Resolved Output Path | Behavior / Rationale |
|---|---|---|---|---|---|
| `D:\Media` | `Films` | `TV` | Film | `D:\Media\Films\<Title> (<Year>)\...` | Base folder; appends `Films/` |
| `D:\Media` | `Films` | `TV` | TV | `D:\Media\TV\<Show> (<Year>)\Season SS\...` | Base folder; appends `TV/` |
| `D:\Media` | `Movies` | `Series` | Film | `D:\Media\Movies\<Title> (<Year>)\...` | Base folder; appends custom `Movies/` |
| `D:\Media` | `Movies` | `Series` | TV | `D:\Media\Series\<Show> (<Year>)\Season SS\...` | Base folder; appends custom `Series/` |
| `D:\Media\Films` | `Films` | `TV` | Film | `D:\Media\Films\<Title> (<Year>)\...` | Preserves existing `Films` folder |
| `D:\Media\Films` | `Films` | `TV` | TV | `D:\Media\TV\<Show> (<Year>)\Season SS\...` | **Routes to sibling `TV` folder** |
| `D:\Media\Movies` | `Movies` | `Series` | TV | `D:\Media\Series\<Show> (<Year>)\Season SS\...` | **Routes to sibling `Series` folder** |
| `D:\Media\TV` | `Films` | `TV` | Film | `D:\Media\Films\<Title> (<Year>)\...` | **Routes to sibling `Films` folder** |
| `D:\Media\Series` | `Movies` | `Series` | Film | `D:\Media\Movies\<Title> (<Year>)\...` | **Routes to sibling `Movies` folder** |
| `.` (or empty) | `Films` | `TV` | Film | `Films\<Title> (<Year>)\...` | Relative path inside current working directory |

---

## 5. Default OS Directory Locations

When no custom `out_dir` is configured in `config.toml`, the Desktop GUI selects a default user media directory:
- **Windows**: `%USERPROFILE%\Videos\DVD Rips`
- **Linux**: `$HOME/Videos/DVD Rips` (falling back to `$HOME/Movies/DVD Rips` if `Videos` is absent)
- **macOS**: `$HOME/Movies/DVD Rips`

In **`🎬 Rip Disc`**, you can select from **`Recent Folders ▾`**, pick a custom path via **`📂 Browse...`**, or open the current destination with **`↗ Open`**. To restore default paths and settings globally, use **`↺ Reset to Factory Defaults`** in **`⚙️ Settings`**.

---

## 6. Metadata, Artwork, Checksum & Subtitle Sidecars

### 6.1 XML Metadata Sidecars (`<video_stem>.nfo`)
When `--nfo` is enabled (or checked in Settings), [`src/infrastructure/storage/nfo_writer.rs`](../src/infrastructure/storage/nfo_writer.rs) writes `<video_stem>.nfo` alongside the output video file using `<movie>` for films or `<tvshow>` for TV series:

```xml
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<movie>
  <title>Kill Bill: Vol. 1</title>
  <year>2003</year>
  <plot>After awakening from a four-year coma, a former assassin wreaks vengeance...</plot>
  <rating>8.2</rating>
  <director>Quentin Tarantino</director>
  <tag>Action</tag>
  <tag>Crime</tag>
</movie>
```

Metadata is resolved through the multi-provider waterfall (**TMDB** when `TMDB_API_KEY` is set → **OMDb** → **IMDb Suggest**, plus **TVMaze** for TV episode titles). See [Metadata & Disc Caching](METADATA_AND_DISC_CACHING.md).

### 6.2 Cover Artwork (`cover.jpg` & `folder.jpg`)
When poster bytes are retrieved, [`ArtworkPostProcessor`](../src/infrastructure/post_processors/artwork.rs) writes both `cover.jpg` and `folder.jpg` into the parent directory of the output video file (without overwriting existing artwork).

### 6.3 External Subtitles (`.<ocr-lang>.srt`)
When `--sub-external-srt` or `--ocr` is enabled, [`src/infrastructure/ocr/srt.rs`](../src/infrastructure/ocr/srt.rs) writes `<video_stem>.<ocr-lang>.srt` (default: `.eng.srt`, matching `--ocr-lang eng`).

### 6.4 Integrity Checksums (`<file>.<ext>.sha256`)
When `--checksum` is enabled, [`ChecksumPostProcessor`](../src/infrastructure/post_processors/checksum.rs) computes a FIPS 180-4 SHA-256 digest and writes `<video_stem>.<ext>.sha256` (e.g., `Aliens (1986).mp4.sha256`). See [Post-Processing Pipeline](POST_PROCESSING_PIPELINE.md).

---

## 7. Automated Media Server Library Refresh Triggers

Upon rip completion, [`MediaServerNotifier`](../src/infrastructure/notifications/media_servers.rs) sends an HTTP `POST` (with up to 3 retry attempts) to any configured media server:

- **Plex**: `POST <plex_url>/library/sections/all/refresh?X-Plex-Token=<plex_token>`
- **Jellyfin**: `POST <jellyfin_url>/Items/Root/Refresh?api_key=<jellyfin_key>`
- **Emby**: `POST <emby_url>/Library/Refresh?api_key=<emby_key>`

```bash
dvd-ripper --cli D:\ --plex-url "http://192.168.1.100:32400" --plex-token "your_token"
dvd-ripper --cli D:\ --jellyfin-url "http://192.168.1.100:8096" --jellyfin-key "your_key"
dvd-ripper --cli D:\ --emby-url "http://192.168.1.100:8096" --emby-key "your_key"
```

For full sanitization rules and custom taxonomy specifications, see [Custom Media Taxonomy & Naming](CUSTOM_MEDIA_TAXONOMY_AND_NAMING.md), [Media Server Integration](MEDIA_SERVER_INTEGRATION.md), and the [Documentation Index](README.md).
