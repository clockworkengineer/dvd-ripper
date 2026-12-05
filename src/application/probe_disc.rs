//! Use case for probing optical disc layout, copy protection, titles, and metadata.

use crate::domain::entities::disc::{DiscInfo, TvEpisodeInfo};
use crate::domain::entities::media::FilmMetadata;
use crate::domain::heuristics::cluster_detector::rank_best_title_from_slice;
use crate::domain::heuristics::tv_detector::detect_tv_episodes_from_titles;
use crate::domain::heuristics::{
    EpisodeDetectionStrategy, TitleRankingStrategy, TvDetectionConfig,
};
use crate::domain::ports::metadata::{DiscFingerprintRepository, MetadataProvider};
use crate::domain::ports::optical_drive::OpticalDrive;
use crate::domain::ports::rosetta::RosettaStoneRegistry;
use crate::domain::sync::MutexExt;
use anyhow::Result;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Result of probing a disc, combining disc hardware details, title tracks, TV episodes, and metadata.
#[derive(Debug, Clone)]
pub struct DiscProbeResult {
    /// Physical or virtual disc metadata, volume label, fingerprint, titles, and protection report.
    pub disc_info: DiscInfo,
    /// Recommended 1-based main-feature title number selected by ranking or Rosetta Stone lookup.
    pub primary_title_num: u32,
    /// Duration in seconds of the selected primary title, if available.
    pub primary_duration_secs: Option<f64>,
    /// Resolved film or TV series metadata from cache, Rosetta Stone, or online lookup.
    pub metadata: Option<FilmMetadata>,
    /// Detected TV series episode titles found on the disc.
    pub tv_episodes: Vec<TvEpisodeInfo>,
}

/// Maximum number of disc probe results retained in [`SessionDiscCache`].
pub const MAX_SESSION_CACHE_ENTRIES: usize = 128;

/// Thread-safe in-memory cache for probed disc inspection results within an active session.
#[derive(Debug, Default, Clone)]
pub struct SessionDiscCache {
    cache: Arc<Mutex<HashMap<String, DiscProbeResult>>>,
}

impl SessionDiscCache {
    /// Creates a new empty [`SessionDiscCache`].
    pub fn new() -> Self {
        Self {
            cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Retrieves a cached probe result by disc fingerprint if present.
    pub fn get(&self, fingerprint: &str) -> Option<DiscProbeResult> {
        self.cache.lock_recovered().get(fingerprint).cloned()
    }

    /// Stores a probe result in the session cache, evicting an existing entry if full.
    pub fn insert(&self, fingerprint: String, result: DiscProbeResult) {
        let mut map = self.cache.lock_recovered();
        if !map.contains_key(&fingerprint)
            && map.len() >= MAX_SESSION_CACHE_ENTRIES
            && let Some(evict_key) = map.keys().next().cloned()
        {
            map.remove(&evict_key);
        }
        map.insert(fingerprint, result);
    }

    /// Clears all entries from the session cache.
    pub fn clear(&self) {
        self.cache.lock_recovered().clear();
    }
}

/// Use case that probes optical disc layout, analyzes copy protection, detects TV episodes, and fetches metadata.
pub struct ProbeDiscUseCase {
    metadata_provider: Option<Arc<dyn MetadataProvider>>,
    fingerprint_repo: Option<Arc<dyn DiscFingerprintRepository>>,
    rosetta_registry: Option<Arc<dyn RosettaStoneRegistry>>,
    ranking_strategy: Option<Arc<dyn TitleRankingStrategy>>,
    episode_strategy: Option<Arc<dyn EpisodeDetectionStrategy>>,
    session_cache: SessionDiscCache,
}

impl ProbeDiscUseCase {
    /// Creates a new [`ProbeDiscUseCase`] with an optional online metadata provider.
    ///
    /// # Panics
    /// Never panics.
    pub fn new(metadata_provider: Option<Arc<dyn MetadataProvider>>) -> Self {
        Self {
            metadata_provider,
            fingerprint_repo: None,
            rosetta_registry: None,
            ranking_strategy: None,
            episode_strategy: None,
            session_cache: SessionDiscCache::new(),
        }
    }

    /// Creates a new [`ProbeDiscUseCase`] with an external [`SessionDiscCache`].
    pub fn with_cache(
        metadata_provider: Option<Arc<dyn MetadataProvider>>,
        session_cache: SessionDiscCache,
    ) -> Self {
        Self {
            metadata_provider,
            fingerprint_repo: None,
            rosetta_registry: None,
            ranking_strategy: None,
            episode_strategy: None,
            session_cache,
        }
    }

    /// Injects a [`DiscFingerprintRepository`] port for offline disc recognition.
    #[must_use]
    pub fn with_fingerprint_repo(
        mut self,
        fingerprint_repo: Arc<dyn DiscFingerprintRepository>,
    ) -> Self {
        self.fingerprint_repo = Some(fingerprint_repo);
        self
    }

    /// Injects a [`RosettaStoneRegistry`] port for canonical offline disc metadata
    /// and main-feature title resolution (bypassing decoy playlist traps).
    #[must_use]
    pub fn with_rosetta_registry(
        mut self,
        rosetta_registry: Arc<dyn RosettaStoneRegistry>,
    ) -> Self {
        self.rosetta_registry = Some(rosetta_registry);
        self
    }

    /// Injects a custom [`TitleRankingStrategy`] implementation (OCP/DIP).
    #[must_use]
    pub fn with_ranking_strategy(mut self, strategy: Arc<dyn TitleRankingStrategy>) -> Self {
        self.ranking_strategy = Some(strategy);
        self
    }

    /// Injects a custom [`EpisodeDetectionStrategy`] implementation (OCP/DIP).
    #[must_use]
    pub fn with_episode_strategy(mut self, strategy: Arc<dyn EpisodeDetectionStrategy>) -> Self {
        self.episode_strategy = Some(strategy);
        self
    }

    /// Probes the specified optical drive device, extracting title hierarchy, copy protection,
    /// and correlating online film or TV episode metadata.
    ///
    /// # Parameters
    /// - `drive`: Abstract optical drive port representing the physical or virtual drive.
    ///
    /// # Errors
    /// Returns an error if optical drive querying fails.
    ///
    /// # Panics
    /// Never panics.
    pub fn execute(&self, drive: &dyn OpticalDrive) -> Result<DiscProbeResult> {
        let drive_path = drive.get_path();
        let fingerprint = drive.compute_fingerprint();

        // Check in-memory session cache first for fast-path bypass
        if let Some(cached_result) = self.session_cache.get(&fingerprint) {
            return Ok(cached_result);
        }

        let volume_label = drive.read_volume_label();
        let protection = drive.inspect_protection();
        let titles = drive.probe_titles();

        // 0. Check offline Rosetta Stone registry for canonical disc entry
        let rosetta_entry = self
            .rosetta_registry
            .as_ref()
            .and_then(|reg| reg.lookup(&fingerprint));

        // 1. Check local persistent fingerprint repository for instant offline match
        let cached_meta = if let Some(ref fp_repo) = self.fingerprint_repo {
            fp_repo.lookup_fingerprint(&fingerprint)
        } else {
            crate::infrastructure::metadata::DiskFingerprintCache::new().lookup(&fingerprint)
        };

        // 2. Fall back to Rosetta Stone metadata or online metadata provider lookup
        let metadata = cached_meta
            .or_else(|| {
                rosetta_entry.as_ref().map(|entry| FilmMetadata {
                    title: entry.canonical_title.clone(),
                    year: entry.release_year,
                    plot: entry.notes.clone(),
                    is_series: entry.is_tv_series,
                    ..FilmMetadata::default()
                })
            })
            .or_else(|| {
                if let Some(ref provider) = self.metadata_provider {
                    if let Some(ref label) = volume_label {
                        let clean_title =
                            crate::domain::naming::normalize_volume_label_title(label);
                        let fetched = provider
                            .get_details_by_title_and_year(&clean_title, None)
                            .ok()
                            .flatten();
                        if let Some(ref meta) = fetched
                            && let Some(ref fp_repo) = self.fingerprint_repo
                        {
                            let _ = fp_repo.save_fingerprint(&fingerprint, meta);
                        }
                        fetched
                    } else {
                        None
                    }
                } else {
                    None
                }
            });

        // 3. Rank best theatrical title (preferring Rosetta Stone main_feature_title when known)
        let expected_runtime = metadata.as_ref().and_then(|m| m.runtime_secs);
        let (primary_title_num, primary_duration_secs) = if let Some(ref entry) = rosetta_entry
            && entry.main_feature_title > 0
        {
            let matched_dur = titles
                .iter()
                .find(|t| t.title_num == entry.main_feature_title)
                .map(|t| t.duration_secs);
            (entry.main_feature_title, matched_dur)
        } else if let Some(ref strategy) = self.ranking_strategy {
            strategy.rank_title(&titles, expected_runtime)
        } else {
            rank_best_title_from_slice(&titles, expected_runtime)
        };

        // 4. Detect TV episodes using injected strategy or TV detector heuristic
        let show_title = metadata
            .as_ref()
            .map(|m| m.title.as_str())
            .unwrap_or("TV Show");
        let tv_episodes = if let Some(ref ep_strategy) = self.episode_strategy {
            let cfg = TvDetectionConfig {
                show_name: show_title.to_string(),
                season: 1,
                start_episode: 1,
                min_duration_secs: None,
            };
            ep_strategy.detect_episodes(&titles, &cfg)
        } else {
            detect_tv_episodes_from_titles(&titles, show_title, 1, 1, None)
        };

        let disc_info = DiscInfo {
            device_path: drive_path.to_path_buf(),
            volume_label,
            fingerprint: fingerprint.clone(),
            titles,
            protection,
        };

        let result = DiscProbeResult {
            disc_info,
            primary_title_num,
            primary_duration_secs,
            metadata,
            tv_episodes,
        };

        self.session_cache.insert(fingerprint, result.clone());
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entities::disc::DvdTitleInfo;
    use crate::domain::heuristics::LongestTrackStrategy;

    #[test]
    fn test_probe_disc_use_case_with_custom_strategies() {
        use crate::domain::ports::testing::VirtualOpticalDrive;

        struct CustomEpisodeStrategy;
        impl EpisodeDetectionStrategy for CustomEpisodeStrategy {
            fn detect_episodes(
                &self,
                titles: &[DvdTitleInfo],
                cfg: &TvDetectionConfig,
            ) -> Vec<TvEpisodeInfo> {
                titles
                    .iter()
                    .enumerate()
                    .map(|(idx, t)| TvEpisodeInfo {
                        title_num: t.title_num,
                        episode_num: cfg.start_episode + idx as u32,
                        duration_secs: t.duration_secs,
                        formatted_name: format!("{} - S01E{:02}", cfg.show_name, idx + 1),
                    })
                    .collect()
            }
        }

        let uc = ProbeDiscUseCase::new(None)
            .with_ranking_strategy(Arc::new(LongestTrackStrategy))
            .with_episode_strategy(Arc::new(CustomEpisodeStrategy));
        let drive = VirtualOpticalDrive::new("D:\\")
            .with_label("TEST_DISC")
            .with_fingerprint("FP_12345")
            .with_titles(vec![
                DvdTitleInfo {
                    title_num: 1,
                    duration_secs: 2500.0,
                },
                DvdTitleInfo {
                    title_num: 2,
                    duration_secs: 7200.0,
                },
            ]);
        let res = uc.execute(&drive).unwrap();
        assert_eq!(res.primary_title_num, 2);
        assert_eq!(res.primary_duration_secs, Some(7200.0));
        assert_eq!(res.tv_episodes.len(), 2);
    }

    #[test]
    fn test_probe_disc_rosetta_stone_and_fingerprint_repo_and_session_cache_eviction() {
        use crate::domain::ports::rosetta::RosettaDiscEntry;
        use crate::domain::ports::testing::{
            InMemoryFingerprintRepository, InMemoryRosettaRegistry, MockMetadataProvider,
            VirtualOpticalDrive,
        };

        // 1. Rosetta Stone entry overrides decoy longest track with verified main_feature_title
        let rosetta = Arc::new(InMemoryRosettaRegistry::new().with_entry(RosettaDiscEntry {
            fingerprint: "FP_ROSETTA".to_string(),
            canonical_title: "John Wick".to_string(),
            release_year: Some(2014),
            imdb_id: Some("tt2911666".to_string()),
            tmdb_id: Some(245891),
            is_tv_series: false,
            season: None,
            disc_number: None,
            main_feature_title: 42,
            episodes: vec![],
            forced_subtitle_tracks: vec![],
            notes: Some("Lionsgate playlist obfuscation".to_string()),
        }));

        let fp_repo = Arc::new(InMemoryFingerprintRepository::new());
        let uc = ProbeDiscUseCase::new(None)
            .with_rosetta_registry(rosetta)
            .with_fingerprint_repo(fp_repo.clone());

        let drive = VirtualOpticalDrive::new("D:\\")
            .with_label("JOHN_WICK")
            .with_fingerprint("FP_ROSETTA")
            .with_titles(vec![
                DvdTitleInfo {
                    title_num: 1,
                    duration_secs: 9000.0, // decoy longer than real feature
                },
                DvdTitleInfo {
                    title_num: 42,
                    duration_secs: 6060.0,
                },
            ]);
        let res = uc.execute(&drive).unwrap();
        assert_eq!(res.primary_title_num, 42);
        assert_eq!(res.primary_duration_secs, Some(6060.0));
        assert_eq!(res.metadata.as_ref().unwrap().title, "John Wick");
        assert_eq!(res.metadata.as_ref().unwrap().year, Some(2014));

        // 2. Online metadata fetch persists into injected DiscFingerprintRepository
        let provider = Arc::new(MockMetadataProvider::new().with_details(FilmMetadata {
            title: "The Matrix".to_string(),
            year: Some(1999),
            runtime_secs: Some(8160.0),
            ..Default::default()
        }));
        let uc_online =
            ProbeDiscUseCase::new(Some(provider)).with_fingerprint_repo(fp_repo.clone());
        let matrix_drive = VirtualOpticalDrive::new("E:\\")
            .with_label("THE_MATRIX")
            .with_fingerprint("FP_MATRIX")
            .with_titles(vec![DvdTitleInfo {
                title_num: 1,
                duration_secs: 8160.0,
            }]);
        let res2 = uc_online.execute(&matrix_drive).unwrap();
        assert_eq!(res2.metadata.as_ref().unwrap().title, "The Matrix");
        assert_eq!(
            fp_repo.lookup_fingerprint("FP_MATRIX").unwrap().title,
            "The Matrix"
        );

        // 3. SessionDiscCache respects MAX_SESSION_CACHE_ENTRIES eviction and clear()
        let cache = SessionDiscCache::new();
        for i in 0..=MAX_SESSION_CACHE_ENTRIES {
            cache.insert(format!("fp_{}", i), res.clone());
        }
        assert_eq!(
            cache.cache.lock_recovered().len(),
            MAX_SESSION_CACHE_ENTRIES
        );
        cache.clear();
        assert!(cache.get("fp_0").is_none());
        assert!(cache.cache.lock_recovered().is_empty());
    }
}
