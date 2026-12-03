# Subtitle Extraction & Optical Character Recognition (OCR) Guide - `dvd-ripper`

`dvd-ripper` supports extracting embedded DVD bitmap subtitles (`dvdsub` / VobSub) and transcribing them into universal UTF-8 SubRip (`.srt`) sidecar files using **Tesseract OCR**.

---

## 1. Why OCR Subtitles? (Bitmap vs. Text Subtitles)

Standard optical DVDs store subtitles as compressed 2-bit or 4-bit graphical bitmap overlays multiplexed into the MPEG-2 stream (`dvdsub` / VobSub).

### The Direct-Play Problem
When streaming media containing `dvdsub` bitmap tracks to smart TVs, Apple TV, Chromecast, or web browsers via **Plex**, **Jellyfin**, or **Emby**:
1. Many client players cannot render `dvdsub` bitmaps natively.
2. The media server must transcode the video in real time to burn the bitmap images into every frame.
3. This wastes CPU/GPU power and degrades video quality.

### The OCR Solution
Enabling `--ocr` (or `--sub-external-srt`) runs [`process_subtitle_ocr_sidecar`](../src/infrastructure/ocr/srt.rs) to produce a clean UTF-8 `.srt` sidecar alongside the ripped video:
- **Direct Play**: Supported natively by virtually all clients with zero server transcoding.
- **Customizable Styling**: Viewers can adjust font size, color, and position.
- **Searchable Text**: Subtitles remain plain text for indexing and archiving.

---

## 2. Prerequisites & Tesseract Installation

Install Tesseract OCR on the host system:

### Windows
```powershell
# Using Winget (Recommended)
winget install UB-Mannheim.TesseractOCR

# Or Chocolatey
choco install tesseract
```
*Default installation path: `C:\Program Files\Tesseract-OCR\tesseract.exe`.*

### Linux (Ubuntu / Debian / Unraid)
```bash
sudo apt-get update
sudo apt-get install -y tesseract-ocr tesseract-ocr-eng
```

### macOS
```bash
brew install tesseract
```

---

## 3. CLI & TOML Configuration

### 3.1 Command-Line Flags
| Flag | Description | Default |
|---|---|---|
| `--ocr` | Enable Tesseract OCR transcription from DVD bitmap overlays to `.srt`. | `false` |
| `--ocr-lang <CODE>` | Tesseract language code (`eng`, `fra`, `spa`, `deu`, etc.). | `"eng"` |
| `--tesseract <PATH>` | Path to the Tesseract executable if not on `PATH`. | `"tesseract"` |
| `--sub-external-srt` | Save subtitles as an external sidecar file (`<Title>.<lang>.srt`). | `false` |
| `--sub-forced-only` | Map only forced subtitle tracks during transcoding. | `false` |

### 3.2 TOML Configuration (`dvd-ripper.toml`)
```toml
# Enable OCR subtitle extraction
ocr = true
ocr_lang = "eng"
tesseract = "C:\\Program Files\\Tesseract-OCR\\tesseract.exe"

# Write external .srt sidecar alongside video
sub_external_srt = true
```

---

## 4. Usage Workflows & Examples

### 4.1 Ripping a Movie with an English `.srt` Sidecar
```bash
dvd-ripper --cli D:\ --search "The Matrix" --ocr --ocr-lang eng --sub-external-srt
```
**Output Artifacts**:
```text
Films/The Matrix (1999)/
├── The Matrix (1999).mp4
└── The Matrix (1999).eng.srt
```

### 4.2 Multi-Language OCR
Ensure the matching Tesseract traineddata pack (e.g., `tesseract-ocr-fra`) is installed:
```bash
dvd-ripper --cli /dev/sr0 --ocr --ocr-lang fra --sub-external-srt
```

### 4.3 Forced Subtitles Only
For films with sporadic foreign-language dialogue:
```bash
dvd-ripper --cli D:\ --ocr --sub-forced-only --sub-external-srt
```

---

## 5. Clean Architecture & Pipeline Modules

Subtitle extraction and OCR are separated cleanly across domain ports, infrastructure adapters, and test doubles:

```mermaid
classDiagram
    class OcrProcessor {
        <<trait (DIP Port)>>
        +is_available() bool
        +recognize_text(image_path: &Path, lang: &str) Result~String~
    }
    class TesseractOcrService {
        <<Infrastructure Adapter>>
        +binary_path: String
        +is_available() bool
        +recognize_text(image_path: &Path, lang: &str) Result~String~
    }
    class MockOcrProcessor {
        <<Test Double>>
        +is_available() bool
        +recognize_text(image_path: &Path, lang: &str) Result~String~
    }

    OcrProcessor <|.. TesseractOcrService
    OcrProcessor <|.. MockOcrProcessor
```

- **Domain Port** ([`src/domain/ports/ocr.rs`](../src/domain/ports/ocr.rs)): Defines the `OcrProcessor` trait (`is_available` and `recognize_text`).
- **Tesseract Adapter** ([`src/infrastructure/ocr/tesseract.rs`](../src/infrastructure/ocr/tesseract.rs)): `TesseractOcrService` checks availability (`tesseract --version`) and invokes `tesseract <image_path> stdout -l <lang> --psm 6` for single-block subtitle recognition.
- **SRT / VobSub Sidecar Pipeline** ([`src/infrastructure/ocr/srt.rs`](../src/infrastructure/ocr/srt.rs)): Owns `SrtEntry`, `SrtDocument`, `resolve_external_srt_path`, `parse_vobsub_idx_timestamps`, `transcribe_subtitle_images_with_ocr`, and `process_subtitle_ocr_sidecar`:
  1. First attempts direct text-subtitle extraction via FFmpeg (`-map 0:s:0 -c:s srt`).
  2. If the stream is bitmap-based and `processor.is_available()` is true, extracts a VobSub `.idx` timing index via FFmpeg (`-map 0:s:0 -f vobsub`), renders up to 500 cue frames via `[0:v][0:s:0]overlay,crop=iw:ih/3:0:2*ih/3` into an RAII temporary directory, transcribes each PNG with `OcrProcessor::recognize_text`, cleans text with `clean_advanced_ocr_text`, and writes `<stem>.<lang>.srt` atomically.
  3. If Tesseract is unavailable or no cues can be extracted, writes an initial placeholder `.srt` sidecar.
- **Test Doubles** ([`src/domain/ports/testing.rs`](../src/domain/ports/testing.rs)): Provides `MockOcrProcessor` for offline unit testing without spawning external binaries.

---

## 6. Subtitle Palette (CLUT) Normalizer & OCR Text Cleaner

[`src/infrastructure/ocr/clut_normalizer.rs`](../src/infrastructure/ocr/clut_normalizer.rs) provides two utilities:

### 6.1 Advanced OCR Text Cleaner (`clean_advanced_ocr_text`) — *Active in Pipeline*
Called automatically by `transcribe_subtitle_images_with_ocr` in [`srt.rs`](../src/infrastructure/ocr/srt.rs) on every recognized subtitle cue:
- Pronoun disambiguation (` | ` → ` I `, ` l ` → ` I `, `|'` → `I'`, `l'm` → `I'm`, `l'll` → `I'll`, `l've` → `I've`, `l'd` → `I'd`, leading `l ` → `I `).
- Unicode smart quotes normalized to straight ASCII `"` and `'`.
- Double-hyphens normalized to em-dashes (`--` → `—`).
- Common digit/letter misreads fixed (` 0f ` → ` of `, ` 0n ` → ` on `).
- Stray leading/trailing scan artifacts (`|`, `~`, `_`) stripped.

### 6.2 VobSub CLUT Palette Normalizer (`normalize_vobsub_idx_palette`) — *Library Utility*
Commercial DVDs occasionally ship broken or low-contrast 16-color RGB Color Lookup Tables (CLUT) in VobSub `.idx` descriptors. `clut_normalizer.rs` implements and unit-tests:
- `is_palette_pathological`: flags palettes with fewer than 4 entries, all-identical colors, or luminance contrast (`max_lum - min_lum`) below `60`.
- `normalize_vobsub_idx_palette`: replaces missing or pathological `palette:` lines with `BROADCAST_STANDARD_PALETTE_HEX` (Color 0 `#000000`, Color 1 `#ffffff`, Color 2 `#101010`, Color 3 `#808080`, etc.).

> **Status Note**: `normalize_vobsub_idx_palette` is exported as a tested library utility in `infrastructure::ocr`; the built-in `extract_and_ocr_video_subtitles` flow in `srt.rs` currently renders bitmap cues directly from the video container via FFmpeg overlay rather than rewriting the extracted `.idx` palette.
