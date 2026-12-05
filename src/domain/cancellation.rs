//! Cooperative, thread-safe cancellation token for long-running optical, transcoding, and archival workflows.

use crate::domain::entities::error::{DvdError, DvdResult};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Cloneable, thread-safe cooperative cancellation signal passed to use cases and transcoders.
///
/// Wraps an `Arc<AtomicBool>` with consistent `Acquire`/`Release` memory ordering and provides
/// ergonomic `.cancel()`, `.is_cancelled()`, and `.check()` methods.
///
/// # Examples
///
/// ```
/// use dvd_ripper::domain::cancellation::CancellationToken;
///
/// let token = CancellationToken::new();
/// assert!(!token.is_cancelled());
/// assert!(token.check().is_ok());
///
/// let worker_token = token.clone();
/// token.cancel();
/// assert!(worker_token.is_cancelled());
/// assert!(worker_token.check().is_err());
/// ```
#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    /// Creates a new active (non-cancelled) cancellation token.
    #[must_use]
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    /// Wraps an existing `Arc<AtomicBool>` cancellation flag.
    #[must_use]
    pub fn from_flag(flag: Arc<AtomicBool>) -> Self {
        Self(flag)
    }

    /// Triggers cancellation across all clones of this token.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    /// Resets the cancellation state back to active (non-cancelled).
    pub fn reset(&self) {
        self.0.store(false, Ordering::Release);
    }

    /// Returns `true` if cancellation has been requested.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    /// Returns `Err(DvdError::Cancelled)` if cancellation has been requested, or `Ok(())` otherwise.
    ///
    /// # Errors
    /// Returns [`DvdError::Cancelled`] when [`Self::cancel`] has been invoked.
    pub fn check(&self) -> DvdResult<()> {
        if self.is_cancelled() {
            Err(DvdError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Borrows the underlying `Arc<AtomicBool>` for compatibility with low-level ports.
    #[must_use]
    pub fn as_atomic(&self) -> &Arc<AtomicBool> {
        &self.0
    }

    /// Consumes the token and returns the underlying `Arc<AtomicBool>`.
    #[must_use]
    pub fn into_flag(self) -> Arc<AtomicBool> {
        self.0
    }
}

impl From<Arc<AtomicBool>> for CancellationToken {
    fn from(flag: Arc<AtomicBool>) -> Self {
        Self(flag)
    }
}

impl From<CancellationToken> for Arc<AtomicBool> {
    fn from(token: CancellationToken) -> Self {
        token.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cancellation_token_lifecycle() {
        let token = CancellationToken::new();
        let clone = token.clone();
        assert!(!token.is_cancelled());
        assert!(clone.check().is_ok());

        token.cancel();
        assert!(clone.is_cancelled());
        assert_eq!(clone.check(), Err(DvdError::Cancelled));

        token.reset();
        assert!(!clone.is_cancelled());

        let raw: Arc<AtomicBool> = token.into();
        let wrapped = CancellationToken::from(raw);
        assert!(!wrapped.is_cancelled());
    }

    #[test]
    fn test_cancellation_token_constructors_and_atomic_interop() {
        let default_tok = CancellationToken::default();
        assert!(!default_tok.is_cancelled());

        let shared_flag = Arc::new(AtomicBool::new(true));
        let from_flag = CancellationToken::from_flag(Arc::clone(&shared_flag));
        assert!(from_flag.is_cancelled());
        assert_eq!(from_flag.check(), Err(DvdError::Cancelled));
        assert!(from_flag.as_atomic().load(Ordering::Acquire));

        shared_flag.store(false, Ordering::Release);
        assert!(!from_flag.is_cancelled());
        assert!(from_flag.check().is_ok());

        from_flag.cancel();
        let extracted = from_flag.into_flag();
        assert!(extracted.load(Ordering::Acquire));
    }
}
