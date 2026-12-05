//! Typed domain error hierarchy and [`DvdResult`] alias.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Convenience result alias using [`DvdError`].
pub type DvdResult<T> = std::result::Result<T, DvdError>;

/// Domain-specific errors representing failures in optical drives, transcoding, storage,
/// security safeguards, configuration, and metadata lookup.
///
/// # Examples
///
/// ```
/// use dvd_ripper::domain::entities::DvdError;
///
/// let err = DvdError::InsufficientDiskSpace {
///     required_gb: 10,
///     available_gb: 2.5,
///     path: "/media/rips".to_string(),
/// };
/// assert!(err.to_string().contains("10 GB"));
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum DvdError {
    /// Optical drive device or path was not found.
    DriveNotFound(String),
    /// Drive was detected but no optical disc media is currently inserted.
    NoDiscDetected(String),
    /// Available storage capacity does not meet minimum safety threshold.
    InsufficientDiskSpace {
        /// Minimum required free capacity in GiB.
        required_gb: u64,
        /// Available free capacity in GiB observed on disk.
        available_gb: f64,
        /// Destination filesystem path checked.
        path: String,
    },
    /// Optical copy protection (CSS, ARccOS, RipGuard) or dirty disc sector trap encountered.
    CopyProtectionTrap {
        /// 1-based DVD/Blu-ray title number.
        title: u32,
        /// Diagnostic description of the protection trap or bad sector cluster.
        message: String,
    },
    /// FFmpeg or external transcoding/demuxing process exited with an error.
    TranscodeFailed(String),
    /// Online or offline metadata lookup failed or returned no valid candidate.
    MetadataNotFound(String),
    /// Requested engine operation or feature is not supported by the underlying implementation (LSP).
    UnsupportedCapability(String),
    /// Filesystem or OS I/O error.
    Io(String),
    /// Configuration or user-input validation error.
    Config(String),
    /// Security safeguard triggered (path traversal, SSRF, injection, or authentication failure).
    SecurityViolation(String),
    /// External subprocess spawn, timeout, or non-zero exit failure.
    Subprocess {
        /// Name or path of the external executable.
        program: String,
        /// Failure details or exit code summary.
        message: String,
    },
    /// Operation was cancelled by user request or cancellation token.
    Cancelled,
}

impl From<std::io::Error> for DvdError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

impl fmt::Display for DvdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DriveNotFound(path) => write!(f, "Optical drive not found: {}", path),
            Self::NoDiscDetected(path) => {
                write!(f, "No optical disc media detected in drive '{}'", path)
            }
            Self::InsufficientDiskSpace {
                required_gb,
                available_gb,
                path,
            } => write!(
                f,
                "Disk Space Safeguard: Only {:.2} GB available in '{}', but minimum threshold is {} GB",
                available_gb, path, required_gb
            ),
            Self::CopyProtectionTrap { title, message } => write!(
                f,
                "Copy protection trap or bad sectors on Title #{}: {}",
                title, message
            ),
            Self::TranscodeFailed(msg) => write!(f, "Transcoding failure: {}", msg),
            Self::MetadataNotFound(query) => write!(f, "Metadata not found for query: {}", query),
            Self::UnsupportedCapability(msg) => write!(f, "Unsupported capability: {}", msg),
            Self::Io(msg) => write!(f, "I/O failure: {}", msg),
            Self::Config(msg) => write!(f, "Configuration error: {}", msg),
            Self::SecurityViolation(msg) => write!(f, "Security safeguard triggered: {}", msg),
            Self::Subprocess { program, message } => {
                write!(f, "Subprocess '{}' failed: {}", program, message)
            }
            Self::Cancelled => write!(f, "Ripping process cancelled by user"),
        }
    }
}

impl std::error::Error for DvdError {}

impl DvdError {
    /// Canonical cancellation check shared across use cases, lifecycles, and engine fallbacks.
    #[must_use]
    pub fn is_cancelled(err: &anyhow::Error, cancel_flag: Option<&Arc<AtomicBool>>) -> bool {
        if cancel_flag.is_some_and(|f| f.load(Ordering::Acquire)) {
            return true;
        }
        if err
            .chain()
            .any(|cause| matches!(cause.downcast_ref::<DvdError>(), Some(DvdError::Cancelled)))
        {
            return true;
        }
        err.to_string().to_ascii_lowercase().contains("cancel")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dvd_error_display() {
        let err = DvdError::InsufficientDiskSpace {
            required_gb: 10,
            available_gb: 4.5,
            path: "D:\\Rips".to_string(),
        };
        assert!(err.to_string().contains("10 GB"));
        assert!(err.to_string().contains("4.50 GB"));

        let cancelled = DvdError::Cancelled;
        assert_eq!(cancelled.to_string(), "Ripping process cancelled by user");

        let drive_not_found = DvdError::DriveNotFound("Z:\\".to_string());
        assert_eq!(drive_not_found.to_string(), "Optical drive not found: Z:\\");

        let no_disc = DvdError::NoDiscDetected("D:\\".to_string());
        assert_eq!(
            no_disc.to_string(),
            "No optical disc media detected in drive 'D:\\'"
        );

        let copy_prot = DvdError::CopyProtectionTrap {
            title: 3,
            message: "Bad sector detected".to_string(),
        };
        assert_eq!(
            copy_prot.to_string(),
            "Copy protection trap or bad sectors on Title #3: Bad sector detected"
        );

        let transcode_failed = DvdError::TranscodeFailed("FFmpeg exit code 1".to_string());
        assert_eq!(
            transcode_failed.to_string(),
            "Transcoding failure: FFmpeg exit code 1"
        );

        let meta_not_found = DvdError::MetadataNotFound("The Matrix 1999".to_string());
        assert_eq!(
            meta_not_found.to_string(),
            "Metadata not found for query: The Matrix 1999"
        );

        let sec = DvdError::SecurityViolation("path escape".to_string());
        assert!(sec.to_string().contains("Security safeguard"));

        let io_err: DvdError = std::io::Error::new(std::io::ErrorKind::NotFound, "missing").into();
        assert!(matches!(io_err, DvdError::Io(_)));

        let cloned = err.clone();
        assert_eq!(err, cloned);
        assert_eq!(format!("{:?}", err), format!("{:?}", cloned));
        let std_err: &dyn std::error::Error = &err;
        assert!(std_err.source().is_none());
    }

    #[test]
    fn test_dvd_error_remaining_variants_and_is_cancelled() {
        let unsupported = DvdError::UnsupportedCapability("chapters".to_string());
        assert_eq!(unsupported.to_string(), "Unsupported capability: chapters");

        let cfg = DvdError::Config("invalid crf".to_string());
        assert_eq!(cfg.to_string(), "Configuration error: invalid crf");

        let sub = DvdError::Subprocess {
            program: "ffmpeg".to_string(),
            message: "exit code 1".to_string(),
        };
        assert_eq!(sub.to_string(), "Subprocess 'ffmpeg' failed: exit code 1");

        // 1. Atomic cancellation flag triggers cancellation even for generic errors
        let flag = Arc::new(AtomicBool::new(true));
        let generic_err = anyhow::anyhow!("disk read timeout");
        assert!(DvdError::is_cancelled(&generic_err, Some(&flag)));

        // 2. Unset flag + chained DvdError::Cancelled triggers cancellation
        flag.store(false, Ordering::Release);
        let chained = anyhow::Error::new(DvdError::Cancelled).context("while ripping title 1");
        assert!(DvdError::is_cancelled(&chained, Some(&flag)));

        // 3. String heuristic matches case-insensitive "cancel"
        let msg_cancel = anyhow::anyhow!("User CANCELLED the operation");
        assert!(DvdError::is_cancelled(&msg_cancel, None));

        // 4. Non-cancelled error returns false
        assert!(!DvdError::is_cancelled(&generic_err, Some(&flag)));
        assert!(!DvdError::is_cancelled(&generic_err, None));
    }
}
