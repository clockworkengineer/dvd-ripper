//! Single Responsibility (SRP/SOLID): Pure domain value objects.

pub mod sanitized_name;
pub mod secret;

pub use sanitized_name::{SanitizedName, sanitize_filename};
pub use secret::SecretString;
