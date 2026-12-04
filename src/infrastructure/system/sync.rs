//! Re-exports poison-resilient synchronization helpers from [`crate::domain::sync`].

pub use crate::domain::sync::{MutexExt, RwLockExt, lock_or_recover};
