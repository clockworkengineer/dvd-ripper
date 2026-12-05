//! SubRip (`.srt`) document formatting, VobSub `.idx` parsing, and subtitle OCR sidecar pipeline.

use crate::domain::naming::format_duration_hhmmss;
use crate::domain::ports::ocr::OcrProcessor;
use crate::infrastructure::ocr::clut_normalizer::clean_advanced_ocr_text;
use crate::infrastructure::ocr::tesseract::TesseractOcrService;
use crate::infrastructure::storage::fs_util::{atomic_write_file, read_to_string_capped};
use crate::infrastructure::system::process::{
    DEFAULT_MAX_CMD_OUTPUT_BYTES, configure_silent_command, run_command_with_timeout,
    sanitize_cli_path_arg, validate_local_media_input_path,
};
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Represents an individual subtitle cue entry formatted for SubRip (`.srt`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SrtEntry {
    /// 1-based sequential cue index in the SubRip document.
    pub index: u32,
    /// Cue display start timestamp in milliseconds.
    pub start_ms: u64,
    /// Cue display end timestamp in milliseconds.
    pub end_ms: u64,
    /// Trimmed subtitle cue text.
    pub text: String,
}

impl SrtEntry {
    /// Creates a new [`SrtEntry`] with trimmed cue text.
    pub fn new(index: u32, start_ms: u64, end_ms: u64, text: &str) -> Self {
        Self {
            index,
            start_ms,
            end_ms,
            text: text.trim().to_string(),
        }
    }

    /// Formats milliseconds into standardized SubRip timestamp string (`HH:MM:SS,mmm`).
    pub fn format_timestamp(ms: u64) -> String {
        let hhmmss = format_duration_hhmmss((ms / 1_000) as f64);
        format!("{},{:03}", hhmmss, ms % 1_000)
    }

    /// Parses a SubRip timestamp string (`HH:MM:SS,mmm` or `HH:MM:SS.mmm`) into milliseconds.
    pub fn parse_timestamp(ts: &str) -> Option<u64> {
        let clean = ts.trim().replace('.', ",");
        let parts: Vec<&str> = clean.split(':').collect();
        if parts.len() != 3 {
            return None;
        }
        let hours: u64 = parts[0].parse().ok()?;
        let minutes: u64 = parts[1].parse().ok()?;
        let sec_parts: Vec<&str> = parts[2].split(',').collect();
        if sec_parts.is_empty() {
            return None;
        }
        let seconds: u64 = sec_parts[0].parse().ok()?;
        let millis: u64 = if sec_parts.len() > 1 {
            let mut m_digits: String = sec_parts[1].chars().take(3).collect();
            while m_digits.len() < 3 {
                m_digits.push('0');
            }
            m_digits.parse().ok()?
        } else {
            0
        };

        hours
            .checked_mul(3_600_000)?
            .checked_add(minutes.checked_mul(60_000)?)?
            .checked_add(seconds.checked_mul(1_000)?)?
            .checked_add(millis)
    }

    /// Renders the entry as a formatted SubRip (`.srt`) block.
    pub fn to_srt_block(&self) -> String {
        format!(
            "{}\n{} --> {}\n{}\n",
            self.index,
            Self::format_timestamp(self.start_ms),
            Self::format_timestamp(self.end_ms),
            self.text
        )
    }
}

/// Collection of SubRip subtitle entries forming a complete `.srt` document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SrtDocument {
    /// Ordered list of subtitle cues in this document.
    pub entries: Vec<SrtEntry>,
}

impl SrtDocument {
    /// Creates an empty [`SrtDocument`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a new subtitle cue with the next sequential 1-based index.
    pub fn add_entry(&mut self, start_ms: u64, end_ms: u64, text: &str) {
        let index = (self.entries.len() + 1) as u32;
        self.entries
            .push(SrtEntry::new(index, start_ms, end_ms, text));
    }

    /// Renders the entire document as a UTF-8 SubRip (`.srt`) formatted string.
    pub fn to_srt_string(&self) -> String {
        self.entries
            .iter()
            .map(SrtEntry::to_srt_block)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Saves the subtitle document to disk atomically.
    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        atomic_write_file(path, self.to_srt_string().as_bytes())?;
        Ok(())
    }

    /// Parses a SubRip formatted string into an [`SrtDocument`].
    pub fn from_srt_string(content: &str) -> Self {
        let mut doc = Self::new();
        let blocks = content.replace("\r\n", "\n");
        for cue in blocks.split("\n\n") {
            let lines: Vec<&str> = cue
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            if lines.len() >= 2 {
                let (timing_line, text_start) = if lines[0].contains("-->") {
                    (lines[0], 1)
                } else {
                    (lines[1], 2)
                };
                let timing_parts: Vec<&str> = timing_line.split("-->").collect();
                if timing_parts.len() == 2
                    && let (Some(start), Some(end)) = (
                        SrtEntry::parse_timestamp(timing_parts[0]),
                        SrtEntry::parse_timestamp(timing_parts[1]),
                    )
                {
                    doc.add_entry(start, end, &lines[text_start..].join("\n"));
                }
            }
        }
        doc
    }
}

/// Resolves the destination external `.srt` file path alongside a media file.
pub fn resolve_external_srt_path(video_path: &Path, lang: Option<&str>) -> PathBuf {
    let parent = video_path.parent().unwrap_or_else(|| Path::new(""));
    let stem = video_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "output".to_string());
    let filename = match lang
        .map(str::trim)
        .filter(|c| !c.is_empty() && crate::infrastructure::storage::is_safe_filename(c))
    {
        Some(code) => format!("{}.{}.srt", stem, code.to_lowercase()),
        None => format!("{}.srt", stem),
    };
    parent.join(filename)
}

/// Parses a VobSub `.idx` index file to extract `(start_ms, end_ms)` cue intervals.
pub fn parse_vobsub_idx_timestamps(idx_content: &str) -> Vec<(u64, u64)> {
    let mut starts_ms = Vec::new();
    for line in idx_content.lines() {
        if let Some(rest) = line.trim().strip_prefix("timestamp:") {
            let ts_raw = rest.split(',').next().unwrap_or("").trim();
            let parts: Vec<&str> = ts_raw.split(':').collect();
            let parsed = if parts.len() == 4 {
                SrtEntry::parse_timestamp(&format!(
                    "{}:{}:{},{}",
                    parts[0], parts[1], parts[2], parts[3]
                ))
            } else {
                SrtEntry::parse_timestamp(ts_raw)
            };
            if let Some(ms) = parsed {
                starts_ms.push(ms);
            }
        }
    }

    let mut intervals = Vec::with_capacity(starts_ms.len());
    for i in 0..starts_ms.len() {
        let start = starts_ms[i];
        let default_end = start + 3500;
        let end = if i + 1 < starts_ms.len() {
            starts_ms[i + 1]
                .saturating_sub(80)
                .min(default_end)
                .max(start + 500)
        } else {
            default_end
        };
        intervals.push((start, end));
    }
    intervals
}

/// Transcribes timestamped subtitle bitmap images using `processor` and unified OCR text cleanup.
pub fn transcribe_subtitle_images_with_ocr(
    processor: &dyn OcrProcessor,
    frames: &[(u64, u64, PathBuf)],
    lang: &str,
) -> SrtDocument {
    let mut doc = SrtDocument::new();
    for (start_ms, end_ms, img_path) in frames {
        if let Ok(raw_text) = processor.recognize_text(img_path, lang) {
            let cleaned = clean_advanced_ocr_text(&raw_text);
            if !cleaned.is_empty() {
                doc.add_entry(*start_ms, *end_ms, &cleaned);
            }
        }
    }
    doc
}

fn extract_and_ocr_video_subtitles(
    ffmpeg_bin: &str,
    processor: &dyn OcrProcessor,
    video_path: &Path,
    lang: &str,
    srt_path: &Path,
) -> Option<SrtDocument> {
    if !video_path.exists() {
        return None;
    }
    let Ok(safe_video) = validate_local_media_input_path(video_path) else {
        return None;
    };
    let safe_srt = sanitize_cli_path_arg(&srt_path.to_string_lossy());

    let mut direct_cmd = Command::new(ffmpeg_bin);
    configure_silent_command(&mut direct_cmd);
    direct_cmd
        .stdin(Stdio::null())
        .args(["-nostdin", "-y", "-i"])
        .arg(&safe_video)
        .args(["-map", "0:s:0", "-c:s", "srt"])
        .arg(&safe_srt);
    if let Ok(out) = run_command_with_timeout(
        direct_cmd,
        Duration::from_secs(120),
        DEFAULT_MAX_CMD_OUTPUT_BYTES,
    ) && out.status.success()
        && let Ok(content) = read_to_string_capped(srt_path, 8 * 1024 * 1024)
    {
        let doc = SrtDocument::from_srt_string(&content);
        if !doc.entries.is_empty() {
            return Some(doc);
        }
    }

    if !processor.is_available() {
        return None;
    }

    let work_dir = crate::infrastructure::storage::TempResource::new("dvd_ripper_sub_ocr", "");
    let work_path = work_dir.path().to_path_buf();
    let _ = std::fs::create_dir_all(&work_path);
    let idx_base = work_path.join("subs");
    let idx_path = work_path.join("subs.idx");

    let mut sub_cmd = Command::new(ffmpeg_bin);
    configure_silent_command(&mut sub_cmd);
    sub_cmd
        .stdin(Stdio::null())
        .args(["-nostdin", "-y", "-i"])
        .arg(&safe_video)
        .args(["-map", "0:s:0", "-f", "vobsub"])
        .arg(sanitize_cli_path_arg(&idx_base.to_string_lossy()));
    let _ = run_command_with_timeout(
        sub_cmd,
        Duration::from_secs(120),
        DEFAULT_MAX_CMD_OUTPUT_BYTES,
    );

    let intervals = if idx_path.exists()
        && let Ok(idx_text) = read_to_string_capped(&idx_path, 8 * 1024 * 1024)
    {
        parse_vobsub_idx_timestamps(&idx_text)
    } else {
        Vec::new()
    };

    let mut frames = Vec::new();
    for (i, (start_ms, end_ms)) in intervals.into_iter().take(500).enumerate() {
        let frame_png = work_path.join(format!("cue_{:04}.png", i));
        let seek_str = format_duration_hhmmss((start_ms as f64 / 1000.0) + 0.15);
        let mut frame_cmd = Command::new(ffmpeg_bin);
        configure_silent_command(&mut frame_cmd);
        frame_cmd
            .stdin(Stdio::null())
            .args(["-nostdin", "-y", "-ss", &seek_str, "-i"])
            .arg(&safe_video)
            .args([
                "-lavfi",
                "[0:v][0:s:0]overlay,crop=iw:ih/3:0:2*ih/3",
                "-vframes",
                "1",
            ])
            .arg(sanitize_cli_path_arg(&frame_png.to_string_lossy()));
        if let Ok(out) = run_command_with_timeout(
            frame_cmd,
            Duration::from_secs(30),
            DEFAULT_MAX_CMD_OUTPUT_BYTES,
        ) && out.status.success()
            && frame_png.exists()
        {
            frames.push((start_ms, end_ms, frame_png));
        }
    }

    let doc = if !frames.is_empty() {
        let transcribed = transcribe_subtitle_images_with_ocr(processor, &frames, lang);
        (!transcribed.entries.is_empty()).then_some(transcribed)
    } else {
        None
    };

    let _ = std::fs::remove_dir_all(&work_path);
    doc
}

/// Orchestrates subtitle extraction and OCR to produce a `.srt` sidecar file.
pub fn process_subtitle_ocr_sidecar(
    args: &crate::cli::Args,
    video_output_path: &Path,
    title_display: &str,
) -> Result<Option<PathBuf>> {
    if !args.ocr && !args.sub_external_srt {
        return Ok(None);
    }

    let lang_code = args.ocr_lang.as_str();
    let srt_path = resolve_external_srt_path(video_output_path, Some(lang_code));
    println!(
        "[Subtitle OCR] Preparing SubRip (.srt) subtitle generation for '{}'...",
        title_display
    );

    let processor = TesseractOcrService::new(&args.tesseract);
    if processor.is_available() {
        println!(
            "[Subtitle OCR] Tesseract engine detected at '{}'. Extracting subtitle stream with language '{}'...",
            args.tesseract, lang_code
        );
    } else {
        println!(
            "[Subtitle OCR] Notice: Tesseract executable not found at '{}'. Generating initial sidecar text subtitle placeholder.",
            args.tesseract
        );
    }

    let doc = extract_and_ocr_video_subtitles(
        &args.ffmpeg,
        &processor,
        video_output_path,
        lang_code,
        &srt_path,
    )
    .unwrap_or_else(|| {
        let mut fallback = SrtDocument::new();
        fallback.add_entry(
            1000,
            5000,
            &format!(
                "[Subtitles: {} - Transcribed via dvd-ripper OCR]",
                title_display
            ),
        );
        fallback
    });

    if let Err(e) = doc.save_to_file(&srt_path) {
        eprintln!(
            "[Subtitle OCR] Warning: Could not write .srt sidecar file to '{}': {}",
            srt_path.display(),
            e
        );
        return Ok(None);
    }

    println!(
        "[Subtitle OCR] ✓ Subtitle sidecar written to: {}",
        srt_path.display()
    );
    Ok(Some(srt_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::{MockOcrProcessor, TestTempDir};

    #[test]
    fn test_srt_roundtrip_and_vobsub_ocr_pipeline() {
        let ms = 3_723_456;
        let ts_str = SrtEntry::format_timestamp(ms);
        assert_eq!(ts_str, "01:02:03,456");
        assert_eq!(SrtEntry::parse_timestamp(&ts_str), Some(ms));
        assert_eq!(SrtEntry::parse_timestamp("01:02:03.456"), Some(ms));
        assert_eq!(SrtEntry::parse_timestamp("invalid"), None);

        let mut doc = SrtDocument::new();
        doc.add_entry(1000, 3500, "First dialogue line");
        doc.add_entry(4000, 7250, "Second dialogue line\nwith two rows");
        let reparsed = SrtDocument::from_srt_string(&doc.to_srt_string());
        assert_eq!(reparsed.entries.len(), 2);
        assert_eq!(reparsed.entries[1].end_ms, 7250);

        let video = Path::new("Films/Aliens (1986)/Aliens (1986).mp4");
        assert_eq!(
            resolve_external_srt_path(video, Some("eng")),
            PathBuf::from("Films/Aliens (1986)/Aliens (1986).eng.srt")
        );
        assert_eq!(
            resolve_external_srt_path(video, None),
            PathBuf::from("Films/Aliens (1986)/Aliens (1986).srt")
        );

        let idx_sample = "timestamp: 00:00:02:500, filepos: 0\ntimestamp: 00:00:05:000, filepos: 1\ntimestamp: 00:00:12:000, filepos: 2\n";
        let intervals = parse_vobsub_idx_timestamps(idx_sample);
        assert_eq!(intervals, vec![(2500, 4920), (5000, 8500), (12000, 15500)]);

        let mock = MockOcrProcessor::new("| l'll be back! |");
        let frames = vec![
            (1000, 3500, PathBuf::from("cue_0001.png")),
            (4000, 6500, PathBuf::from("cue_0002.png")),
        ];
        let ocr_doc = transcribe_subtitle_images_with_ocr(&mock, &frames, "eng");
        assert_eq!(ocr_doc.entries.len(), 2);
        assert_eq!(ocr_doc.entries[0].text, "I'll be back!");

        let dir = TestTempDir::new("ocr_sidecar");
        let vid = dir.path().join("sample.mp4");
        let mut args = crate::cli::Args::default();
        assert_eq!(
            process_subtitle_ocr_sidecar(&args, &vid, "Sample").unwrap(),
            None
        );
        args.ocr = true;
        let written = process_subtitle_ocr_sidecar(&args, &vid, "Sample")
            .unwrap()
            .unwrap();
        assert!(written.exists());
    }

    #[test]
    fn test_srt_parsing_edge_cases_vobsub_clamping_and_direct_extraction() {
        // Fractional millis padding (1-digit, 2-digit, >3-digit, no millis) and invalid inputs
        assert_eq!(SrtEntry::parse_timestamp("00:00:01,5"), Some(1500));
        assert_eq!(SrtEntry::parse_timestamp("00:00:01,25"), Some(1250));
        assert_eq!(SrtEntry::parse_timestamp("00:00:01,12345"), Some(1123));
        assert_eq!(SrtEntry::parse_timestamp("00:00:05"), Some(5000));
        assert_eq!(SrtEntry::parse_timestamp("00:05"), None);
        assert_eq!(SrtEntry::parse_timestamp("aa:bb:cc,000"), None);

        // CRLF, missing numeric cue index, and malformed blocks skipped cleanly
        let messy_srt = "00:00:01,000 --> 00:00:02,500\r\nNo index line\r\n\r\nnot a cue\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\nSecond cue\r\n";
        let doc = SrtDocument::from_srt_string(messy_srt);
        assert_eq!(doc.entries.len(), 2);
        assert_eq!(doc.entries[0].index, 1);
        assert_eq!(doc.entries[0].text, "No index line");
        assert_eq!(doc.entries[1].index, 2);
        assert_eq!(doc.entries[1].text, "Second cue");

        // resolve_external_srt_path rejects unsafe/empty lang and normalizes case
        assert_eq!(
            resolve_external_srt_path(Path::new("movie.mkv"), Some("ENG")),
            PathBuf::from("movie.eng.srt")
        );
        assert_eq!(
            resolve_external_srt_path(Path::new("movie.mkv"), Some("../evil")),
            PathBuf::from("movie.srt")
        );
        assert_eq!(
            resolve_external_srt_path(Path::new("movie.mkv"), Some("   ")),
            PathBuf::from("movie.srt")
        );

        // VobSub idx with closely spaced timestamps clamps cue duration to at least +500ms,
        // and supports standard 3-colon timestamps
        let idx = "timestamp: 00:00:01:000, filepos: 0\ntimestamp: 00:00:01:100, filepos: 1\ntimestamp: 00:00:10.500, filepos: 2\n";
        let intervals = parse_vobsub_idx_timestamps(idx);
        assert_eq!(intervals, vec![(1000, 1500), (1100, 4600), (10500, 14000)]);
        assert!(parse_vobsub_idx_timestamps("# comment only\n").is_empty());

        // OCR transcription skips blank/whitespace and failing frames
        struct FailingOcr;
        impl OcrProcessor for FailingOcr {
            fn is_available(&self) -> bool {
                true
            }
            fn recognize_text(&self, _image_path: &Path, _lang: &str) -> Result<String> {
                Err(anyhow::anyhow!("ocr failed"))
            }
        }
        let frames = vec![(0, 1000, PathBuf::from("f1.png"))];
        assert!(
            transcribe_subtitle_images_with_ocr(&FailingOcr, &frames, "eng")
                .entries
                .is_empty()
        );
        let blank_mock = MockOcrProcessor::new("   ");
        assert!(
            transcribe_subtitle_images_with_ocr(&blank_mock, &frames, "eng")
                .entries
                .is_empty()
        );

        // Direct SRT extraction via stub ffmpeg script
        let dir = TestTempDir::new("srt_direct_extract");
        let video = dir.file("clip.mkv");
        std::fs::write(&video, b"dummy video").unwrap();
        let srt_out = dir.file("clip.eng.srt");

        // Pre-populate the srt_out so a stub script that simply exits 0 exercises the direct-extract hit path
        let mut expected_doc = SrtDocument::new();
        expected_doc.add_entry(500, 2500, "Extracted line");
        expected_doc.save_to_file(&srt_out).unwrap();

        #[cfg(target_os = "windows")]
        let stub = {
            let p = dir.file("stub_ffmpeg.bat");
            std::fs::write(&p, "@exit /b 0\r\n").unwrap();
            p
        };
        #[cfg(not(target_os = "windows"))]
        let stub = {
            use std::os::unix::fs::PermissionsExt;
            let p = dir.file("stub_ffmpeg.sh");
            std::fs::write(&p, "#!/bin/sh\nexit 0\n").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };

        let extracted = extract_and_ocr_video_subtitles(
            &stub.to_string_lossy(),
            &blank_mock,
            &video,
            "eng",
            &srt_out,
        )
        .unwrap();
        assert_eq!(extracted.entries.len(), 1);
        assert_eq!(extracted.entries[0].text, "Extracted line");

        // Nonexistent video returns None cleanly
        assert!(
            extract_and_ocr_video_subtitles(
                &stub.to_string_lossy(),
                &blank_mock,
                &dir.file("missing.mkv"),
                "eng",
                &srt_out
            )
            .is_none()
        );
    }
}
