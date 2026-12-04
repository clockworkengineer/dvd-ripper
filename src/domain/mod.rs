//! # Core Domain Layer
//!
//! Pure, framework-independent business models, heuristic algorithms, and abstract ports.
//!
//! In accordance with Clean Architecture and the Dependency Inversion Principle (DIP),
//! this layer has zero dependencies on external I/O, process execution, or GUI frameworks.
//!
//! Submodules:
//! - [`cancellation`]: Cooperative thread-safe [`CancellationToken`] primitive.
//! - [`defaults`]: Canonical default constants shared across domain, CLI, config, and GUI.
//! - [`entities`]: Core domain entities representing DVDs, titles, metadata, and rip jobs.
//! - [`heuristics`]: Pure business logic (PAL speedup, cluster ranking, TV episode detection, telecine).
//! - [`naming`]: Pure deterministic naming, formatting, and metadata normalization helpers.
//! - [`ports`]: Inverted trait contracts implemented by the infrastructure layer.
//! - [`sync`]: Poison-resilient synchronization helpers (`MutexExt`, `RwLockExt`).
//! - [`time`]: Zero-dependency pure-`std` UTC timestamp formatting and parsing.
//! - [`value_objects`]: Validated domain value objects (`SanitizedName`, `SecretString`).

pub mod cancellation;
pub mod defaults;
pub mod entities;
pub mod heuristics;
pub mod naming;
pub mod ports;
pub mod sync;
pub mod time;
pub mod value_objects;

pub use cancellation::CancellationToken;

pub use defaults::*;
pub use entities::*;
pub use heuristics::*;
pub use naming::*;
pub use ports::*;
pub use value_objects::*;
