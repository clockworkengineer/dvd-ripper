//! JSON file-backed rip history repository with serialized locking and corrupt-file preservation.

use crate::domain::entities::job::RipRecord;
use crate::domain::ports::storage::HistoryRepository;
use crate::domain::sync::MutexExt;
use anyhow::Result;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const HISTORY_FILE: &str = "ripping_history.json";
/// Maximum number of rip history records retained in the JSON history store.
pub const MAX_HISTORY_RECORDS: usize = 5_000;

/// JSON file-backed history repository implementing the domain [`HistoryRepository`] port
/// with serialized read-modify-write locking and corrupt-file preservation.
#[derive(Debug, Default, Clone)]
pub struct JsonHistoryRepository {
    io_lock: Arc<Mutex<()>>,
}

impl JsonHistoryRepository {
    /// Creates a new `JsonHistoryRepository` with an initialized file-access lock.
    pub fn new() -> Self {
        Self {
            io_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Resolves the effective history JSON file path using an optional caller override.
    pub fn resolve_path(&self, custom: Option<&Path>) -> PathBuf {
        Self::resolve_history_path(custom)
    }

    /// Resolves the effective history JSON path, using `custom` when provided or the
    /// user's application data directory otherwise (never implicitly trusting CWD files).
    pub fn resolve_history_path(custom: Option<&Path>) -> PathBuf {
        if let Some(p) = custom {
            p.to_path_buf()
        } else {
            crate::infrastructure::storage::get_app_file_path(HISTORY_FILE)
        }
    }

    fn load_or_backup_corrupt(path: &Path) -> Vec<RipRecord> {
        match crate::infrastructure::storage::fs_util::load_json_file_strict::<Vec<RipRecord>>(path)
        {
            Ok(Some(records)) => records,
            Ok(None) => Vec::new(),
            Err(err) => {
                eprintln!("[History Warning] {}; backing up corrupt file.", err);
                let backup = path.with_extension(format!(
                    "corrupt_{}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0)
                ));
                let _ = fs::copy(path, &backup);
                Vec::new()
            }
        }
    }
}

impl HistoryRepository for JsonHistoryRepository {
    fn load_history(&self, custom_path: Option<&Path>) -> Vec<RipRecord> {
        let _guard = self.io_lock.lock_recovered();
        let path = self.resolve_path(custom_path);
        Self::load_or_backup_corrupt(&path)
    }

    fn append_record(&self, record: &RipRecord, custom_path: Option<&Path>) -> Result<()> {
        let _guard = self.io_lock.lock_recovered();
        let path = self.resolve_path(custom_path);
        let mut history = Self::load_or_backup_corrupt(&path);
        history.insert(0, record.clone());
        history.truncate(MAX_HISTORY_RECORDS);
        crate::infrastructure::storage::save_json_file(&path, &history)
    }

    fn save_history(&self, records: &[RipRecord], custom_path: Option<&Path>) -> Result<()> {
        let _guard = self.io_lock.lock_recovered();
        let path = self.resolve_path(custom_path);
        let capped = if records.len() > MAX_HISTORY_RECORDS {
            &records[..MAX_HISTORY_RECORDS]
        } else {
            records
        };
        crate::infrastructure::storage::save_json_file(&path, &capped)
    }

    fn clear_history(&self, custom_path: Option<&Path>) -> Result<()> {
        let _guard = self.io_lock.lock_recovered();
        let path = self.resolve_path(custom_path);
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}

/// Loads history records from disk using [`JsonHistoryRepository`].
pub fn load_history(path: Option<&Path>) -> Vec<RipRecord> {
    JsonHistoryRepository::new().load_history(path)
}

/// Saves history records atomically to disk using [`JsonHistoryRepository`].
pub fn save_history(records: &[RipRecord], path: Option<&Path>) -> Result<()> {
    JsonHistoryRepository::new().save_history(records, path)
}

/// Clears the history file on disk using [`JsonHistoryRepository`].
pub fn clear_history(path: Option<&Path>) -> Result<()> {
    JsonHistoryRepository::new().clear_history(path)
}

/// Prepends a new [`RipRecord`] to the default history file.
pub fn record_rip_event(
    title: &str,
    media_type: &str,
    output_path: &str,
    status: &str,
) -> Result<()> {
    JsonHistoryRepository::new().append_record(
        &RipRecord::new(title, media_type, output_path, status),
        None,
    )
}

/// Purges history records older than `max_days` retention limit.
pub fn purge_expired_rip_records(max_days: u64, path: Option<&Path>) -> Result<usize> {
    if max_days == 0 {
        return Ok(0);
    }
    let repo = JsonHistoryRepository::new();
    let mut history = repo.load_history(path);
    let original_len = history.len();
    let cutoff_sec = max_days.saturating_mul(86400);
    let now = crate::domain::time::now_unix_secs();

    history.retain(|r| {
        if let Some(record_time) = crate::domain::time::parse_utc_timestamp_secs(&r.timestamp) {
            now.saturating_sub(record_time) <= cutoff_sec
        } else {
            true
        }
    });

    let removed = original_len.saturating_sub(history.len());
    if removed > 0 {
        repo.save_history(&history, path)?;
        println!(
            "[Auto-Cleanup] Purged {} expired rip history records older than {} days.",
            removed, max_days
        );
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_json_history_repo_roundtrip() {
        let temp = std::env::temp_dir().join("test_infra_history.json");
        let repo = JsonHistoryRepository::new();
        let _ = repo.clear_history(Some(&temp));

        let rec = RipRecord::new("Test Infra", "movie", "out.mp4", "Completed");
        repo.append_record(&rec, Some(&temp)).unwrap();

        let list = repo.load_history(Some(&temp));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "Test Infra");

        repo.clear_history(Some(&temp)).unwrap();
        assert!(repo.load_history(Some(&temp)).is_empty());

        // Test default path resolution (None)
        let _ = repo.load_history(None);
    }

    #[test]
    fn test_json_history_repo_order_corrupt_file_and_idempotent_clear() {
        use crate::domain::ports::testing::TestTempDir;

        let dir = TestTempDir::new("json_hist_edge");
        let file = dir.path().join("history.json");
        let repo = JsonHistoryRepository::new();

        // Clearing a non-existent file is idempotent
        assert!(repo.clear_history(Some(&file)).is_ok());

        // Corrupted JSON degrades gracefully to empty history
        fs::write(&file, "{ not valid json !!!").unwrap();
        assert!(repo.load_history(Some(&file)).is_empty());

        // Appending preserves newest-first ordering
        repo.append_record(
            &RipRecord::new("Older", "Movie", "/old.mkv", "Ok"),
            Some(&file),
        )
        .unwrap();
        repo.append_record(
            &RipRecord::new("Newer", "Movie", "/new.mkv", "Ok"),
            Some(&file),
        )
        .unwrap();
        let loaded = repo.load_history(Some(&file));
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].title, "Newer");
        assert_eq!(loaded[1].title, "Older");

        // save_history overwrites cleanly
        repo.save_history(
            &[RipRecord::new("Replaced", "TV", "/rep.mkv", "Ok")],
            Some(&file),
        )
        .unwrap();
        let replaced = repo.load_history(Some(&file));
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0].title, "Replaced");
    }
}
