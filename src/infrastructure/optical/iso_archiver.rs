//! Concrete `IsoArchiver` adapter bridging `crate::iso::dump_disc_to_iso` to the domain port (DIP/LSP).

use crate::domain::ports::iso_archiver::IsoArchiver;
use crate::domain::ports::transcoder::ProgressObserver;
use anyhow::Result;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub use crate::iso::copy_sectors_with_progress;

/// Production optical sector-by-sector ISO archiver with multi-pass `ddrescue` bad-sector recovery.
#[derive(Debug, Default, Clone)]
pub struct SystemIsoArchiver;

impl SystemIsoArchiver {
    pub fn new() -> Self {
        Self
    }
}

impl IsoArchiver for SystemIsoArchiver {
    fn dump_disc_to_iso(
        &self,
        source_dvd: &Path,
        output_path: &Path,
        volume_label: Option<&str>,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<u64> {
        let src_str = source_dvd.to_string_lossy().to_string();
        let out_path = output_path.to_path_buf();
        let label = volume_label.map(|s| s.to_string());

        crate::infrastructure::pipeline::run_with_progress_bridge(observer, "ISO dump", move |tx| {
            crate::iso::dump_disc_to_iso(
                &src_str,
                &out_path,
                label.as_deref(),
                cancel_flag.as_ref(),
                tx.as_ref(),
            )
        })
    }
}
