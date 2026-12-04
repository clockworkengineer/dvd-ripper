//! Poison-resilient synchronization helpers for [`Mutex`] and [`RwLock`].
//!
//! Lives inside the pure `domain` layer (using only `std::sync`) so domain,
//! application, and infrastructure layers share one canonical poison-recovery
//! implementation without violating Clean Architecture's dependency rule.

use std::sync::{Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// Acquires a [`Mutex`] lock, recovering the inner guard if a previous holder panicked.
pub fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Extension trait providing poison-resilient `.lock_recovered()` on [`Mutex<T>`].
pub trait MutexExt<T> {
    /// Locks the mutex, recovering inner state if poisoned.
    fn lock_recovered(&self) -> MutexGuard<'_, T>;
}

impl<T> MutexExt<T> for Mutex<T> {
    fn lock_recovered(&self) -> MutexGuard<'_, T> {
        lock_or_recover(self)
    }
}

/// Extension trait providing poison-resilient read/write locking on [`RwLock<T>`].
pub trait RwLockExt<T> {
    /// Acquires a read lock, recovering inner state if poisoned.
    fn read_recovered(&self) -> RwLockReadGuard<'_, T>;
    /// Acquires a write lock, recovering inner state if poisoned.
    fn write_recovered(&self) -> RwLockWriteGuard<'_, T>;
}

impl<T> RwLockExt<T> for RwLock<T> {
    fn read_recovered(&self) -> RwLockReadGuard<'_, T> {
        self.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write_recovered(&self) -> RwLockWriteGuard<'_, T> {
        self.write().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn test_mutex_and_rwlock_poison_recovery() {
        let m = Arc::new(Mutex::new(41u32));
        let m_clone = Arc::clone(&m);
        let _ = std::thread::spawn(move || {
            let mut g = m_clone.lock().unwrap();
            *g = 42;
            panic!("intentional mutex poison");
        })
        .join();
        assert_eq!(*m.lock_recovered(), 42);

        let rw = Arc::new(RwLock::new(String::from("init")));
        let rw_clone = Arc::clone(&rw);
        let _ = std::thread::spawn(move || {
            let mut g = rw_clone.write().unwrap();
            *g = String::from("recovered");
            panic!("intentional rwlock poison");
        })
        .join();
        assert_eq!(*rw.read_recovered(), "recovered");
        *rw.write_recovered() = String::from("updated");
        assert_eq!(*rw.read_recovered(), "updated");
    }
}
