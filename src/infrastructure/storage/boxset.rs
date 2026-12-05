//! File-persistent multi-disc TV box set episode tracker.

use crate::domain::entities::BoxSetRecord;
use crate::domain::ports::queue::BoxSetRepository;
use crate::domain::sync::MutexExt;
use crate::domain::value_objects::sanitize_filename;
use crate::infrastructure::storage::fs_util::{get_app_file_path, load_json_file, save_json_file};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

static BOXSET_MANAGER: OnceLock<Arc<Mutex<Vec<BoxSetRecord>>>> = OnceLock::new();

/// Returns a reference to the process-default thread-safe box set manager handle.
pub fn get_boxset_manager_handle() -> &'static Arc<Mutex<Vec<BoxSetRecord>>> {
    BOXSET_MANAGER.get_or_init(|| Arc::new(Mutex::new(load_boxsets(None))))
}

fn resolve_boxsets_path(custom_path: Option<&str>) -> PathBuf {
    custom_path
        .map(PathBuf::from)
        .unwrap_or_else(|| get_app_file_path("boxsets.json"))
}

/// Loads persistent box set records from `~/.dvd-ripper/boxsets.json` (or `custom_path`).
pub fn load_boxsets(custom_path: Option<&str>) -> Vec<BoxSetRecord> {
    load_json_file(&resolve_boxsets_path(custom_path)).unwrap_or_default()
}

/// Saves box set records atomically to `~/.dvd-ripper/boxsets.json` (or `custom_path`).
pub fn save_boxsets(records: &[BoxSetRecord], custom_path: Option<&str>) -> anyhow::Result<()> {
    save_json_file(&resolve_boxsets_path(custom_path), &records)
}

fn normalize_show_key(show_name: &str) -> String {
    sanitize_filename(show_name).to_lowercase()
}

fn get_next_in(records: &[BoxSetRecord], show_name: &str, season: u32) -> u32 {
    let clean_show = normalize_show_key(show_name);
    records
        .iter()
        .find(|r| normalize_show_key(&r.show_name) == clean_show && r.season == season)
        .map(|r| r.last_episode + 1)
        .unwrap_or(1)
}

fn record_in(
    records: &mut Vec<BoxSetRecord>,
    show_name: &str,
    season: u32,
    episode_count: u32,
) -> u32 {
    let clean_show = normalize_show_key(show_name);
    let now = crate::domain::naming::now_timestamp_str();

    if let Some(r) = records
        .iter_mut()
        .find(|r| normalize_show_key(&r.show_name) == clean_show && r.season == season)
    {
        r.last_episode += episode_count;
        r.total_discs_ripped += 1;
        r.updated_at = now;
        r.last_episode
    } else {
        records.push(BoxSetRecord {
            show_name: show_name.to_string(),
            season,
            last_episode: episode_count,
            total_discs_ripped: 1,
            updated_at: now,
        });
        episode_count
    }
}

fn reset_in(records: &mut Vec<BoxSetRecord>, show_name: &str, season: u32) -> bool {
    let clean_show = normalize_show_key(show_name);
    let initial_len = records.len();
    records.retain(|r| !(normalize_show_key(&r.show_name) == clean_show && r.season == season));
    records.len() < initial_len
}

/// Returns the next episode number to start with for a given show and season.
pub fn get_next_boxset_episode(show_name: &str, season: u32) -> u32 {
    let records = get_boxset_manager_handle().lock_recovered();
    get_next_in(&records, show_name, season)
}

/// Records that a disc with `episode_count` episodes was ripped for the given show and season.
pub fn record_boxset_episodes_ripped(show_name: &str, season: u32, episode_count: u32) -> u32 {
    let mut records = get_boxset_manager_handle().lock_recovered();
    let new_last = record_in(&mut records, show_name, season, episode_count);
    if let Err(e) = save_boxsets(&records, None) {
        eprintln!("[BoxSet Warning] Failed to persist boxset state: {}", e);
    }
    new_last
}

/// Resets box set tracking for a given show and season.
pub fn reset_boxset_tracker(show_name: &str, season: u32) -> bool {
    let mut records = get_boxset_manager_handle().lock_recovered();
    let removed = reset_in(&mut records, show_name, season);
    if removed && let Err(e) = save_boxsets(&records, None) {
        eprintln!("[BoxSet Warning] Failed to persist boxset reset: {}", e);
    }
    removed
}

/// Returns a copy of all tracked box set records.
pub fn list_boxsets() -> Vec<BoxSetRecord> {
    get_boxset_manager_handle().lock_recovered().clone()
}

/// File-persistent [`BoxSetRepository`] adapter supporting isolated per-instance storage paths.
#[derive(Debug, Default, Clone)]
pub struct FileBoxSetEpisodeTracker {
    custom_path: Option<PathBuf>,
    local_state: Option<Arc<Mutex<Vec<BoxSetRecord>>>>,
}

impl FileBoxSetEpisodeTracker {
    /// Creates a tracker backed by the default `~/.dvd-ripper/boxsets.json` path.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an isolated tracker backed by a dedicated JSON file path (no global state).
    pub fn with_path(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let initial = load_json_file(&path).unwrap_or_default();
        Self {
            custom_path: Some(path),
            local_state: Some(Arc::new(Mutex::new(initial))),
        }
    }
}

impl BoxSetRepository for FileBoxSetEpisodeTracker {
    fn get_next_episode(&self, show_name: &str, season: u32) -> u32 {
        if let Some(ref state) = self.local_state {
            get_next_in(&state.lock_recovered(), show_name, season)
        } else {
            get_next_boxset_episode(show_name, season)
        }
    }

    fn record_episodes_ripped(&self, show_name: &str, season: u32, count: u32) -> u32 {
        if let (Some(state), Some(path)) = (&self.local_state, &self.custom_path) {
            let mut records = state.lock_recovered();
            let new_last = record_in(&mut records, show_name, season, count);
            if let Err(e) = save_json_file(path, &*records) {
                eprintln!("[BoxSet Warning] Failed to persist boxset state: {}", e);
            }
            new_last
        } else {
            record_boxset_episodes_ripped(show_name, season, count)
        }
    }

    fn reset_tracker(&self, show_name: &str, season: u32) -> bool {
        if let (Some(state), Some(path)) = (&self.local_state, &self.custom_path) {
            let mut records = state.lock_recovered();
            let removed = reset_in(&mut records, show_name, season);
            if removed && let Err(e) = save_json_file(path, &*records) {
                eprintln!("[BoxSet Warning] Failed to persist boxset reset: {}", e);
            }
            removed
        } else {
            reset_boxset_tracker(show_name, season)
        }
    }

    fn list_boxsets(&self) -> Vec<BoxSetRecord> {
        if let Some(ref state) = self.local_state {
            state.lock_recovered().clone()
        } else {
            list_boxsets()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::TestTempDir;

    #[test]
    fn test_boxset_tracking_and_persistence() {
        let temp = TestTempDir::new("boxsets_isolated");
        let file = temp.path().join("boxsets.json");
        let show = "The Office Boxset Unit Test";

        let tracker = FileBoxSetEpisodeTracker::with_path(&file);
        assert_eq!(tracker.get_next_episode(show, 1), 1);
        assert_eq!(tracker.record_episodes_ripped(show, 1, 4), 4);
        assert_eq!(tracker.get_next_episode(show, 1), 5);
        assert_eq!(tracker.record_episodes_ripped(show, 1, 4), 8);
        assert!(
            tracker
                .list_boxsets()
                .iter()
                .any(|b| b.show_name == show && b.last_episode == 8)
        );

        // Reload fresh instance from same temp file to confirm persistence
        let reloaded = FileBoxSetEpisodeTracker::with_path(&file);
        assert_eq!(reloaded.get_next_episode(show, 1), 9);

        assert!(tracker.reset_tracker(show, 1));
        assert_eq!(tracker.get_next_episode(show, 1), 1);
    }

    #[test]
    fn test_boxset_case_insensitivity_multi_season_and_missing_reset() {
        let temp = TestTempDir::new("boxsets_edges");
        let file = temp.file("boxsets.json");
        let tracker = FileBoxSetEpisodeTracker::with_path(&file);

        // Case-insensitive & punctuation-normalized matching for same show/season
        assert_eq!(tracker.record_episodes_ripped("Star Trek: TNG", 1, 4), 4);
        assert_eq!(tracker.get_next_episode("star trek tng", 1), 5);
        assert_eq!(tracker.record_episodes_ripped("STAR TREK TNG", 1, 4), 8);

        // Distinct season tracked independently
        assert_eq!(tracker.get_next_episode("Star Trek: TNG", 2), 1);
        assert_eq!(tracker.record_episodes_ripped("Star Trek: TNG", 2, 3), 3);

        let all = tracker.list_boxsets();
        let s1 = all.iter().find(|r| r.season == 1).unwrap();
        assert_eq!(s1.total_discs_ripped, 2);
        assert_eq!(s1.last_episode, 8);
        let s2 = all.iter().find(|r| r.season == 2).unwrap();
        assert_eq!(s2.total_discs_ripped, 1);
        assert_eq!(s2.last_episode, 3);

        // Resetting nonexistent show/season returns false
        assert!(!tracker.reset_tracker("Nonexistent Show", 9));
        // Resetting season 1 leaves season 2 intact
        assert!(tracker.reset_tracker("star trek tng", 1));
        assert_eq!(tracker.get_next_episode("Star Trek: TNG", 1), 1);
        assert_eq!(tracker.get_next_episode("Star Trek: TNG", 2), 4);
    }
}
