//! Domain port abstractions for optical drive discovery, disc inspection, title probing, and tray control.

use crate::domain::entities::disc::{DiscCopyProtectionReport, DvdTitleInfo};
use anyhow::Result;
use std::path::{Path, PathBuf};

/// Hardware abstraction dedicated to optical drive discovery across operating systems.
pub trait DriveDetector: Send + Sync {
    /// Returns all currently detected optical drive mount points or device paths.
    fn detect_available_drives(&self) -> Vec<PathBuf>;
    /// Auto-detects the preferred primary optical drive path, if any drive is available.
    fn auto_detect_primary(&self) -> Option<PathBuf>;
}

/// Hardware abstraction dedicated to querying optical volume labels, disc fingerprints, and copy protection.
pub trait DiscInspector: Send + Sync {
    /// Reads the filesystem volume label for the disc mounted at `drive_path`.
    fn read_volume_label(&self, drive_path: &Path) -> Option<String>;
    /// Computes a deterministic structural fingerprint string for the disc at `drive_path`.
    fn compute_fingerprint(&self, drive_path: &Path) -> String;
    /// Inspects `drive_path` for CSS encryption and structural copy-protection indicators.
    fn inspect_protection(&self, drive_path: &Path) -> DiscCopyProtectionReport;
}

/// Hardware abstraction dedicated solely to optical tray ejection, tray closing, and drive spindown.
pub trait TrayController: Send + Sync {
    /// Ejects the physical optical drive tray for `drive_path`.
    fn eject_tray(&self, drive_path: &Path) -> Result<()>;
    /// Closes the physical optical drive tray for `drive_path`.
    fn close_tray(&self, drive_path: &Path) -> Result<()>;
    /// Issues a motor spindown command to quiet the optical drive at `drive_path`.
    fn spindown(&self, drive_path: &Path) -> Result<()>;
}

/// Fine-grained hardware abstraction for querying an optical drive's path identity, volume label, and disc fingerprint.
pub trait DriveIdentity: Send + Sync {
    /// Returns the filesystem or device path identifying this optical drive.
    fn get_path(&self) -> &Path;
    /// Reads the filesystem volume label of the disc currently in this drive.
    fn read_volume_label(&self) -> Option<String>;
    /// Computes a deterministic structural fingerprint hash for the disc currently in this drive.
    fn compute_fingerprint(&self) -> String;
}

/// Fine-grained hardware abstraction for discovering available title tracks on an optical disc.
pub trait TitleProber: Send + Sync {
    /// Probes and returns all DVD title tracks available on the disc.
    fn probe_titles(&self) -> Vec<DvdTitleInfo>;
}

/// Fine-grained hardware abstraction for diagnosing copy protection flags on an optical disc.
pub trait ProtectionInspector: Send + Sync {
    /// Produces a copy-protection diagnostic report for the disc currently in this drive.
    fn inspect_protection(&self) -> DiscCopyProtectionReport;
}

/// Fine-grained hardware abstraction for physical optical tray motor ejection.
pub trait TrayOperator: Send + Sync {
    /// Ejects the physical optical tray for this drive.
    fn eject(&self) -> Result<()>;
}

/// Unified hardware abstraction for an optical drive device, composed from fine-grained traits.
pub trait OpticalDrive:
    DriveIdentity + TitleProber + ProtectionInspector + TrayOperator + Send + Sync
{
}
