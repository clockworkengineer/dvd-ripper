//! Composable post-processing stages executed after a successful rip.

/// Saves poster artwork sidecar images alongside ripped media files.
pub mod artwork;
/// Appends structured audit log entries for completed rips.
pub mod audit_log;
/// Computes and writes SHA-256 checksum sidecar files for ripped outputs.
pub mod checksum;
/// Purges expired entries from rip history according to retention settings.
pub mod history_purge;
/// Triggers Plex, Jellyfin, and Emby library refresh scans.
pub mod media_server;
/// Generates Kodi/Jellyfin/Plex-compatible XML `.nfo` metadata sidecar files.
pub mod nfo;
/// Composite [`PostProcessingPipeline`] orchestrating registered post-processors.
pub mod pipeline;
/// Runs user-configured external post-rip shell hooks.
pub mod script_hook;
/// Ejects, auto-closes, or spins down optical drive trays after ripping.
pub mod tray_eject;

pub use artwork::ArtworkPostProcessor;
pub use audit_log::AuditLogPostProcessor;
pub use checksum::ChecksumPostProcessor;
pub use history_purge::HistoryPurgePostProcessor;
pub use media_server::MediaServerScanPostProcessor;
pub use nfo::NfoPostProcessor;
pub use pipeline::{PipelineErrorPolicy, PostProcessingPipeline};
pub use script_hook::ScriptHookPostProcessor;
pub use tray_eject::TrayEjectPostProcessor;
