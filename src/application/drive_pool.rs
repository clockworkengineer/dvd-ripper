//! Thread-safe coordinator for active optical drives, status tracking, and cancellation flags.

use crate::domain::entities::disc::DriveStatusInfo;
use crate::infrastructure::system::sync::MutexExt;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Maximum number of distinct optical drives tracked concurrently by [`DrivePool`].
pub const MAX_TRACKED_DRIVES: usize = 64;

/// Thread-safe coordinator for active optical drives, status tracking, and cancellation flags.
#[derive(Debug, Default)]
pub struct DrivePool {
    active_drives: Arc<Mutex<HashMap<PathBuf, Arc<AtomicBool>>>>,
    statuses: Arc<Mutex<HashMap<String, DriveStatusInfo>>>,
}

impl DrivePool {
    /// Creates a new, empty [`DrivePool`].
    ///
    /// # Examples
    ///
    /// ```
    /// use dvd_ripper::application::DrivePool;
    ///
    /// let pool = DrivePool::new();
    /// assert_eq!(pool.get_statuses().len(), 0);
    /// ```
    ///
    /// # Panics
    /// Never panics.
    pub fn new() -> Self {
        Self {
            active_drives: Arc::new(Mutex::new(HashMap::new())),
            statuses: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Returns a shared handle to the underlying drive status map.
    pub fn statuses_handle(&self) -> Arc<Mutex<HashMap<String, DriveStatusInfo>>> {
        self.statuses.clone()
    }

    /// Returns a shared handle to the active drive cancel flags map.
    pub fn active_drives_handle(&self) -> Arc<Mutex<HashMap<PathBuf, Arc<AtomicBool>>>> {
        self.active_drives.clone()
    }

    /// Gets or creates a cancellation flag handle for a drive path without resetting an existing flag.
    pub fn get_or_create_cancel_flag(&self, drive_path: &Path) -> Arc<AtomicBool> {
        let mut map = self.active_drives.lock_recovered();
        if !map.contains_key(drive_path) && map.len() >= MAX_TRACKED_DRIVES {
            let evict_key = map
                .iter()
                .find(|(_, flag)| flag.load(Ordering::Relaxed))
                .map(|(k, _)| k.clone())
                .or_else(|| map.keys().next().cloned());
            if let Some(k) = evict_key {
                map.remove(&k);
            }
        }
        map.entry(drive_path.to_path_buf())
            .or_insert_with(|| Arc::new(AtomicBool::new(false)))
            .clone()
    }

    /// Signals cancellation across all active drives and returns the list of cancelled drive strings.
    pub fn cancel_all_and_list(&self) -> Vec<String> {
        let map = self.active_drives.lock_recovered();
        let mut cancelled = Vec::with_capacity(map.len());
        for (path, flag) in map.iter() {
            flag.store(true, Ordering::SeqCst);
            cancelled.push(path.to_string_lossy().to_string());
        }
        cancelled
    }

    fn evict_status_if_full(map: &mut HashMap<String, DriveStatusInfo>) {
        if map.len() < MAX_TRACKED_DRIVES {
            return;
        }
        let evict_key = map
            .iter()
            .find(|(_, st)| {
                let s = st.status.to_ascii_lowercase();
                s.contains("idle")
                    || s.contains("complete")
                    || s.contains("cancel")
                    || s.contains("error")
            })
            .map(|(k, _)| k.clone())
            .or_else(|| map.keys().next().cloned());
        if let Some(k) = evict_key {
            map.remove(&k);
        }
    }

    /// Initializes pool with a list of optical drive paths.
    pub fn init_drives(&self, drives: &[String]) {
        let mut map = self.statuses.lock_recovered();
        for drive in drives {
            if !map.contains_key(drive) {
                Self::evict_status_if_full(&mut map);
            }
            map.entry(drive.clone())
                .or_insert_with(|| DriveStatusInfo::new(drive));
        }
    }

    /// Retrieves status list for all drives, sorted by drive path.
    pub fn get_statuses(&self) -> Vec<DriveStatusInfo> {
        let map = self.statuses.lock_recovered();
        let mut list: Vec<DriveStatusInfo> = map.values().cloned().collect();
        list.sort_by(|a, b| a.drive.cmp(&b.drive));
        list
    }

    /// Retrieves status for a specific drive.
    pub fn get_drive_status(&self, drive: &str) -> Option<DriveStatusInfo> {
        self.statuses.lock_recovered().get(drive).cloned()
    }

    /// Updates status entry for a drive.
    pub fn update_drive_status<F>(&self, drive: &str, update_fn: F)
    where
        F: FnOnce(&mut DriveStatusInfo),
    {
        let mut map = self.statuses.lock_recovered();
        if !map.contains_key(drive) {
            Self::evict_status_if_full(&mut map);
        }
        let entry = map
            .entry(drive.to_string())
            .or_insert_with(|| DriveStatusInfo::new(drive));
        update_fn(entry);
    }

    /// Registers a drive as actively ripping and returns its atomic cancel flag handle.
    pub fn register(&self, drive_path: &Path) -> Arc<AtomicBool> {
        let mut map = self.active_drives.lock_recovered();
        if !map.contains_key(drive_path) && map.len() >= MAX_TRACKED_DRIVES {
            let evict_key = map
                .iter()
                .find(|(_, flag)| flag.load(Ordering::Relaxed))
                .map(|(k, _)| k.clone())
                .or_else(|| map.keys().next().cloned());
            if let Some(k) = evict_key {
                map.remove(&k);
            }
        }
        let flag = Arc::new(AtomicBool::new(false));
        map.insert(drive_path.to_path_buf(), flag.clone());
        flag
    }

    /// Signals cancellation for an ongoing rip on a specific drive.
    pub fn cancel(&self, drive_path: &Path) -> bool {
        let map = self.active_drives.lock_recovered();
        if let Some(flag) = map.get(drive_path) {
            flag.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    /// Signals cancellation across all currently running rip operations.
    pub fn cancel_all(&self) {
        let _ = self.cancel_all_and_list();
    }

    /// Deregisters a drive when its job completes or errors.
    pub fn unregister(&self, drive_path: &Path) {
        self.active_drives.lock_recovered().remove(drive_path);
    }

    /// Checks if a drive is actively ripping.
    pub fn is_active(&self, drive_path: &Path) -> bool {
        self.active_drives.lock_recovered().contains_key(drive_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_drive_pool_lifecycle() {
        let pool = DrivePool::new();
        let p = Path::new("D:\\");
        assert!(!pool.is_active(p));

        let flag = pool.register(p);
        assert!(pool.is_active(p));
        assert!(!flag.load(Ordering::SeqCst));

        assert!(pool.cancel(p));
        assert!(flag.load(Ordering::SeqCst));

        pool.unregister(p);
        assert!(!pool.is_active(p));
    }

    #[test]
    fn test_drive_pool_status_tracking() {
        let pool = DrivePool::new();
        let drives = vec!["D:\\".to_string(), "E:\\".to_string()];
        pool.init_drives(&drives);

        let statuses = pool.get_statuses();
        assert_eq!(statuses.len(), 2);
        assert_eq!(statuses[0].drive, "D:\\");
        assert_eq!(statuses[1].drive, "E:\\");

        pool.update_drive_status("D:\\", |st| {
            st.status = "Ripping".to_string();
            st.progress = 50.0;
        });

        let updated = pool.get_drive_status("D:\\").unwrap();
        assert_eq!(updated.status, "Ripping");
        assert_eq!(updated.progress, 50.0);
    }

    #[test]
    fn test_drive_pool_poison_resilience() {
        let pool = Arc::new(DrivePool::new());
        let pool_clone = pool.clone();

        // Intentionally poison the mutex by panicking inside a thread while holding lock
        let _ = std::panic::catch_unwind(move || {
            let _lock = pool_clone.statuses.lock().unwrap();
            panic!("Simulated worker panic causing mutex poisoning");
        });

        // DrivePool must safely recover and continue servicing requests without panicking!
        let drives = vec!["F:\\".to_string()];
        pool.init_drives(&drives);
        let statuses = pool.get_statuses();
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].drive, "F:\\");
    }

    #[test]
    fn test_drive_pool_cancel_flags_and_cancel_all_and_list() {
        let pool = DrivePool::new();
        let d = Path::new("D:\\");
        let e = Path::new("E:\\");

        assert!(!pool.cancel(d));

        let flag_d = pool.get_or_create_cancel_flag(d);
        assert!(!flag_d.load(Ordering::SeqCst));
        flag_d.store(true, Ordering::SeqCst);

        // Calling get_or_create_cancel_flag again must NOT reset an already-set flag
        let flag_d_again = pool.get_or_create_cancel_flag(d);
        assert!(flag_d_again.load(Ordering::SeqCst));

        let flag_e = pool.register(e);
        assert!(!flag_e.load(Ordering::SeqCst));

        let mut cancelled = pool.cancel_all_and_list();
        cancelled.sort();
        assert_eq!(cancelled, vec!["D:\\".to_string(), "E:\\".to_string()]);
        assert!(flag_e.load(Ordering::SeqCst));

        // Reset flag_e and verify cancel_all sets it again
        flag_e.store(false, Ordering::SeqCst);
        pool.cancel_all();
        assert!(flag_e.load(Ordering::SeqCst));
    }

    #[test]
    fn test_drive_pool_handles_and_auto_insert_status() {
        let pool = DrivePool::new();
        assert!(pool.get_drive_status("G:\\").is_none());

        // update_drive_status creates an entry if absent
        pool.update_drive_status("G:\\", |st| {
            st.status = "Probing".to_string();
            st.progress = 12.5;
        });

        let statuses_handle = pool.statuses_handle();
        {
            let guard = statuses_handle.lock().unwrap();
            assert_eq!(guard.get("G:\\").unwrap().status, "Probing");
        }

        let _ = pool.register(Path::new("G:\\"));
        let active_handle = pool.active_drives_handle();
        assert!(
            active_handle
                .lock()
                .unwrap()
                .contains_key(Path::new("G:\\"))
        );
    }

    #[test]
    fn test_drive_pool_enforces_max_tracked_drives() {
        let pool = DrivePool::new();
        for i in 0..(MAX_TRACKED_DRIVES + 20) {
            let name = format!("/dev/sr{}", i);
            pool.update_drive_status(&name, |st| st.status = "Idle".to_string());
            let _ = pool.get_or_create_cancel_flag(Path::new(&name));
        }
        assert!(pool.get_statuses().len() <= MAX_TRACKED_DRIVES);
        assert!(pool.active_drives_handle().lock().unwrap().len() <= MAX_TRACKED_DRIVES);
    }
}
