//! Interface Segregation Principle (ISP/SOLID): Segregated option value objects replacing monolithic `Args` dependencies.

use crate::domain::defaults::{
    DEFAULT_CODEC, DEFAULT_FILMS_DIR, DEFAULT_HWACCEL, DEFAULT_OUT_DIR, DEFAULT_PRESET,
    DEFAULT_PROFILE, DEFAULT_TV_DIR,
};
use serde::{Deserialize, Serialize};

/// Canonical rule determining whether video transcoding is active for the given engine/profile/codec flags.
pub fn resolve_effective_transcode(
    transcode_flag: bool,
    engine: &str,
    profile: &str,
    codec: &str,
) -> bool {
    let eng = engine.trim().to_ascii_lowercase();
    let is_makemkv_compress = matches!(
        eng.as_str(),
        "makemkv+ffmpeg" | "makemkv-ffmpeg" | "makemkv_ffmpeg" | "makemkv-compress"
    );
    transcode_flag
        || is_makemkv_compress
        || (!profile.eq_ignore_ascii_case("archival") && !codec.eq_ignore_ascii_case("copy"))
}

/// Segregated video codec and rate-control specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoEncodingSpec {
    pub codec: String,
    pub profile: String,
    pub preset: String,
    pub crf: Option<u8>,
    pub target_size_mb: Option<u32>,
    pub hwaccel: String,
    pub hwaccel_fallback: bool,
    pub tonemap: Option<String>,
}

impl Default for VideoEncodingSpec {
    fn default() -> Self {
        Self {
            codec: DEFAULT_CODEC.to_string(),
            profile: DEFAULT_PROFILE.to_string(),
            preset: DEFAULT_PRESET.to_string(),
            crf: None,
            target_size_mb: None,
            hwaccel: DEFAULT_HWACCEL.to_string(),
            hwaccel_fallback: false,
            tonemap: None,
        }
    }
}

/// Segregated video filter pipeline specification.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VideoFilterSpec {
    pub deinterlace: bool,
    pub deinterlace_algo: Option<String>,
    pub denoise: bool,
    pub auto_crop: bool,
    pub detelecine: bool,
}

/// Segregated audio stream selection and loudness normalization specification.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AudioEncodingSpec {
    pub all_audio: bool,
    pub normalize_audio: bool,
    pub norm_target: Option<i32>,
    pub dual_audio: bool,
    pub audio_track: Option<u32>,
    pub audio_lang: Option<String>,
    pub auto_audio_pref: Option<String>,
    pub audio_title: Option<String>,
    pub audio_downmix: Option<String>,
}

/// Segregated subtitle extraction, burn-in, and OCR specification.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SubtitleSpec {
    pub subtitles: bool,
    pub sub_lang: Option<String>,
    pub sub_format: Option<String>,
    pub sub_forced_only: bool,
    pub sub_default: bool,
    pub sub_burnin: bool,
    pub sub_external_srt: bool,
    pub ocr: bool,
    pub ocr_lang: String,
}

/// Segregated optical disc title, chapter, angle, and error-resilience specification.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DiscSelectionSpec {
    pub title_number: u32,
    pub start_chapter: Option<u32>,
    pub end_chapter: Option<u32>,
    pub split_chapters: bool,
    pub angle: Option<u32>,
    pub rip_extras: bool,
    pub sector_retries: u32,
}

/// Segregated output file and container naming specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputNamingSpec {
    pub out_dir: String,
    pub films_dir: String,
    pub tv_dir: String,
    pub explicit_output: Option<String>,
    pub mkv: bool,
    pub iso: bool,
    pub no_overwrite: bool,
}

impl OutputNamingSpec {
    /// Returns the trimmed custom films subfolder name, falling back to [`DEFAULT_FILMS_DIR`].
    pub fn effective_films_dir(&self) -> &str {
        let t = self.films_dir.trim();
        if t.is_empty() { DEFAULT_FILMS_DIR } else { t }
    }

    /// Returns the trimmed custom TV subfolder name, falling back to [`DEFAULT_TV_DIR`].
    pub fn effective_tv_dir(&self) -> &str {
        let t = self.tv_dir.trim();
        if t.is_empty() { DEFAULT_TV_DIR } else { t }
    }

    /// Returns the trimmed explicit output path override if set and non-empty.
    pub fn explicit_output_path(&self) -> Option<std::path::PathBuf> {
        self.explicit_output
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
    }
}

impl Default for OutputNamingSpec {
    fn default() -> Self {
        Self {
            out_dir: DEFAULT_OUT_DIR.to_string(),
            films_dir: DEFAULT_FILMS_DIR.to_string(),
            tv_dir: DEFAULT_TV_DIR.to_string(),
            explicit_output: None,
            mkv: false,
            iso: false,
            no_overwrite: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_segregated_specs_defaults() {
        let video = VideoEncodingSpec::default();
        assert_eq!(video.codec, DEFAULT_CODEC);
        assert_eq!(video.preset, DEFAULT_PRESET);
        assert_eq!(video.hwaccel, DEFAULT_HWACCEL);
        assert_eq!(video.crf, None);

        let filters = VideoFilterSpec::default();
        assert!(!filters.auto_crop);
        assert!(!filters.detelecine);

        let audio = AudioEncodingSpec::default();
        assert!(!audio.all_audio);

        let subs = SubtitleSpec::default();
        assert!(!subs.subtitles);

        let disc = DiscSelectionSpec::default();
        assert_eq!(disc.title_number, 0);
        assert_eq!(disc.start_chapter, None);

        let naming = OutputNamingSpec::default();
        assert_eq!(naming.out_dir, "Films");
        assert!(!naming.mkv);
        assert!(!naming.iso);
    }
}
