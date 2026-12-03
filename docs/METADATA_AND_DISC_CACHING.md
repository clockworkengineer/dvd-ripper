# Metadata Resolution Waterfall & Offline Disc Fingerprint Caching

`dvd-ripper` automatically identifies inserted optical discs without manual typing by combining **deterministic disc fingerprinting**, a **two-tier cache** (in-memory session + persistent on-disk JSON), and a **multi-provider metadata resolution waterfall** (TMDB, OMDb, IMDb Suggest, and TVMaze).

---

## 1. End-to-End Resolution Architecture

`ProbeDiscUseCase::execute` ([`src/application/probe_disc.rs`](../src/application/probe_disc.rs)) orchestrates disc probing and metadata lookup across four tiers:

```mermaid
flowchart TD
    Drive["OpticalDrive.compute_fingerprint()"] --> L0{"Tier 0: SessionDiscCache\n(in-memory HashMap)"}
    L0 -- Hit --> ReturnCached["Return cached DiscProbeResult"]
    L0 -- Miss --> Probe["Read label, copy protection & titles"]
    Probe --> L1{"Tier 1: DiskFingerprintCache\n(disc_cache.json / legacy fingerprints.json)"}
    L1 -- Hit --> Rank["Rank best title & detect TV episodes"]
    L1 -- Miss --> Clean["Normalize volume label\n(strip season/disc, dr -> doctor, vol1 -> vol 1)"]
    Clean --> TMDB{"Tier 2a: TMDB Multi-Search\n(TMDB_API_KEY or built-in key)"}
    TMDB -- Hit --> SaveCache["Save to DiscFingerprintRepository"]
    TMDB -- Miss --> OMDb{"Tier 2b: OMDb API\n(?t= exact -> ?s= search -> ?i= detail)"}
    OMDb -- Hit --> SaveCache
    OMDb -- Miss --> Suggest{"Tier 2c: IMDb Suggest JSONP\n(sg.media-imdb.com/suggests/...)"}
    Suggest -- Hit --> SaveCache
    Suggest -- Miss --> Rank
    SaveCache --> Rank
    Rank --> StoreL0["Store in SessionDiscCache"]
```

---

## 2. Deterministic Disc Fingerprinting

Implemented in `compute_disc_fingerprint` ([`src/infrastructure/optical/disc_analysis.rs`](../src/infrastructure/optical/disc_analysis.rs)) using the centralized 64-bit FNV-1a hasher (`fnv1a_64` in [`src/infrastructure/storage/hash.rs`](../src/infrastructure/storage/hash.rs)):

1. **Primary Volume Descriptor (Sector 16)**: Attempts to open the raw device or ISO image, seek to byte offset `0x8000`, and read `2048` bytes.
2. **Sorted `VIDEO_TS` IFO Sizes**: Scans `VIDEO_TS/` (or `video_ts/`), collects all `*.ifo` files sorted lexicographically, and appends each file's byte length (`u64::to_le_bytes`).
3. **Volume Label Fallback**: If neither Sector 16 nor `.IFO` files yielded bytes, hashes the cleaned volume label string (or `"UNKNOWN"` if unreadable).
4. **Format**: Emits a 16-digit lowercase hex identifier prefixed with `disc_`, e.g. `disc_9f4b2a10c8e71234`.

### `UNKNOWN_DISC_SENTINEL` Protection

If a drive is empty or unreadable and falls back to hashing `"UNKNOWN"`, `compute_disc_fingerprint` yields **`disc_08c643c98b44bb79`**. `DiskFingerprintCache` defines this exact hash as `UNKNOWN_DISC_SENTINEL` and refuses to look up or persist either `""` or `UNKNOWN_DISC_SENTINEL`, preventing empty/unidentified drives from poisoning the cache.

---

## 3. Two-Tier Disc Caching

### Tier 0: `SessionDiscCache` (In-Memory)

Defined in [`src/application/probe_disc.rs`](../src/application/probe_disc.rs):

- Thread-safe wrapper around `Arc<Mutex<HashMap<String, DiscProbeResult>>>` (using panic-recovering `MutexExt::lock_recovered`).
- Short-circuits repeated `ProbeDiscUseCase::execute` calls for the same disc fingerprint during a single GUI or daemon session, avoiding redundant optical I/O and HTTP requests.
- Exposes `.get(fingerprint)`, `.insert(fingerprint, result)`, and `.clear()`.

### Tier 1: `DiskFingerprintCache` (Persistent `disc_cache.json`)

Defined in [`src/infrastructure/metadata/cache.rs`](../src/infrastructure/metadata/cache.rs) and implementing `DiscFingerprintRepository`:

- **Storage path**: Resolved via `get_app_file_path("disc_cache.json")` (typically `~/.dvd-ripper/disc_cache.json` on Linux/macOS or `%USERPROFILE%\.dvd-ripper\disc_cache.json` on Windows, or `./disc_cache.json` if present locally).
- **Schema (`CachedDiscEntry`)**:

```json
{
  "disc_1a2b3c4d5e6f7890": {
    "fingerprint": "disc_1a2b3c4d5e6f7890",
    "volume_label": "ALIENS_SE",
    "metadata": {
      "title": "Aliens",
      "year": 1986,
      "runtime_secs": 8220.0,
      "poster_url": "https://image.tmdb.org/t/p/w500/...",
      "plot": "...",
      "genre": "Action, Sci-Fi",
      "director": "James Cameron",
      "actors": "Sigourney Weaver, Michael Biehn",
      "rating": "8.4",
      "is_series": false,
      "total_seasons": null
    },
    "title_number": 1,
    "is_tv": false,
    "season": null,
    "cached_at": "2026-12-03T21:40:00+00:00"
  }
}
```

- **One-Way Legacy Migration**: When `lookup_entry` misses in `disc_cache.json`, it checks `fingerprints.json` (`HashMap<String, FilmMetadata>`) for legacy entries and transparently wraps any match into a `CachedDiscEntry`.
- **Listing & REST Inspection**: `DiskFingerprintCache::list_all_entries()` returns all cached records sorted newest-first by `cached_at`. In daemon mode, `GET /api/disc-cache` exposes this list directly (see [API Reference](API_REFERENCE.md)).

---

## 4. Online Metadata Resolution Waterfall

Implemented in [`src/infrastructure/metadata/omdb.rs`](../src/infrastructure/metadata/omdb.rs) (`OmdbMetadataProvider` implementing `MetadataProvider`).

### Query Cleaning & Candidate Expansion

Before making HTTP requests, `lookup_film_details_with_key` generates an ordered list of search candidates:

1. If the query starts with `"disc_"`, checks `DiskFingerprintCache` first.
2. Runs `parse_season_disc_from_label(query)` to strip season/disc noise (e.g., `S01D02`, `DISC_1`) and extracts `clean_title`.
3. Applies `normalize_search_title`:
   - Leading `"dr "` or `"dr. "` → `"doctor "`
   - `"vol1"`..`"vol4"` → `"vol 1"`..`"vol 4"`
4. Generates a root candidate by truncating before `" vol "` (e.g., `"kill bill vol 1"` → `"kill bill"`).
5. Replaces underscores and hyphens with spaces and appends the cleaned raw label as a fallback candidate.

> Users can also pre-transform raw disc volume labels with `--label-regex-replace "PATTERN:REPLACEMENT"` (TOML key `label_regex_replace`).

### Provider Priority Order

For each generated candidate (and finally the raw query), `lookup_film_details_with_key` tries providers in order:

| Priority | Provider | Endpoint | Auth / Key | Fields Populated |
| :-: | :--- | :--- | :--- | :--- |
| **1** | **TMDB Multi-Search** (`lookup_tmdb_details`) | `https://api.themoviedb.org/3/search/multi` | `TMDB_API_KEY` env var (falls back to built-in key) | `title`, `year`, `plot`, `rating` (`vote_average`), `is_series` (`media_type == "tv"`), `poster_url` + downloaded `w500` `poster_bytes` |
| **2** | **OMDb API** (`lookup_omdb_details_with_key`) | `https://www.omdbapi.com/?t=<q>` then `?s=<q>` → `?i=<imdb_id>` | Custom `api_key` or built-in default `"trilogy"` | `title`, `year`, `runtime_secs` (`"137 min"` → `8220.0`), `plot`, `genre`, `director`, `actors`, `rating`, `is_series`, `total_seasons`, `poster_url` + downloaded `poster_bytes` |
| **3** | **IMDb Suggest JSONP** (last-resort fallback) | `https://sg.media-imdb.com/suggests/<first_char>/<cleaned>.json` | None | `title`, `year` (prefers `q == "feature"`, else first entry) |

### Interactive Search & Direct IMDb ID Selection

- **Search candidates (`--search`, `GET /api/search`)**: `OmdbMetadataProvider::search` calls `fetch_search_candidates_with_key` (`https://www.omdbapi.com/?s=...`) and returns deduplicated `Vec<SearchCandidate>` (`title`, `year`, `imdb_id`, `type_field`, `poster_url`).
- **Direct IMDb ID (`--imdb-id`)**: Validated via `normalize_imdb_id` (requires `"tt"` prefix followed by at least 7 ASCII digits, total length `>= 9`) and resolved via `lookup_omdb_by_id_with_key`.
- **Utility parsers**: `parse_runtime_minutes("137 min")`, `parse_iso_duration("PT2H17M")`, and `parse_year_from_str("1986–")` handle diverse API formats safely.

```bash
# Search candidates interactively and pick result #1
dvd-ripper --cli D:\ --search "Aliens" --select-index 1

# Bypass search completely with a verified IMDb ID
dvd-ripper --cli D:\ --imdb-id tt0090605 --mkv --nfo

# Provide your own TMDB API key via environment variable
TMDB_API_KEY="your_tmdb_v3_key" dvd-ripper --cli /dev/sr0 --auto-rip
```

---

## 5. TV Series Episode Title Lookup (TVMaze & TMDB)

### TVMaze (`TvmazeMetadataProvider`)

Implemented in [`src/infrastructure/metadata/tvmaze.rs`](../src/infrastructure/metadata/tvmaze.rs) and wired into `AppContainer::tv_metadata_provider` ([`src/lib.rs`](../src/lib.rs)):

- Calls the public, **API-key-free** endpoint:
  ```text
  https://api.tvmaze.com/singlesearch/shows?q=<show_name>&embed=episodes
  ```
- Parses `_embedded.episodes` (`TvMazeEpisode`: `id`, `name`, `season`, `number`, `runtime`, `summary`) into domain `TvEpisodeMetadata` records (`TvSeriesMetadataProvider::fetch_episodes`).
- Provides `find_episode_title(&episodes, season, episode_num)` to match exact season/episode names during TV batch ripping (`RipTvBatchUseCase`).
- Gracefully returns an empty `Vec` on blank queries or non-2xx HTTP responses so offline TV ripping still succeeds with `S01E01` numbering.

### TMDB Episode Title Helper

`fetch_tv_episode_title(show_name, season, episode_num)` in [`src/infrastructure/metadata/omdb.rs`](../src/infrastructure/metadata/omdb.rs) queries TMDB `GET /3/search/tv` followed by `GET /3/tv/{show_id}/season/{season}/episode/{episode_num}` and formats the result via `format_episode_name_with_title`.

---

## 6. Customizing Strategies in Rust (`ProbeDiscUseCase`)

`ProbeDiscUseCase` supports dependency injection for every resolution stage:

```rust
use std::sync::Arc;
use dvd_ripper::application::probe_disc::{ProbeDiscUseCase, SessionDiscCache};
use dvd_ripper::infrastructure::metadata::{DiskFingerprintCache, OmdbMetadataProvider};
use dvd_ripper::infrastructure::optical::PhysicalOpticalDrive;

let session_cache = SessionDiscCache::new();
let probe_uc = ProbeDiscUseCase::with_cache(
    Some(Arc::new(OmdbMetadataProvider::new(None))),
    session_cache,
)
.with_fingerprint_repo(Arc::new(DiskFingerprintCache::new()));

let drive = PhysicalOpticalDrive::new("/dev/sr0", "ffmpeg");
let result = probe_uc.execute(&drive)?;
println!(
    "Fingerprint: {}, Primary Title: #{}",
    result.disc_info.fingerprint, result.primary_title_num
);
```

---

## Related Documentation

- [Disc Rosetta Stone Registry](DISC_ROSETTA_STONE_REGISTRY.md)
- [TV Box Set Guide](TV_BOXSET_GUIDE.md)
- [Media Organization](MEDIA_ORGANIZATION.md)
- [API Reference](API_REFERENCE.md)
- [Documentation Index](README.md)
