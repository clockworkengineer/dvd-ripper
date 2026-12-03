# Disc Rosetta Stone Registry Guide - `dvd-ripper`

`dvd-ripper` includes the **Disc Rosetta Stone Registry** ([`src/domain/ports/rosetta.rs`](../src/domain/ports/rosetta.rs) and [`src/infrastructure/metadata/rosetta_registry.rs`](../src/infrastructure/metadata/rosetta_registry.rs)), a deterministic optical disc signature and canonical metadata store mapping disc fingerprints to verified movie/TV metadata, authentic feature title indices, episode/chapter layouts, and forced subtitle tracks.

---

## 1. The Optical Disc Identification Problem

Physical DVD releases present recurring identification challenges:
1. **Generic Volume Labels**: Commercial discs frequently carry non-descriptive labels (`DVD_VIDEO`, `DISC_1`, `UNTITLED`).
2. **Decoy Playlist Traps (Lionsgate / Disney Obfuscation)**: Discs may include up to 99 titles with identical runtimes but scrambled chapter ordering.
3. **Multi-Episode TV Box Sets**: Discs rarely embed episode titles or season/episode numbers in their filesystems.

---

## 2. Deterministic 128-Bit Optical Fingerprinting

[`compute_optical_rosetta_hash`](../src/infrastructure/metadata/rosetta_registry.rs) computes a deterministic 32-character (128-bit) lowercase hex fingerprint from **two** byte slices (`pvd_data` and `ifo_header`):

```rust
pub fn compute_optical_rosetta_hash(pvd_data: &[u8], ifo_header: &[u8]) -> String
```

Under the hood, it delegates to [`fnv1a_128_interleaved_hex`](../src/infrastructure/storage/hash.rs):
- Chains `pvd_data` (e.g., ISO-9660 Sector 16 Primary Volume Descriptor bytes) followed by `ifo_header` (e.g., `VIDEO_TS.IFO` header bytes).
- Interleaves even-indexed bytes into 64-bit FNV-1a lane `h0` (initial seed `0x6a09e667f3bcc908`) and odd-indexed bytes into lane `h1` (initial seed `0xbb67ae8584caa73b`) using FNV-1a prime `0x100000001b3`.
- Formats the result as `"{:016x}{:016x}"` (32 hex characters).

---

## 3. Canonical Registry Schema & Seeded Reference Entries

### `RosettaDiscEntry` & `RosettaEpisodeEntry`
On disk, `LocalRosettaRegistry` persists a JSON map (`HashMap<String, RosettaDiscEntry>`) keyed by fingerprint string:

```json
{
  "matr1x1999dvd0001": {
    "fingerprint": "matr1x1999dvd0001",
    "canonical_title": "The Matrix",
    "release_year": 1999,
    "imdb_id": "tt0133093",
    "tmdb_id": 603,
    "is_tv_series": false,
    "season": null,
    "disc_number": null,
    "main_feature_title": 1,
    "episodes": [],
    "forced_subtitle_tracks": [1],
    "notes": "Master reference: Wachowskis original master"
  },
  "f1refly2002d1dvd0": {
    "fingerprint": "f1refly2002d1dvd0",
    "canonical_title": "Firefly",
    "release_year": 2002,
    "imdb_id": "tt0303461",
    "tmdb_id": 1437,
    "is_tv_series": true,
    "season": 1,
    "disc_number": 1,
    "main_feature_title": 1,
    "episodes": [
      {
        "title_number": 1,
        "start_chapter": null,
        "end_chapter": null,
        "season": 1,
        "episode": 1,
        "episode_title": "Serenity"
      },
      {
        "title_number": 2,
        "start_chapter": null,
        "end_chapter": null,
        "season": 1,
        "episode": 2,
        "episode_title": "The Train Job"
      },
      {
        "title_number": 3,
        "start_chapter": null,
        "end_chapter": null,
        "season": 1,
        "episode": 3,
        "episode_title": "Bushwhacked"
      }
    ],
    "forced_subtitle_tracks": [],
    "notes": "Episodes in broadcast/intended order"
  }
}
```

### Built-In Seeded Reference Discs
`LocalRosettaRegistry::new_in_memory()` and `LocalRosettaRegistry::with_storage(path)` always seed **3 built-in reference entries** before overlaying saved entries from disk:
1. `matr1x1999dvd0001` — *The Matrix* (1999), `main_feature_title: 1`, `forced_subtitle_tracks: [1]`.
2. `pulpf1ct1994dvd01` — *Pulp Fiction* (1994), `main_feature_title: 1`.
3. `f1refly2002d1dvd0` — *Firefly* (2002) Season 1 Disc 1, 3 pre-mapped `RosettaEpisodeEntry` records (`Serenity`, `The Train Job`, `Bushwhacked`).

---

## 4. Runtime Wiring vs. `DiskFingerprintCache`

- **Composition Root & Library API**: [`AppContainer`](../src/lib.rs) instantiates `rosetta_registry: Arc<dyn RosettaStoneRegistry>` backed by `LocalRosettaRegistry::with_storage(get_app_data_dir().join("rosetta_registry.json"))` and allows overriding it via `AppContainerBuilder::with_rosetta_registry(...)`. Library callers can query (`lookup`), insert/persist (`register`), and count (`entry_count`) entries directly through the `RosettaStoneRegistry` trait (also re-exported in `dvd_ripper::prelude`).
- **Active CLI / GUI / Daemon Disc Caching**: During standard CLI, Desktop GUI, and Daemon disc probing (`ProbeDiscUseCase`), live offline disc caching currently uses **`DiskFingerprintCache`** (`disc_cache.json` keyed by 64-bit FNV-1a `compute_disc_fingerprint` from `disc_analysis.rs`) rather than querying `rosetta_registry` automatically. For details on the active metadata waterfall and offline disc cache, see [`METADATA_AND_DISC_CACHING.md`](METADATA_AND_DISC_CACHING.md).

---

## 5. Persistence & Local Storage Paths

Resolved via [`get_app_data_dir()`](../src/infrastructure/storage/fs_util.rs):
- **Windows**: `%USERPROFILE%\.dvd-ripper\rosetta_registry.json`
- **Linux / macOS**: `~/.dvd-ripper/rosetta_registry.json`

Whenever `LocalRosettaRegistry::register` is called on a storage-backed registry, the full `HashMap<String, RosettaDiscEntry>` is written atomically via `save_json_file`.
