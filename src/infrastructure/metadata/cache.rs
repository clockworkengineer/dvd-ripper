//! On-disk disc fingerprint and media metadata cache for instant recognition.

use crate::domain::entities::media::FilmMetadata;
use crate::domain::ports::metadata::DiscFingerprintRepository;
use crate::domain::sync::MutexExt;
use crate::infrastructure::storage::fs_util::{
    ensure_parent_dir, get_app_file_path, load_json_file, load_json_file_strict, save_json_file,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Sentinel fingerprint hash for unknown/unreadable discs that must never be cached.
const UNKNOWN_DISC_SENTINEL: &str = "disc_08c643c98b44bb79";
/// Maximum number of disc fingerprint entries retained in `disc_cache.json`.
pub const MAX_FINGERPRINT_ENTRIES: usize = 10_000;

/// On-disk cache entry mapping a disc volume fingerprint to verified media metadata and ripping settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CachedDiscEntry {
    /// Deterministic disc volume fingerprint hash used as the cache key.
    pub fingerprint: String,
    /// Raw optical disc volume label observed when the entry was cached, if available.
    pub volume_label: Option<String>,
    /// Verified film or TV series metadata associated with this disc.
    pub metadata: FilmMetadata,
    /// Selected 1-based main title number for this disc, if known.
    pub title_number: Option<u32>,
    /// Whether this disc was identified as a TV series release.
    pub is_tv: bool,
    /// Season number associated with this disc when `is_tv` is `true`.
    pub season: Option<u32>,
    /// Timestamp recording when this cache entry was stored.
    pub cached_at: String,
}

/// On-disk cache mapping disc volume fingerprints to verified [`FilmMetadata`] records.
///
/// Supports injectable storage paths via [`DiskFingerprintCache::with_path`] for multi-instance
/// isolation and offline testing, with serialized read-modify-write locking.
#[derive(Debug, Default, Clone)]
pub struct DiskFingerprintCache {
    custom_path: Option<PathBuf>,
    io_lock: Arc<Mutex<()>>,
}

impl DiskFingerprintCache {
    /// Creates a cache instance using the default `~/.dvd-ripper/disc_cache.json` path.
    pub fn new() -> Self {
        Self {
            custom_path: None,
            io_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Creates an isolated cache instance backed by a caller-specified JSON file path.
    pub fn with_path(path: impl Into<PathBuf>) -> Self {
        Self {
            custom_path: Some(path.into()),
            io_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Resolves the absolute path to the persistent disc cache file (`disc_cache.json`).
    pub fn cache_file_path() -> PathBuf {
        let path = get_app_file_path("disc_cache.json");
        let _ = ensure_parent_dir(&path);
        path
    }

    fn effective_path(&self) -> PathBuf {
        if let Some(ref p) = self.custom_path {
            let _ = ensure_parent_dir(p);
            p.clone()
        } else {
            Self::cache_file_path()
        }
    }

    fn is_ignored_fingerprint(fp: &str) -> bool {
        fp.is_empty() || fp == UNKNOWN_DISC_SENTINEL
    }

    fn load_map_or_backup(path: &PathBuf) -> HashMap<String, CachedDiscEntry> {
        match load_json_file_strict::<HashMap<String, CachedDiscEntry>>(path) {
            Ok(Some(map)) => map,
            Ok(None) => HashMap::new(),
            Err(err) => {
                eprintln!("[DiscCache Warning] {}; backing up corrupt file.", err);
                let backup = path.with_extension("corrupt.json");
                let _ = std::fs::copy(path, &backup);
                HashMap::new()
            }
        }
    }

    /// Looks up verified [`FilmMetadata`] for a given disc fingerprint.
    pub fn lookup(&self, fingerprint: &str) -> Option<FilmMetadata> {
        self.lookup_entry(fingerprint).map(|e| e.metadata)
    }

    /// Looks up full [`CachedDiscEntry`] including title number and TV series settings.
    pub fn lookup_entry(&self, fingerprint: &str) -> Option<CachedDiscEntry> {
        if Self::is_ignored_fingerprint(fingerprint) {
            return None;
        }
        let _guard = self.io_lock.lock_recovered();
        let path = self.effective_path();
        if let Some(entry) = Self::load_map_or_backup(&path).get(fingerprint) {
            return Some(entry.clone());
        }

        // One-way legacy migration read from `fingerprints.json` only for default app path
        if self.custom_path.is_none() {
            let legacy_path = get_app_file_path("fingerprints.json");
            if let Some(legacy_map) = load_json_file::<HashMap<String, FilmMetadata>>(&legacy_path)
                && let Some(meta) = legacy_map.get(fingerprint)
            {
                return Some(CachedDiscEntry {
                    fingerprint: fingerprint.to_string(),
                    volume_label: None,
                    is_tv: meta.is_series,
                    metadata: meta.clone(),
                    title_number: None,
                    season: None,
                    cached_at: crate::domain::time::now_utc_rfc3339_str(),
                });
            }
        }

        None
    }

    /// Saves or updates film metadata for the specified disc fingerprint.
    pub fn save(&self, fingerprint: &str, metadata: &FilmMetadata) -> Result<()> {
        let entry = CachedDiscEntry {
            fingerprint: fingerprint.to_string(),
            volume_label: None,
            metadata: metadata.clone(),
            title_number: None,
            is_tv: metadata.is_series,
            season: None,
            cached_at: crate::domain::time::now_utc_rfc3339_str(),
        };
        self.save_entry(&entry)
    }

    /// Saves full [`CachedDiscEntry`] to the backing JSON cache file atomically.
    pub fn save_entry(&self, entry: &CachedDiscEntry) -> Result<()> {
        if Self::is_ignored_fingerprint(&entry.fingerprint) {
            return Ok(());
        }
        let _guard = self.io_lock.lock_recovered();
        let path = self.effective_path();
        let mut map = Self::load_map_or_backup(&path);
        if !map.contains_key(&entry.fingerprint)
            && map.len() >= MAX_FINGERPRINT_ENTRIES
            && let Some(oldest_key) = map
                .iter()
                .min_by(|a, b| a.1.cached_at.cmp(&b.1.cached_at))
                .map(|(k, _)| k.clone())
        {
            map.remove(&oldest_key);
        }
        map.insert(entry.fingerprint.clone(), entry.clone());
        save_json_file(&path, &map)
    }

    /// Lists all cached disc entries sorted by most recently updated first.
    pub fn list_all_entries(&self) -> Vec<CachedDiscEntry> {
        let _guard = self.io_lock.lock_recovered();
        let path = self.effective_path();
        let map = Self::load_map_or_backup(&path);
        let mut entries: Vec<_> = map.into_values().collect();
        entries.sort_by(|a, b| b.cached_at.cmp(&a.cached_at));
        entries
    }
}

impl DiscFingerprintRepository for DiskFingerprintCache {
    fn lookup_fingerprint(&self, fingerprint: &str) -> Option<FilmMetadata> {
        self.lookup(fingerprint)
    }

    fn save_fingerprint(&self, fingerprint: &str, metadata: &FilmMetadata) -> Result<()> {
        self.save(fingerprint, metadata)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::TestTempDir;

    #[test]
    fn test_disc_fingerprint_cache_roundtrip_and_sentinel_guard() {
        let dir = TestTempDir::new("disc_cache_isolated");
        let cache = DiskFingerprintCache::with_path(dir.file("disc_cache.json"));
        assert!(cache.lookup_entry("").is_none());
        assert!(cache.lookup_entry(UNKNOWN_DISC_SENTINEL).is_none());
        assert!(cache.save("", &FilmMetadata::default()).is_ok());
        assert!(
            cache
                .save(UNKNOWN_DISC_SENTINEL, &FilmMetadata::default())
                .is_ok()
        );

        let dummy_fp = "disc_test_fingerprint_12345";
        let entry = CachedDiscEntry {
            fingerprint: dummy_fp.to_string(),
            volume_label: Some("ALIENS_SE".to_string()),
            metadata: FilmMetadata {
                title: "Aliens".to_string(),
                year: Some(1986),
                runtime_secs: Some(8220.0),
                genre: Some("Action, Sci-Fi".to_string()),
                ..Default::default()
            },
            title_number: Some(1),
            is_tv: false,
            season: None,
            cached_at: crate::domain::time::now_utc_rfc3339_str(),
        };

        cache.save_entry(&entry).unwrap();
        let loaded = cache.lookup_entry(dummy_fp).unwrap();
        assert_eq!(loaded.metadata.title, "Aliens");
        assert_eq!(loaded.metadata.year, Some(1986));
        assert_eq!(loaded.title_number, Some(1));
        assert_eq!(loaded.volume_label.as_deref(), Some("ALIENS_SE"));
    }

    #[test]
    fn test_disc_cache_corrupt_backup_listing_order_and_repository_trait() {
        let dir = TestTempDir::new("disc_cache_corrupt_and_sort");
        let cache_file = dir.file("disc_cache.json");
        std::fs::write(&cache_file, b"{corrupt_json").unwrap();

        let cache = DiskFingerprintCache::with_path(&cache_file);
        // Corrupt file is backed up and treated as empty map
        assert!(cache.lookup("disc_abc").is_none());
        assert!(cache_file.with_extension("corrupt.json").exists());

        let older = CachedDiscEntry {
            fingerprint: "disc_older".to_string(),
            volume_label: None,
            metadata: FilmMetadata {
                title: "Older Movie".to_string(),
                year: Some(1990),
                ..Default::default()
            },
            title_number: Some(1),
            is_tv: false,
            season: None,
            cached_at: "2024-01-01T00:00:00Z".to_string(),
        };
        let newer = CachedDiscEntry {
            fingerprint: "disc_newer".to_string(),
            volume_label: Some("NEWER".to_string()),
            metadata: FilmMetadata {
                title: "Newer Series".to_string(),
                year: Some(2024),
                is_series: true,
                ..Default::default()
            },
            title_number: Some(2),
            is_tv: true,
            season: Some(1),
            cached_at: "2026-06-01T12:00:00Z".to_string(),
        };
        cache.save_entry(&older).unwrap();
        cache.save_entry(&newer).unwrap();

        // list_all_entries sorts descending by cached_at
        let all = cache.list_all_entries();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].fingerprint, "disc_newer");
        assert_eq!(all[1].fingerprint, "disc_older");

        // DiscFingerprintRepository trait methods delegate cleanly
        let repo: &dyn DiscFingerprintRepository = &cache;
        let meta = FilmMetadata {
            title: "Trait Saved".to_string(),
            year: Some(2001),
            ..Default::default()
        };
        repo.save_fingerprint("disc_trait_1", &meta).unwrap();
        let fetched = repo.lookup_fingerprint("disc_trait_1").unwrap();
        assert_eq!(fetched.title, "Trait Saved");
    }
}
