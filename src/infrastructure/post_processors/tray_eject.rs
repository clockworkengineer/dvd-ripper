use crate::domain::ports::optical_drive::TrayController;
use crate::domain::ports::post_processor::{PostProcessContext, PostProcessor};
use crate::infrastructure::optical::SystemTrayController;
use anyhow::Result;
use std::sync::Arc;

/// Post-processor that manages hardware optical drive tray ejection, auto-close timers, and spindown.
pub struct TrayEjectPostProcessor {
    tray_controller: Arc<dyn TrayController>,
}

impl TrayEjectPostProcessor {
    pub fn new(tray_controller: Option<Arc<dyn TrayController>>) -> Self {
        Self {
            tray_controller: tray_controller.unwrap_or_else(|| Arc::new(SystemTrayController::new())),
        }
    }
}

impl PostProcessor for TrayEjectPostProcessor {
    fn process(&self, ctx: &PostProcessContext) -> Result<()> {
        if !ctx.no_eject {
            let _ = self.tray_controller.eject_tray(&ctx.dvd_path);
            if let Some(secs) = ctx.eject_autoclose_secs {
                std::thread::sleep(std::time::Duration::from_secs(secs));
                let _ = self.tray_controller.close_tray(&ctx.dvd_path);
            }
        } else if ctx.spindown {
            let _ = self.tray_controller.spindown(&ctx.dvd_path);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::MockTrayController;
    use std::path::PathBuf;

    #[test]
    fn test_tray_eject_post_processor_ejects() {
        let mock = Arc::new(MockTrayController::new());
        let processor = TrayEjectPostProcessor::new(Some(mock.clone()));
        let mut ctx = PostProcessContext::new(
            Some(PathBuf::from("test.mp4")),
            "Movie",
            PathBuf::from("D:\\"),
        );
        ctx.no_eject = false;
        assert!(processor.process(&ctx).is_ok());
        assert!(mock.was_ejected());
        assert!(!mock.was_spundown());
    }

    #[test]
    fn test_tray_eject_post_processor_spindown() {
        let mock = Arc::new(MockTrayController::new());
        let processor = TrayEjectPostProcessor::new(Some(mock.clone()));
        let mut ctx = PostProcessContext::new(
            Some(PathBuf::from("test.mp4")),
            "Movie",
            PathBuf::from("D:\\"),
        );
        ctx.no_eject = true;
        ctx.spindown = true;
        assert!(processor.process(&ctx).is_ok());
        assert!(!mock.was_ejected());
        assert!(mock.was_spundown());
    }

    #[test]
    fn test_tray_eject_post_processor_autoclose_and_fallback() {
        let mock = Arc::new(MockTrayController::new());
        let processor = TrayEjectPostProcessor::new(Some(mock.clone()));
        let mut ctx = PostProcessContext::new(
            Some(PathBuf::from("test.mp4")),
            "Movie",
            PathBuf::from("D:\\"),
        );
        ctx.no_eject = false;
        ctx.eject_autoclose_secs = Some(0);

        assert!(processor.process(&ctx).is_ok());
        assert!(mock.was_ejected());
        assert!(mock.was_closed());

        let mut ctx_fallback = ctx.clone();
        ctx_fallback.dvd_path = PathBuf::from("Z:\\NonExistentOpticalDrive");
        let processor_none = TrayEjectPostProcessor::new(None);
        assert!(processor_none.process(&ctx_fallback).is_ok());

        let mut ctx_spindown = ctx_fallback.clone();
        ctx_spindown.no_eject = true;
        ctx_spindown.spindown = true;
        assert!(processor_none.process(&ctx_spindown).is_ok());
    }
}
