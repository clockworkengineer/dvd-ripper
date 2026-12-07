//! Autonomous Optical Media Arrival Monitor.
//!
//! Watches optical disc drives for disc insertion events, transitioning the system
//! from idle standby to automated recognition, ripping, and ejection.

use crate::domain::sync::MutexExt;
use anyhow::Result;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Optical disc insertion event details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaArrivalEvent {
    /// Filesystem or device path of the optical drive (e.g. "D:\" or "/dev/sr0").
    pub drive_path: PathBuf,
    /// Detected volume label, if available.
    pub volume_label: Option<String>,
}

/// Domain contract for monitoring optical drive state transitions.
pub trait MediaArrivalMonitor: Send + Sync {
    /// Polls or waits for a new optical disc arrival event across monitored drives.
    /// Returns `Some(event)` when a newly inserted disc is detected.
    fn check_for_arrival(&self, drive_path: &Path) -> Option<MediaArrivalEvent>;
}

/// Polling-based implementation that tracks known loaded drive states and fires on transition.
pub struct PollingMediaMonitor {
    loaded_drives: std::sync::Mutex<HashSet<PathBuf>>,
}

impl Default for PollingMediaMonitor {
    fn default() -> Self {
        Self {
            loaded_drives: std::sync::Mutex::new(HashSet::new()),
        }
    }
}

impl PollingMediaMonitor {
    /// Creates a new monitor instance.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets the internal state of a drive (e.g. after it has been ejected).
    pub fn mark_ejected(&self, drive_path: &Path) {
        self.loaded_drives.lock_recovered().remove(drive_path);
    }

    /// Monitors in a loop until a disc arrives or `cancel_flag` is set.
    pub fn wait_for_disc(
        &self,
        drive_path: &Path,
        poll_interval: Duration,
        cancel_flag: &AtomicBool,
    ) -> Result<Option<MediaArrivalEvent>> {
        while !cancel_flag.load(Ordering::Relaxed) {
            if let Some(event) = self.check_for_arrival(drive_path) {
                return Ok(Some(event));
            }
            std::thread::sleep(poll_interval);
        }
        Ok(None)
    }
}

impl MediaArrivalMonitor for PollingMediaMonitor {
    fn check_for_arrival(&self, drive_path: &Path) -> Option<MediaArrivalEvent> {
        let mut set = self.loaded_drives.lock_recovered();
        let label_opt =
            crate::infrastructure::optical::get_volume_label(drive_path.to_string_lossy().as_ref());
        let has_video_ts = drive_path.join("VIDEO_TS").exists();
        let is_loaded = label_opt.is_some() || has_video_ts;

        if is_loaded {
            if !set.contains(drive_path) {
                set.insert(drive_path.to_path_buf());
                return Some(MediaArrivalEvent {
                    drive_path: drive_path.to_path_buf(),
                    volume_label: label_opt,
                });
            }
        } else {
            set.remove(drive_path);
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_monitor_state_transition() {
        let monitor = PollingMediaMonitor::new();
        let path = Path::new("Z:\\VirtualNonExistentDrive");

        // Initially not a DVD -> None
        assert!(monitor.check_for_arrival(path).is_none());

        // Mark ejected works cleanly
        monitor.mark_ejected(path);
    }

    #[test]
    fn test_polling_media_monitor_arrival_dedup_eject_and_wait_for_disc() {
        use crate::domain::ports::testing::TestTempDir;

        let dir = TestTempDir::new("media_monitor_arrival");
        let drive_dir = dir.path().join("virtual_drive");

        let monitor = PollingMediaMonitor::new();
        // Drive mount directory does not exist yet -> None on all platforms
        assert!(monitor.check_for_arrival(&drive_dir).is_none());

        // Creating mounted drive with VIDEO_TS triggers a single arrival event
        let video_ts = drive_dir.join("VIDEO_TS");
        std::fs::create_dir_all(&video_ts).unwrap();
        let ev1 = monitor.check_for_arrival(&drive_dir).unwrap();
        assert_eq!(ev1.drive_path, drive_dir);

        // Subsequent poll while still loaded deduplicates -> None
        assert!(monitor.check_for_arrival(&drive_dir).is_none());

        // mark_ejected resets loaded state so next poll fires again
        monitor.mark_ejected(&drive_dir);
        let cancel = AtomicBool::new(false);
        let waited = monitor
            .wait_for_disc(&drive_dir, Duration::from_millis(5), &cancel)
            .unwrap();
        assert!(waited.is_some());

        // Unmounting / removing drive directory clears loaded state automatically
        std::fs::remove_dir_all(&drive_dir).unwrap();
        assert!(monitor.check_for_arrival(&drive_dir).is_none());

        // Pre-cancelled wait_for_disc returns Ok(None) immediately
        let pre_cancel = AtomicBool::new(true);
        assert_eq!(
            monitor
                .wait_for_disc(&drive_dir, Duration::from_millis(5), &pre_cancel)
                .unwrap(),
            None
        );
    }
}
