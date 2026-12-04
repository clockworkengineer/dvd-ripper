//! Domain port and event payload types for outward ripping notifications.

use anyhow::Result;

/// Canonical event types emitted during ripping lifecycle.
#[derive(Debug, Clone, PartialEq)]
pub enum NotificationEvent<'a> {
    /// Emitted when a ripping job begins on a drive.
    RipStarted {
        /// Display title of the film or episode being ripped.
        title: &'a str,
        /// Optical drive path or source identifier.
        drive: &'a str,
    },
    /// Emitted periodically with transcoding progress updates.
    RipProgress {
        /// Display title of the film or episode being ripped.
        title: &'a str,
        /// Current completion percentage in `0.0..=100.0`.
        percent: f64,
    },
    /// Emitted when a ripping job completes successfully.
    RipSuccess {
        /// Display title of the ripped film or episode.
        title: &'a str,
        /// Destination path of the completed output media file.
        output_file: &'a str,
        /// Total duration of the rip operation in seconds.
        duration_secs: f64,
    },
    /// Emitted when a ripping job fails with an error.
    RipFailed {
        /// Display title of the film or episode that failed.
        title: &'a str,
        /// Human-readable description of the failure cause.
        error_message: &'a str,
    },
    /// Emitted when an active ripping job is cancelled by the user or system.
    RipCancelled {
        /// Display title of the cancelled film or episode.
        title: &'a str,
    },
    /// Emitted when a new optical disc is detected in a drive.
    DiscDetected {
        /// Filesystem volume label of the detected disc.
        label: &'a str,
        /// Optical drive path where the disc was inserted.
        drive: &'a str,
    },
}

/// Abstraction for outward event notifications (Webhook, MQTT, Media Server).
pub trait Notifier: Send + Sync {
    /// Dispatches a lifecycle [`NotificationEvent`] to the configured notification sink.
    fn send(&self, event: &NotificationEvent) -> Result<()>;
}
