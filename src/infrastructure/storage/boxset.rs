//! File-persistent multi-disc TV box set episode tracker.

use crate::domain::entities::BoxSetRecord;
use crate::domain::ports::queue::BoxSetRepository;
use crate::domain::value_objects::sanitize_filename;
use crate::infrastructure::storage::fs_util::{get_app_file_path, load_json_file, save_json_file};
use crate::infrastructure::system::sync::MutexExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

static BOXSET_MANAGER: OnceLock<Arc<Mutex<Vec<BoxSetRecord>>>> = OnceLock::new();

/// Returns a reference to the global thread-safe box set manager handle.
pub fn get_boxset_manager_handle() -> &'static Arc<Mutex<Vec<BoxSetRecord>>> {
    BOXSET_MANAGER.get_or_init(|| Arc::new(Mutex::new(load_boxsets(None))))
}

fn resolve_boxsets_path(custom_path: Option<&str>) -> PathBuf {
    custom_path
        .map(PathBuf::from)
        .unwrap_or_else(|| get_app_file_path("boxsets.json"))
}

/// Loads persistent box set records from `~/.dvd-ripper/boxsets.json`.
pub fn load_boxsets(custom_path: Option<&str>) -> Vec<BoxSetRecord> {
    load_json_file(&resolve_boxsets_path(custom_path)).unwrap_or_default()
}

/// Saves box set records atomically to `~/.dvd-ripper/boxsets.json`.
pub fn save_boxsets(records: &[BoxSetRecord], custom_path: Option<&str>) -> anyhow::Result<()> {
    save_json_file(&resolve_boxsets_path(custom_path), &records)
}

fn normalize_show_key(show_name: &str) -> String {
    sanitize_filename(show_name).to_lowercase()
}

/// Returns the next episode number to start with for a given show and season.
pub fn get_next_boxset_episode(show_name: &str, season: u32) -> u32 {
    let records = get_boxset_manager_handle().lock_recovered();
    let clean_show = normalize_show_key(show_name);
    records
        .iter()
        .find(|r| normalize_show_key(&r.show_name) == clean_show && r.season == season)
        .map(|r| r.last_episode + 1)
        .unwrap_or(1)
}

/// Records that a disc with `episode_count` episodes was ripped for the given show and season.
pub fn record_boxset_episodes_ripped(show_name: &str, season: u32, episode_count: u32) -> u32 {
    let mut records = get_boxset_manager_handle().lock_recovered();
    let clean_show = normalize_show_key(show_name);
    let now = crate::domain::naming::now_timestamp_str();

    let new_last = if let Some(r) = records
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
    };

    let _ = save_boxsets(&records, None);
    new_last
}

/// Resets box set tracking for a given show and season.
pub fn reset_boxset_tracker(show_name: &str, season: u32) -> bool {
    let mut records = get_boxset_manager_handle().lock_recovered();
    let clean_show = normalize_show_key(show_name);
    let initial_len = records.len();
    records.retain(|r| !(normalize_show_key(&r.show_name) == clean_show && r.season == season));
    let removed = records.len() < initial_len;
    if removed {
        let _ = save_boxsets(&records, None);
    }
    removed
}

/// Returns a copy of all tracked box set records.
pub fn list_boxsets() -> Vec<BoxSetRecord> {
    get_boxset_manager_handle().lock_recovered().clone()
}

/// File-persistent [`BoxSetRepository`] adapter.
#[derive(Debug, Default)]
pub struct FileBoxSetEpisodeTracker;

impl BoxSetRepository for FileBoxSetEpisodeTracker {
    fn get_next_episode(&self, show_name: &str, season: u32) -> u32 {
        get_next_boxset_episode(show_name, season)
    }

    fn record_episodes_ripped(&self, show_name: &str, season: u32, count: u32) -> u32 {
        record_boxset_episodes_ripped(show_name, season, count)
    }

    fn reset_tracker(&self, show_name: &str, season: u32) -> bool {
        reset_boxset_tracker(show_name, season)
    }

    fn list_boxsets(&self) -> Vec<BoxSetRecord> {
        list_boxsets()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::TestTempDir;

    #[test]
    fn test_boxset_tracking_and_persistence() {
        let show = "The Office Boxset Unit Test";
        let _ = reset_boxset_tracker(show, 1);

        let tracker = FileBoxSetEpisodeTracker;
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
        assert!(tracker.reset_tracker(show, 1));
        assert_eq!(tracker.get_next_episode(show, 1), 1);

        let temp = TestTempDir::new("boxsets_custom");
        let file = temp.path().join("boxsets.json");
        let file_str = file.to_string_lossy().to_string();
        let records = vec![BoxSetRecord {
            show_name: "Custom Show".to_string(),
            season: 2,
            last_episode: 5,
            total_discs_ripped: 1,
            updated_at: "2026-01-01".to_string(),
        }];
        save_boxsets(&records, Some(&file_str)).unwrap();
        let loaded = load_boxsets(Some(&file_str));
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].show_name, "Custom Show");
    }
}
