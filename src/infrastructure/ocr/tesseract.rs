//! Tesseract-backed [`OcrProcessor`] adapter.

use crate::domain::ports::ocr::OcrProcessor;
use crate::infrastructure::system::process::configure_silent_command;
use anyhow::{Context, Result, anyhow};
use std::path::Path;
use std::process::Command;

/// Checks whether the Tesseract OCR CLI executable is available at `tesseract_bin`.
pub fn is_tesseract_available(tesseract_bin: &str) -> bool {
    let mut cmd = Command::new(tesseract_bin);
    configure_silent_command(&mut cmd);
    cmd.arg("--version");
    crate::infrastructure::system::run_command_with_timeout(
        cmd,
        std::time::Duration::from_secs(5),
        64 * 1024,
    )
    .map(|out| out.status.success())
    .unwrap_or(false)
}

/// Tesseract-backed OCR processor implementing domain character recognition.
#[derive(Debug, Clone)]
pub struct TesseractOcrService {
    /// Path or command name of the `tesseract` executable.
    pub binary_path: String,
}

impl Default for TesseractOcrService {
    fn default() -> Self {
        Self::new("tesseract")
    }
}

impl TesseractOcrService {
    /// Creates a new `TesseractOcrService` configured with the given binary path or name.
    pub fn new(binary_path: impl Into<String>) -> Self {
        Self {
            binary_path: binary_path.into(),
        }
    }
}

impl OcrProcessor for TesseractOcrService {
    fn is_available(&self) -> bool {
        is_tesseract_available(&self.binary_path)
    }

    fn recognize_text(&self, image_path: &Path, lang: &str) -> Result<String> {
        let safe_img = crate::infrastructure::system::validate_local_media_input_path(image_path)?;
        let mut cmd = Command::new(&self.binary_path);
        configure_silent_command(&mut cmd);
        cmd.arg(&safe_img)
            .arg("stdout")
            .arg("-l")
            .arg(lang)
            .arg("--psm")
            .arg("6");
        let output = crate::infrastructure::system::run_command_with_timeout(
            cmd,
            std::time::Duration::from_secs(60),
            crate::infrastructure::system::DEFAULT_MAX_CMD_OUTPUT_BYTES,
        )
        .with_context(|| format!("Failed to execute Tesseract binary '{}'", self.binary_path))?;

        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            let err = String::from_utf8_lossy(&output.stderr);
            Err(anyhow!("Tesseract OCR failed: {}", err.trim()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tesseract_ocr_service() {
        let service = TesseractOcrService::default();
        assert_eq!(service.binary_path, "tesseract");

        let custom = TesseractOcrService::new("nonexistent-tesseract-bin");
        assert_eq!(custom.binary_path, "nonexistent-tesseract-bin");
        assert!(!custom.is_available());

        let res = custom.recognize_text(Path::new("dummy.png"), "eng");
        assert!(res.is_err());

        let cloned = custom.clone();
        assert_eq!(format!("{:?}", custom), format!("{:?}", cloned));
    }
}
