//! Shared poison-safe mutex locking helpers.

use std::sync::{Mutex, MutexGuard};

/// Acquires a [`Mutex`] lock, recovering the inner guard if a prior thread panicked.
#[inline]
pub fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Extension trait providing ergonomic poison-safe mutex locking.
pub trait MutexExt<T> {
    fn lock_recovered(&self) -> MutexGuard<'_, T>;
}

impl<T> MutexExt<T> for Mutex<T> {
    #[inline]
    fn lock_recovered(&self) -> MutexGuard<'_, T> {
        lock_or_recover(self)
    }
}
