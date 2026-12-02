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
    pub format: crate::domain::entities::disc::OpticalDiscFormat,
    pub volume_label: Option<&'a str>,
    pub drive_path: &'a str,
    pub is_encrypted: bool,
    pub engine_switch_notice: Option<&'a str>,
}

impl<'a> DiscViewContext<'a> {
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
