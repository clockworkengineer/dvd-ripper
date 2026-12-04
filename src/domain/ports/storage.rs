//! Domain ports for rip history persistence and output storage capacity checks.

use anyhow::Result;
use std::path::Path;

/// Abstraction for persistent application history storage.
pub trait HistoryRepository: Send + Sync {
    /// Loads all stored rip history records from the default or `custom_path` location.
    fn load_history(
        &self,
        custom_path: Option<&Path>,
    ) -> Vec<crate::domain::entities::job::RipRecord>;
    /// Appends a single rip history record to the default or `custom_path` store.
    fn append_record(
        &self,
        record: &crate::domain::entities::job::RipRecord,
        custom_path: Option<&Path>,
    ) -> Result<()>;
    /// Overwrites the rip history store at the default or `custom_path` location with `records`.
    fn save_history(
        &self,
        records: &[crate::domain::entities::job::RipRecord],
        custom_path: Option<&Path>,
    ) -> Result<()> {
        let _ = (records, custom_path);
        Ok(())
    }
    /// Clears all stored rip history entries at the default or `custom_path` location.
    fn clear_history(&self, custom_path: Option<&Path>) -> Result<()>;
}

/// Abstraction for target storage capacity guards.
pub trait DiskSpaceGuard: Send + Sync {
    /// Verifies that `path` has at least `min_free_gb` gigabytes of available free space.
    fn check_free_space(&self, path: &Path, min_free_gb: u64) -> Result<()>;
}
