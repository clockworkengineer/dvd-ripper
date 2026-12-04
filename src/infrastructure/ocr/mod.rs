//! Subtitle OCR infrastructure including VobSub palette normalization, SubRip (`.srt`) formatting, and Tesseract execution.

pub mod clut_normalizer;
pub mod srt;
pub mod tesseract;

pub use clut_normalizer::{
    BROADCAST_STANDARD_PALETTE_HEX, clean_advanced_ocr_text, is_palette_pathological,
    normalize_vobsub_idx_palette,
};
pub use srt::{
    SrtDocument, SrtEntry, parse_vobsub_idx_timestamps, process_subtitle_ocr_sidecar,
    resolve_external_srt_path, transcribe_subtitle_images_with_ocr,
};
pub use tesseract::{TesseractOcrService, is_tesseract_available};
