//! Reusable GUI widgets and component modules.

pub mod dialogs;
pub mod disk_guard;
pub mod drive_selector;
pub mod encoding_controls;
pub mod engine_selector;
pub mod form_widgets;
pub mod status_banner;

pub use dialogs::*;
pub use disk_guard::*;
pub use drive_selector::*;
pub use encoding_controls::*;
pub use engine_selector::*;
pub use form_widgets::*;
pub use status_banner::*;

/// Shared immutable snapshot of the currently detected optical disc in the selected drive,
/// passed uniformly across GUI tabs to avoid repeating format/encryption/notice parameters.
#[derive(Debug, Clone, Copy)]
pub struct DiscViewContext<'a> {
    /// Detected optical media format (e.g., DVD-Video, Blu-ray, Audio CD, or unknown).
    pub format: crate::domain::entities::disc::OpticalDiscFormat,
    /// Optional disc volume label read from the optical drive.
    pub volume_label: Option<&'a str>,
    /// Normalized path of the optical drive or disc source being inspected.
    pub drive_path: &'a str,
    /// Whether the inserted disc is detected as encrypted (such as AACS on Blu-ray).
    pub is_encrypted: bool,
    /// Optional status notice explaining an automatic engine switch for the current disc.
    pub engine_switch_notice: Option<&'a str>,
}

impl<'a> DiscViewContext<'a> {
    /// Creates a new immutable [`DiscViewContext`] snapshot for rendering GUI tabs.
    pub const fn new(
        format: crate::domain::entities::disc::OpticalDiscFormat,
        volume_label: Option<&'a str>,
        drive_path: &'a str,
        is_encrypted: bool,
        engine_switch_notice: Option<&'a str>,
    ) -> Self {
        Self {
            format,
            volume_label,
            drive_path,
            is_encrypted,
            engine_switch_notice,
        }
    }
}
