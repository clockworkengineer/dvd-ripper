# Custom Media Taxonomy & Library Naming Guide - `dvd-ripper`

> **Applies to**: `dvd-ripper` v0.4.0+  
> **Standard Compliance**: Plex Media Server, Jellyfin, Emby, & Kodi Standards  

---

## 1. Overview

`dvd-ripper` separates pure domain naming rules ([`src/domain/naming.rs`](../src/domain/naming.rs) and [`src/domain/value_objects/sanitized_name.rs`](../src/domain/value_objects/sanitized_name.rs)) from filesystem containment and collision handling ([`src/infrastructure/storage/output_paths.rs`](../src/infrastructure/storage/output_paths.rs)).

Media is categorized into two top-level collections:
- **Feature Films / Movies**: `<out_dir>/<films_dir>/<Movie Title> (<Year>)/<Movie Title> (<Year>).<ext>`
- **Television Series**: `<out_dir>/<tv_dir>/<Show Name> (<Year>)/Season <SS>/<Show Name> - S<SS>E<EE> [- <Episode Title>].<ext>`

Both subfolder names (`films_dir` and `tv_dir`) default to `"Films"` and `"TV"`, and can be customized to any directory name (such as `"Movies"`, `"Cinema"`, `"Series"`, or `"TV Shows"`).

---

## 2. Configuration & Priority Cascade

```mermaid
graph TD
    CLI["1. CLI Flags (--films-dir, --tv-dir)<br/>Highest Priority"]
    CONFIG["2. Persistent TOML Config (config.toml: films_dir, tv_dir)<br/>Medium Priority"]
    DEFAULTS["3. Built-in Standards ('Films', 'TV')<br/>Fallback Defaults"]

    CLI -->|Overrides| CONFIG
    CONFIG -->|Overrides| DEFAULTS
```

### 2.1 CLI Flags
```bash
# Custom subfolders: 'Movies' for films and 'Series' for TV shows
dvd-ripper --cli D:\ -d "C:\Media" --films-dir "Movies" --tv-dir "Series"
```

### 2.2 Configuration File (`~/.dvd-ripper/config.toml` or `./dvd-ripper.toml`)
```toml
out_dir = "C:\\Media"
films_dir = "Movies"
tv_dir = "Series"
```

### 2.3 Desktop GUI
In **`⚙️ Settings`** under **`📁 Storage & Paths`**, set **Films Subfolder Name** and **TV Subfolder Name**. Changes persist automatically to `config.toml` and preview live in **`🎬 Rip Disc`**.

---

## 3. Intelligent Sibling Directory Resolution

To prevent duplicate or cross-nested folders (such as `Movies/Movies/...` or `Movies/Series/...`), [`resolve_films_root_with_tv` and `resolve_tv_root_with_films`](../src/domain/naming.rs) apply bi-directional sibling resolution:

```mermaid
flowchart TD
    InputPath["Configured Destination (out_dir)"]
    CheckFilms{"Terminates in films_dir?<br/>(case-insensitive)"}
    CheckTV{"Terminates in tv_dir or 'tv shows'?"}
    KeepPath["Retain path as-is<br/>(Avoid duplicate nesting)"]
    ResolveSibling["Parent sibling: parent.join(target_dir)<br/>(Intelligent Sibling Resolution)"]
    AppendDir["Append target_dir: path.join(target_dir)"]

    InputPath --> CheckFilms
    CheckFilms -->|Yes| KeepPath
    CheckFilms -->|No| CheckTV
    CheckTV -->|Yes| ResolveSibling
    CheckTV -->|No| AppendDir
```

### Resolution Matrix

| Configured `out_dir` | `films_dir` | `tv_dir` | Ripping Mode | Resolved Output Directory | Behavior Rationale |
|---|---|---|---|---|---|
| `C:\Media` | `Films` | `TV` | Movie | `C:\Media\Films\<Title> (<Year>)\...` | Base folder; appends `Films/` |
| `C:\Media` | `Films` | `TV` | TV Series | `C:\Media\TV\<Show> (<Year>)\Season SS\...` | Base folder; appends `TV/` |
| `C:\Media` | `Movies` | `Series` | Movie | `C:\Media\Movies\<Title> (<Year>)\...` | Base folder; appends custom `Movies/` |
| `C:\Media` | `Movies` | `Series` | TV Series | `C:\Media\Series\<Show> (<Year>)\Season SS\...` | Base folder; appends custom `Series/` |
| `C:\Media\Movies` | `Movies` | `Series` | Movie | `C:\Media\Movies\<Title> (<Year>)\...` | Preserves folder; avoids `Movies/Movies/` |
| `C:\Media\Movies` | `Movies` | `Series` | TV Series | `C:\Media\Series\<Show> (<Year>)\Season SS\...` | **Routes to sibling `Series/` folder** |
| `C:\Media\Series` | `Movies` | `Series` | TV Series | `C:\Media\Series\<Show> (<Year>)\Season SS\...` | Preserves folder; avoids `Series/Series/` |
| `C:\Media\Series` | `Movies` | `Series` | Movie | `C:\Media\Movies\<Title> (<Year>)\...` | **Routes to sibling `Movies/` folder** |
| `.` (or empty) | `Films` | `TV` | Movie | `Films\<Title> (<Year>)\...` | Local relative directory fallback |

---

## 4. Feature Film Taxonomy Specifications

### 4.1 Folder and Sidecar Layout
```text
<out_dir>/<films_dir>/
└── <Sanitized Title> (<Release Year>)/
    ├── <Sanitized Title> (<Release Year>).<ext>         # Primary video stream (.mp4 / .mkv / .mpg / .iso)
    ├── <Sanitized Title> (<Release Year>).nfo           # Optional XML metadata sidecar (--nfo)
    ├── <Sanitized Title> (<Release Year>).eng.srt       # Optional OCR/external subtitle sidecar (.<ocr-lang>.srt)
    ├── <Sanitized Title> (<Release Year>).<ext>.sha256  # Optional FIPS 180-4 SHA-256 checksum (--checksum)
    ├── cover.jpg                                        # Poster artwork (JPEG)
    └── folder.jpg                                       # Folder thumbnail copy (JPEG)
```

### 4.2 Sanitization & Path Containment Rules
The domain sanitizer (`sanitize_filename` / `SanitizedName` in [`src/domain/value_objects/sanitized_name.rs`](../src/domain/value_objects/sanitized_name.rs)) and infrastructure path resolver ([`src/infrastructure/storage/output_paths.rs`](../src/infrastructure/storage/output_paths.rs)) enforce:

1. **Colon & Illegal Character Replacement**: Replaces `:` with a space and OS-restricted characters (`\`, `/`, `*`, `?`, `"`, `<`, `>`, `|`) with `_`.
2. **Control Character Stripping**: Converts ASCII/Unicode control characters (`c.is_control()`) into spaces.
3. **Whitespace Normalization**: Splits on whitespace and joins with single spaces, trimming leading/trailing spaces and collapsing runs of multiple spaces.
4. **Release Year Validation**: Appends `(<Year>)` only when `year >= 1888` and the year tag is not already present in the stem (`format_media_stem`).
5. **Collision Handling & Traversal Containment**: When `--no-overwrite` is set, `ensure_absolute_parent_dir` appends `_1`, `_2`, ... before `ensure_path_contained` verifies the resolved target remains inside the configured library root.

---

## 5. Television Series Taxonomy Specifications

### 5.1 Episode Code Formatting
Episodes use canonical `S<SS>E<EE>` formatting (`format_episode_code` in [`src/domain/naming.rs`](../src/domain/naming.rs)):
- Season 1, Episode 5 → `S01E05`
- Zero-padded to at least 2 digits for seasons and episodes.

### 5.2 Multi-Episode Batch Structure
```text
<out_dir>/<tv_dir>/
└── <Show Name> (<Release Year>)/
    └── Season <SS>/
        ├── <Show Name> - S<SS>E01 - <Title>.mp4         # Episode 1 (with TVMaze title when online)
        ├── <Show Name> - S<SS>E01 - <Title>.nfo         # Optional <video_stem>.nfo sidecar (--nfo)
        ├── <Show Name> - S<SS>E01 - <Title>.eng.srt     # Optional subtitle sidecar (.<ocr-lang>.srt)
        ├── <Show Name> - S<SS>E01 - <Title>.mp4.sha256  # Optional SHA-256 checksum (--checksum)
        ├── cover.jpg                                    # Series poster artwork
        ├── folder.jpg                                   # Folder artwork copy
        ├── <Show Name> - S<SS>E02 - <Title>.mp4         # Episode 2
        └── <Show Name> - S<SS>E03 - <Title>.mp4         # Episode 3
```

### 5.3 TVMaze Automated Episode Title Resolution
When online, `dvd-ripper` queries the public TVMaze API ([`src/infrastructure/metadata/tvmaze.rs`](../src/infrastructure/metadata/tvmaze.rs)):
- Discovered track mapped to Season 1, Episode 1 + TVMaze title `"Pilot"` → `The Office - S01E01 - Pilot.mp4`.
- When offline or unmatched, falls back cleanly to `The Office - S01E01.mp4`.

---

## 6. Verification & Automated Unit Testing

The taxonomy and path containment rules are covered by unit tests in:
- [`src/domain/value_objects/sanitized_name.rs`](../src/domain/value_objects/sanitized_name.rs) (`test_sanitize_filename`, `test_sanitized_name_value_object`)
- [`src/domain/naming.rs`](../src/domain/naming.rs) (`test_domain_naming_conventions`, `test_domain_naming_films_root_handling`, `test_domain_naming_custom_folders`, `test_domain_naming_tv_episode_output_path`)
- [`src/infrastructure/storage/output_paths.rs`](../src/infrastructure/storage/output_paths.rs) (`test_resolve_movie_and_tv_output_paths_and_no_overwrite`)

See also [Media Organization](MEDIA_ORGANIZATION.md), [Security & Path Traversal](SECURITY_AND_PATH_TRAVERSAL.md), [Post-Processing Pipeline](POST_PROCESSING_PIPELINE.md), and [Metadata & Disc Caching](METADATA_AND_DISC_CACHING.md).
