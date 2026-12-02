//! On-disk disc fingerprint and media metadata cache for instant recognition.

use crate::domain::entities::media::FilmMetadata;
use crate::domain::ports::metadata::DiscFingerprintRepository;
use crate::infrastructure::storage::fs_util::{
    ensure_parent_dir, get_app_file_path, load_json_file, save_json_file,
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Sentinel fingerprint hash for unknown/unreadable discs that must never be cached.
const UNKNOWN_DISC_SENTINEL: &str = "disc_08c643c98b44bb79";

/// On-disk cache entry mapping a disc volume fingerprint to verified media metadata and ripping settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CachedDiscEntry {
    pub fingerprint: String,
    pub volume_label: Option<String>,
    pub metadata: FilmMetadata,
    pub title_number: Option<u32>,
    pub is_tv: bool,
    pub season: Option<u32>,
    pub cached_at: String,
}

/// On-disk cache mapping disc volume fingerprints to verified [`FilmMetadata`] records.
#[derive(Debug, Default, Clone)]
pub struct DiskFingerprintCache;

impl DiskFingerprintCache {
    pub fn new() -> Self {
        Self
    }

    /// Resolves the absolute path to the persistent disc cache file (`disc_cache.json`).
    pub fn cache_file_path() -> PathBuf {
        let path = get_app_file_path("disc_cache.json");
        let _ = ensure_parent_dir(&path);
        path
    }

    fn is_ignored_fingerprint(fp: &str) -> bool {
        fp.is_empty() || fp == UNKNOWN_DISC_SENTINEL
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
        let path = Self::cache_file_path();
        if let Some(map) = load_json_file::<HashMap<String, CachedDiscEntry>>(&path)
            && let Some(entry) = map.get(fingerprint)
        {
            return Some(entry.clone());
        }

        // One-way legacy migration read from `fingerprints.json` if present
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
                cached_at: chrono::Local::now().to_rfc3339(),
            });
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
            cached_at: chrono::Local::now().to_rfc3339(),
        };
        self.save_entry(&entry)
    }

    /// Saves full [`CachedDiscEntry`] to `disc_cache.json`.
    pub fn save_entry(&self, entry: &CachedDiscEntry) -> Result<()> {
        if Self::is_ignored_fingerprint(&entry.fingerprint) {
            return Ok(());
        }
        let path = Self::cache_file_path();
        let mut map: HashMap<String, CachedDiscEntry> =
            load_json_file(&path).unwrap_or_default();
        map.insert(entry.fingerprint.clone(), entry.clone());
        save_json_file(&path, &map)
    }

    /// Lists all cached disc entries sorted by most recently updated first.
    pub fn list_all_entries(&self) -> Vec<CachedDiscEntry> {
        let path = Self::cache_file_path();
        let map: HashMap<String, CachedDiscEntry> = load_json_file(&path).unwrap_or_default();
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

    #[test]
    fn test_disc_fingerprint_cache_roundtrip_and_sentinel_guard() {
        let cache = DiskFingerprintCache::new();
        assert!(cache.lookup_entry("").is_none());
        assert!(cache.lookup_entry(UNKNOWN_DISC_SENTINEL).is_none());
        assert!(cache.save("", &FilmMetadata::default()).is_ok());
        assert!(cache.save(UNKNOWN_DISC_SENTINEL, &FilmMetadata::default()).is_ok());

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
            cached_at: chrono::Local::now().to_rfc3339(),
        };

        cache.save_entry(&entry).unwrap();
        let loaded = cache.lookup_entry(dummy_fp).unwrap();
        assert_eq!(loaded.metadata.title, "Aliens");
        assert_eq!(loaded.metadata.year, Some(1986));
        assert_eq!(loaded.title_number, Some(1));
        assert_eq!(loaded.volume_label.as_deref(), Some("ALIENS_SE"));
    }
}
