//! Interface Segregation Principle (ISP/SOLID): Segregated option value objects and strongly typed
//! domain enums replacing raw magic strings across encoding, filtering, container, and engine APIs.

use crate::domain::defaults::{
    DEFAULT_CODEC, DEFAULT_FILMS_DIR, DEFAULT_HWACCEL, DEFAULT_OCR_LANG, DEFAULT_OUT_DIR,
    DEFAULT_PRESET, DEFAULT_PROFILE, DEFAULT_SECTOR_RETRIES, DEFAULT_TV_DIR,
};
use crate::domain::entities::error::DvdError;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Strongly typed video codec identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum VideoCodec {
    /// H.264 / AVC (`libx264` or hardware equivalent).
    #[default]
    #[serde(alias = "x264", alias = "avc")]
    H264,
    /// H.265 / HEVC (`libx265` or hardware equivalent).
    #[serde(alias = "h265", alias = "x265")]
    Hevc,
    /// AV1 (`libsvtav1` / `libaom-av1` or hardware equivalent).
    Av1,
    /// Lossless MPEG-2 stream copy / passthrough.
    Mpeg2,
    /// Lossless video stream copy (`-c:v copy`).
    Copy,
}

impl VideoCodec {
    /// Returns the canonical lowercase CLI/config string identifier.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::Hevc => "hevc",
            Self::Av1 => "av1",
            Self::Mpeg2 => "mpeg2",
            Self::Copy => "copy",
        }
    }
}

impl fmt::Display for VideoCodec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for VideoCodec {
    type Err = DvdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "h264" | "x264" | "avc" => Ok(Self::H264),
            "hevc" | "h265" | "x265" => Ok(Self::Hevc),
            "av1" => Ok(Self::Av1),
            "mpeg2" => Ok(Self::Mpeg2),
            "copy" => Ok(Self::Copy),
            other => Err(DvdError::Config(format!("Unknown video codec '{}'", other))),
        }
    }
}

/// Strongly typed transcoding quality/compatibility profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum TranscodeProfile {
    /// Balanced general-purpose H.264/HEVC encoding.
    #[default]
    Standard,
    /// Lossless stream copy preserving original MPEG-2/BDMV bitstreams.
    Archival,
    /// Direct-play optimized preset for Plex, Jellyfin, and Emby clients.
    Plex,
    /// Compact 720p mobile/tablet preset.
    Mobile,
}

impl TranscodeProfile {
    /// Returns the canonical lowercase CLI/config string identifier.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Archival => "archival",
            Self::Plex => "plex",
            Self::Mobile => "mobile",
        }
    }
}

impl fmt::Display for TranscodeProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for TranscodeProfile {
    type Err = DvdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "standard" => Ok(Self::Standard),
            "archival" => Ok(Self::Archival),
            "plex" => Ok(Self::Plex),
            "mobile" => Ok(Self::Mobile),
            other => Err(DvdError::Config(format!(
                "Unknown transcode profile '{}'",
                other
            ))),
        }
    }
}

/// Strongly typed hardware acceleration backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum HwAccel {
    /// Pure CPU software encoding (`"copy"` / `"none"`).
    #[default]
    #[serde(alias = "copy")]
    None,
    /// NVIDIA NVENC GPU encoder.
    Nvenc,
    /// Intel Quick Sync Video (QSV) encoder.
    Qsv,
    /// Linux VA-API GPU encoder.
    Vaapi,
    /// Embedded Linux V4L2 M2M hardware encoder (e.g. Raspberry Pi).
    #[serde(alias = "v4l2")]
    V4l2M2m,
}

impl HwAccel {
    /// Returns the canonical lowercase CLI/config string identifier.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::None => "copy",
            Self::Nvenc => "nvenc",
            Self::Qsv => "qsv",
            Self::Vaapi => "vaapi",
            Self::V4l2M2m => "v4l2m2m",
        }
    }
}

impl fmt::Display for HwAccel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for HwAccel {
    type Err = DvdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "none" | "copy" | "cpu" | "sw" => Ok(Self::None),
            "nvenc" => Ok(Self::Nvenc),
            "qsv" => Ok(Self::Qsv),
            "vaapi" => Ok(Self::Vaapi),
            "v4l2" | "v4l2m2m" => Ok(Self::V4l2M2m),
            other => Err(DvdError::Config(format!(
                "Unknown hardware acceleration backend '{}'",
                other
            ))),
        }
    }
}

/// Strongly typed HDR-to-SDR tone-mapping curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum TonemapCurve {
    /// Smooth Mobius curve (default).
    #[default]
    Mobius,
    /// Filmic Hable (Uncharted 2) tone-mapping curve.
    Hable,
    /// Classic Reinhard tone-mapping curve.
    Reinhard,
}

impl TonemapCurve {
    /// Returns the FFmpeg `tonemap=` curve name.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Mobius => "mobius",
            Self::Hable => "hable",
            Self::Reinhard => "reinhard",
        }
    }
}

impl fmt::Display for TonemapCurve {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for TonemapCurve {
    type Err = DvdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "mobius" => Ok(Self::Mobius),
            "hable" => Ok(Self::Hable),
            "reinhard" => Ok(Self::Reinhard),
            other => Err(DvdError::Config(format!(
                "Unknown tonemap curve '{}'",
                other
            ))),
        }
    }
}

/// Strongly typed video deinterlacing filter algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum DeinterlaceAlgorithm {
    /// Bob Weaver Deinterlacing Filter (`bwdif`, default).
    #[default]
    Bwdif,
    /// Yet Another Deinterlacing Filter (`yadif`).
    Yadif,
    /// Weston 3-Field Deinterlacing Filter (`w3fdif`).
    W3fdif,
}

impl DeinterlaceAlgorithm {
    /// Returns the canonical lowercase algorithm name.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Bwdif => "bwdif",
            Self::Yadif => "yadif",
            Self::W3fdif => "w3fdif",
        }
    }
}

impl fmt::Display for DeinterlaceAlgorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DeinterlaceAlgorithm {
    type Err = DvdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bwdif" => Ok(Self::Bwdif),
            "yadif" => Ok(Self::Yadif),
            "w3fdif" => Ok(Self::W3fdif),
            other => Err(DvdError::Config(format!(
                "Unknown deinterlace algorithm '{}'",
                other
            ))),
        }
    }
}

/// Strongly typed multi-channel audio downmix matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum AudioDownmix {
    /// Standard 2.0 stereo downmix.
    #[default]
    Stereo,
    /// Single-channel mono downmix.
    Mono,
    /// Dolby Pro Logic matrix stereo downmix.
    #[serde(alias = "dolbylogic", alias = "dolphylogic")]
    DolbyProLogic,
    /// Headphone-weighted stereo downmix.
    Headphone,
}

impl AudioDownmix {
    /// Returns the canonical lowercase downmix identifier.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Stereo => "stereo",
            Self::Mono => "mono",
            Self::DolbyProLogic => "dolbyprologic",
            Self::Headphone => "headphone",
        }
    }
}

impl fmt::Display for AudioDownmix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AudioDownmix {
    type Err = DvdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "stereo" => Ok(Self::Stereo),
            "mono" => Ok(Self::Mono),
            "dolbyprologic" | "dolbylogic" | "dolphylogic" => Ok(Self::DolbyProLogic),
            "headphone" => Ok(Self::Headphone),
            other => Err(DvdError::Config(format!(
                "Unknown audio downmix mode '{}'",
                other
            ))),
        }
    }
}

/// Strongly typed subtitle stream codec format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum SubtitleFormat {
    /// Native bitmap DVD subtitle passthrough (`dvdsub` / `copy`).
    #[default]
    DvdSub,
    /// SubRip UTF-8 text subtitle (`srt` / `subrip`).
    #[serde(alias = "srt")]
    SubRip,
}

impl SubtitleFormat {
    /// Returns the canonical subtitle format identifier.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::DvdSub => "dvdsub",
            Self::SubRip => "srt",
        }
    }
}

impl fmt::Display for SubtitleFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SubtitleFormat {
    type Err = DvdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "dvdsub" | "vobsub" | "copy" => Ok(Self::DvdSub),
            "srt" | "subrip" | "mov_text" => Ok(Self::SubRip),
            other => Err(DvdError::Config(format!(
                "Unknown subtitle format '{}'",
                other
            ))),
        }
    }
}

/// Strongly typed output media container format (mutually exclusive MP4, MKV, or ISO).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum ContainerFormat {
    /// MPEG-4 container (`.mp4` when transcoding, `.mpg` when stream-copying).
    #[default]
    Mp4,
    /// Matroska container (`.mkv`) with native VobSub/PGS/chapter support.
    Mkv,
    /// Raw 1:1 optical disc image (`.iso`).
    Iso,
}

impl ContainerFormat {
    /// Returns the file extension (without leading dot).
    #[must_use]
    pub const fn extension(&self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::Iso => "iso",
        }
    }
}

impl fmt::Display for ContainerFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.extension())
    }
}

impl FromStr for ContainerFormat {
    type Err = DvdError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "mp4" | "mpg" => Ok(Self::Mp4),
            "mkv" | "matroska" => Ok(Self::Mkv),
            "iso" => Ok(Self::Iso),
            other => Err(DvdError::Config(format!(
                "Unknown container format '{}'",
                other
            ))),
        }
    }
}

/// Strongly typed optical ripping / transcoding engine selection.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum RipEngine {
    /// Format-aware automatic engine selection and fallback cascade.
    #[default]
    Auto,
    /// Direct FFmpeg `dvdvideo` demuxer / audio CD ripper.
    Ffmpeg,
    /// Native pure-Rust IFO/VOB sector extractor + FFmpeg muxer.
    #[serde(alias = "native_ifo")]
    NativeIfo,
    /// HandBrakeCLI transcoding engine.
    #[serde(alias = "hb")]
    HandBrake,
    /// MakeMKV lossless decryption & remuxing engine.
    #[serde(alias = "mkv")]
    MakeMkv,
    /// Hybrid MakeMKV decryption + FFmpeg compression pipeline.
    #[serde(
        rename = "makemkv+ffmpeg",
        alias = "makemkv-ffmpeg",
        alias = "makemkv_ffmpeg"
    )]
    MakeMkvFfmpeg,
    /// Caller-registered custom engine identifier in `TranscoderRegistry`.
    Custom(String),
}

impl RipEngine {
    /// Returns the canonical engine identifier string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Auto => "auto",
            Self::Ffmpeg => "ffmpeg",
            Self::NativeIfo => "native",
            Self::HandBrake => "handbrake",
            Self::MakeMkv => "makemkv",
            Self::MakeMkvFfmpeg => "makemkv+ffmpeg",
            Self::Custom(name) => name.as_str(),
        }
    }
}

impl fmt::Display for RipEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for RipEngine {
    type Err = std::convert::Infallible;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let lower = s.trim().to_ascii_lowercase();
        Ok(match lower.as_str() {
            "" | "auto" => Self::Auto,
            "ffmpeg" => Self::Ffmpeg,
            "native" | "native_ifo" | "native-ifo" => Self::NativeIfo,
            "handbrake" | "hb" | "handbrakecli" => Self::HandBrake,
            "makemkv" | "mkv" | "makemkvcon" => Self::MakeMkv,
            "makemkv+ffmpeg" | "makemkv-ffmpeg" | "makemkv_ffmpeg" | "makemkv-compress" => {
                Self::MakeMkvFfmpeg
            }
            _ => Self::Custom(s.trim().to_string()),
        })
    }
}

/// Canonical rule determining whether video transcoding is active for the given engine/profile/codec flags.
#[must_use]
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
    /// Target video codec identifier (`h264`, `hevc`, `av1`, `copy`).
    pub codec: String,
    /// Encoding profile (`standard`, `archival`, `plex`, `mobile`).
    pub profile: String,
    /// Encoder speed/compression preset (e.g., `fast`, `medium`, `slow`).
    pub preset: String,
    /// Optional Constant Rate Factor (`0..=51`).
    pub crf: Option<u8>,
    /// Optional target output file size in MiB for average-bitrate calculation.
    pub target_size_mb: Option<u32>,
    /// Hardware acceleration backend (`copy`, `nvenc`, `qsv`, `vaapi`, `v4l2m2m`).
    pub hwaccel: String,
    /// Whether to automatically fall back to CPU encoding if GPU initialization fails.
    pub hwaccel_fallback: bool,
    /// Optional HDR-to-SDR tonemap curve (`mobius`, `hable`, `reinhard`).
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
    /// Enable motion-adaptive deinterlacing.
    pub deinterlace: bool,
    /// Optional deinterlacing algorithm (`bwdif`, `yadif`, `w3fdif`).
    pub deinterlace_algo: Option<String>,
    /// Enable spatial-temporal denoising (`hqdn3d`).
    pub denoise: bool,
    /// Enable 3-point black-bar auto-cropping (`cropdetect`).
    pub auto_crop: bool,
    /// Enable 3:2 pulldown inverse telecine (`fieldmatch,yadif,decimate`).
    pub detelecine: bool,
}

/// Segregated audio stream selection and loudness normalization specification.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AudioEncodingSpec {
    /// Preserve all audio tracks from the source title.
    pub all_audio: bool,
    /// Enable EBU R128 loudness normalization (`loudnorm`).
    pub normalize_audio: bool,
    /// Optional EBU R128 integrated loudness target in LUFS (defaults to `-23`).
    pub norm_target: Option<i32>,
    /// Output both normalized stereo AAC and surround passthrough tracks.
    pub dual_audio: bool,
    /// Optional 1-based explicit audio track index.
    pub audio_track: Option<u32>,
    /// Optional preferred ISO-639 audio language code.
    pub audio_lang: Option<String>,
    /// Optional comma-separated ranked language preference list.
    pub auto_audio_pref: Option<String>,
    /// Optional custom metadata title applied to the primary audio stream.
    pub audio_title: Option<String>,
    /// Optional downmix matrix (`stereo`, `mono`, `dolbyprologic`, `headphone`).
    pub audio_downmix: Option<String>,
}

/// Segregated subtitle extraction, burn-in, and OCR specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubtitleSpec {
    /// Include subtitle streams in the output container.
    pub subtitles: bool,
    /// Optional ISO-639 subtitle language code filter.
    pub sub_lang: Option<String>,
    /// Optional subtitle codec format (`dvdsub`, `srt`).
    pub sub_format: Option<String>,
    /// Include only forced/foreign-dialogue subtitle tracks.
    pub sub_forced_only: bool,
    /// Mark the primary subtitle stream with the `default` disposition flag.
    pub sub_default: bool,
    /// Burn subtitles into the video track during transcoding.
    pub sub_burnin: bool,
    /// Extract subtitles as an external `.srt` sidecar file.
    pub sub_external_srt: bool,
    /// Enable Tesseract bitmap-to-SRT OCR sidecar generation.
    pub ocr: bool,
    /// ISO-639-2 Tesseract OCR language code (defaults to `"eng"`).
    pub ocr_lang: String,
}

impl Default for SubtitleSpec {
    fn default() -> Self {
        Self {
            subtitles: false,
            sub_lang: None,
            sub_format: None,
            sub_forced_only: false,
            sub_default: false,
            sub_burnin: false,
            sub_external_srt: false,
            ocr: false,
            ocr_lang: DEFAULT_OCR_LANG.to_string(),
        }
    }
}

/// Segregated optical disc title, chapter, angle, and error-resilience specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscSelectionSpec {
    /// 1-based title track number (`0` selects automatically).
    pub title_number: u32,
    /// Optional 1-based inclusive starting chapter.
    pub start_chapter: Option<u32>,
    /// Optional 1-based inclusive ending chapter.
    pub end_chapter: Option<u32>,
    /// Split each chapter into its own output file.
    pub split_chapters: bool,
    /// Optional 1-based DVD multi-angle index.
    pub angle: Option<u32>,
    /// Rip classified bonus features / extras alongside the main feature.
    pub rip_extras: bool,
    /// Number of sector-level read retries on scratched optical media (defaults to `2`).
    pub sector_retries: u32,
}

impl Default for DiscSelectionSpec {
    fn default() -> Self {
        Self {
            title_number: 0,
            start_chapter: None,
            end_chapter: None,
            split_chapters: false,
            angle: None,
            rip_extras: false,
            sector_retries: DEFAULT_SECTOR_RETRIES,
        }
    }
}

/// Segregated output file and container naming specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputNamingSpec {
    /// Base destination directory for ripped media.
    pub out_dir: String,
    /// Subfolder name for movie/film rips.
    pub films_dir: String,
    /// Subfolder name for TV series rips.
    pub tv_dir: String,
    /// Optional explicit output file path override.
    pub explicit_output: Option<String>,
    /// Emit Matroska (`.mkv`) containers.
    pub mkv: bool,
    /// Emit 1:1 raw optical disc images (`.iso`).
    pub iso: bool,
    /// Auto-append `_1`, `_2`, ... rather than overwriting existing files.
    pub no_overwrite: bool,
}

impl OutputNamingSpec {
    /// Returns the trimmed custom films subfolder name, falling back to [`DEFAULT_FILMS_DIR`].
    #[must_use]
    pub fn effective_films_dir(&self) -> &str {
        let t = self.films_dir.trim();
        if t.is_empty() { DEFAULT_FILMS_DIR } else { t }
    }

    /// Returns the trimmed custom TV subfolder name, falling back to [`DEFAULT_TV_DIR`].
    #[must_use]
    pub fn effective_tv_dir(&self) -> &str {
        let t = self.tv_dir.trim();
        if t.is_empty() { DEFAULT_TV_DIR } else { t }
    }

    /// Returns the trimmed explicit output path override if set and non-empty.
    #[must_use]
    pub fn explicit_output_path(&self) -> Option<std::path::PathBuf> {
        self.explicit_output
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
    }

    /// Resolves the mutually exclusive [`ContainerFormat`] (`Iso` > `Mkv` > `Mp4`).
    #[must_use]
    pub const fn container_format(&self) -> ContainerFormat {
        if self.iso {
            ContainerFormat::Iso
        } else if self.mkv {
            ContainerFormat::Mkv
        } else {
            ContainerFormat::Mp4
        }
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
        assert_eq!(subs.ocr_lang, DEFAULT_OCR_LANG);

        let disc = DiscSelectionSpec::default();
        assert_eq!(disc.title_number, 0);
        assert_eq!(disc.start_chapter, None);
        assert_eq!(disc.sector_retries, DEFAULT_SECTOR_RETRIES);

        let naming = OutputNamingSpec::default();
        assert_eq!(naming.out_dir, "Films");
        assert!(!naming.mkv);
        assert!(!naming.iso);
        assert_eq!(naming.container_format(), ContainerFormat::Mp4);
    }

    #[test]
    fn test_typed_domain_option_enums_roundtrip() {
        assert_eq!("hevc".parse::<VideoCodec>().unwrap(), VideoCodec::Hevc);
        assert_eq!("x264".parse::<VideoCodec>().unwrap(), VideoCodec::H264);
        assert!("bogus".parse::<VideoCodec>().is_err());

        assert_eq!(
            "archival".parse::<TranscodeProfile>().unwrap(),
            TranscodeProfile::Archival
        );
        assert_eq!("nvenc".parse::<HwAccel>().unwrap(), HwAccel::Nvenc);
        assert_eq!("v4l2".parse::<HwAccel>().unwrap(), HwAccel::V4l2M2m);
        assert_eq!(
            "hable".parse::<TonemapCurve>().unwrap(),
            TonemapCurve::Hable
        );
        assert_eq!(
            "bwdif".parse::<DeinterlaceAlgorithm>().unwrap(),
            DeinterlaceAlgorithm::Bwdif
        );
        assert_eq!(
            "dolbyprologic".parse::<AudioDownmix>().unwrap(),
            AudioDownmix::DolbyProLogic
        );
        assert_eq!(
            "dolphylogic".parse::<AudioDownmix>().unwrap(),
            AudioDownmix::DolbyProLogic
        );
        assert_eq!(
            "srt".parse::<SubtitleFormat>().unwrap(),
            SubtitleFormat::SubRip
        );
        assert_eq!(
            "mkv".parse::<ContainerFormat>().unwrap(),
            ContainerFormat::Mkv
        );
        assert_eq!(
            "makemkv+ffmpeg".parse::<RipEngine>().unwrap(),
            RipEngine::MakeMkvFfmpeg
        );
        assert_eq!(
            "custom-engine".parse::<RipEngine>().unwrap(),
            RipEngine::Custom("custom-engine".to_string())
        );
    }

    #[test]
    fn test_all_option_enums_display_as_str_aliases_and_errors() {
        // VideoCodec
        for (input, expected, canonical) in [
            ("h264", VideoCodec::H264, "h264"),
            (" X264 ", VideoCodec::H264, "h264"),
            ("AVC", VideoCodec::H264, "h264"),
            ("hevc", VideoCodec::Hevc, "hevc"),
            ("h265", VideoCodec::Hevc, "hevc"),
            ("x265", VideoCodec::Hevc, "hevc"),
            ("av1", VideoCodec::Av1, "av1"),
            ("mpeg2", VideoCodec::Mpeg2, "mpeg2"),
            ("copy", VideoCodec::Copy, "copy"),
        ] {
            let parsed: VideoCodec = input.parse().unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), canonical);
            assert_eq!(parsed.to_string(), canonical);
        }
        assert!(matches!(
            "vp9".parse::<VideoCodec>(),
            Err(DvdError::Config(_))
        ));

        // TranscodeProfile
        for (input, expected, canonical) in [
            ("standard", TranscodeProfile::Standard, "standard"),
            ("ARCHIVAL", TranscodeProfile::Archival, "archival"),
            ("plex", TranscodeProfile::Plex, "plex"),
            ("mobile", TranscodeProfile::Mobile, "mobile"),
        ] {
            let parsed: TranscodeProfile = input.parse().unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), canonical);
            assert_eq!(parsed.to_string(), canonical);
        }
        assert!(matches!(
            "cinema".parse::<TranscodeProfile>(),
            Err(DvdError::Config(_))
        ));

        // HwAccel
        for (input, expected, canonical) in [
            ("", HwAccel::None, "copy"),
            ("none", HwAccel::None, "copy"),
            ("copy", HwAccel::None, "copy"),
            ("cpu", HwAccel::None, "copy"),
            ("sw", HwAccel::None, "copy"),
            ("nvenc", HwAccel::Nvenc, "nvenc"),
            ("qsv", HwAccel::Qsv, "qsv"),
            ("vaapi", HwAccel::Vaapi, "vaapi"),
            ("v4l2", HwAccel::V4l2M2m, "v4l2m2m"),
            ("v4l2m2m", HwAccel::V4l2M2m, "v4l2m2m"),
        ] {
            let parsed: HwAccel = input.parse().unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), canonical);
            assert_eq!(parsed.to_string(), canonical);
        }
        assert!(matches!(
            "cuda".parse::<HwAccel>(),
            Err(DvdError::Config(_))
        ));

        // TonemapCurve
        for (input, expected, canonical) in [
            ("mobius", TonemapCurve::Mobius, "mobius"),
            ("hable", TonemapCurve::Hable, "hable"),
            ("reinhard", TonemapCurve::Reinhard, "reinhard"),
        ] {
            let parsed: TonemapCurve = input.parse().unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), canonical);
            assert_eq!(parsed.to_string(), canonical);
        }
        assert!(matches!(
            "linear".parse::<TonemapCurve>(),
            Err(DvdError::Config(_))
        ));

        // DeinterlaceAlgorithm
        for (input, expected, canonical) in [
            ("bwdif", DeinterlaceAlgorithm::Bwdif, "bwdif"),
            ("yadif", DeinterlaceAlgorithm::Yadif, "yadif"),
            ("w3fdif", DeinterlaceAlgorithm::W3fdif, "w3fdif"),
        ] {
            let parsed: DeinterlaceAlgorithm = input.parse().unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), canonical);
            assert_eq!(parsed.to_string(), canonical);
        }
        assert!(matches!(
            "bob".parse::<DeinterlaceAlgorithm>(),
            Err(DvdError::Config(_))
        ));

        // AudioDownmix
        for (input, expected, canonical) in [
            ("stereo", AudioDownmix::Stereo, "stereo"),
            ("mono", AudioDownmix::Mono, "mono"),
            (
                "dolbyprologic",
                AudioDownmix::DolbyProLogic,
                "dolbyprologic",
            ),
            ("dolbylogic", AudioDownmix::DolbyProLogic, "dolbyprologic"),
            ("dolphylogic", AudioDownmix::DolbyProLogic, "dolbyprologic"),
            ("headphone", AudioDownmix::Headphone, "headphone"),
        ] {
            let parsed: AudioDownmix = input.parse().unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), canonical);
            assert_eq!(parsed.to_string(), canonical);
        }
        assert!(matches!(
            "7.1".parse::<AudioDownmix>(),
            Err(DvdError::Config(_))
        ));

        // SubtitleFormat
        for (input, expected, canonical) in [
            ("dvdsub", SubtitleFormat::DvdSub, "dvdsub"),
            ("vobsub", SubtitleFormat::DvdSub, "dvdsub"),
            ("copy", SubtitleFormat::DvdSub, "dvdsub"),
            ("srt", SubtitleFormat::SubRip, "srt"),
            ("subrip", SubtitleFormat::SubRip, "srt"),
            ("mov_text", SubtitleFormat::SubRip, "srt"),
        ] {
            let parsed: SubtitleFormat = input.parse().unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), canonical);
            assert_eq!(parsed.to_string(), canonical);
        }
        assert!(matches!(
            "ass".parse::<SubtitleFormat>(),
            Err(DvdError::Config(_))
        ));

        // ContainerFormat
        for (input, expected, ext) in [
            ("mp4", ContainerFormat::Mp4, "mp4"),
            ("mpg", ContainerFormat::Mp4, "mp4"),
            ("mkv", ContainerFormat::Mkv, "mkv"),
            ("matroska", ContainerFormat::Mkv, "mkv"),
            ("iso", ContainerFormat::Iso, "iso"),
        ] {
            let parsed: ContainerFormat = input.parse().unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.extension(), ext);
            assert_eq!(parsed.to_string(), ext);
        }
        assert!(matches!(
            "avi".parse::<ContainerFormat>(),
            Err(DvdError::Config(_))
        ));

        // RipEngine
        for (input, expected, canonical) in [
            ("", RipEngine::Auto, "auto"),
            ("auto", RipEngine::Auto, "auto"),
            ("ffmpeg", RipEngine::Ffmpeg, "ffmpeg"),
            ("native", RipEngine::NativeIfo, "native"),
            ("native_ifo", RipEngine::NativeIfo, "native"),
            ("native-ifo", RipEngine::NativeIfo, "native"),
            ("handbrake", RipEngine::HandBrake, "handbrake"),
            ("hb", RipEngine::HandBrake, "handbrake"),
            ("handbrakecli", RipEngine::HandBrake, "handbrake"),
            ("makemkv", RipEngine::MakeMkv, "makemkv"),
            ("mkv", RipEngine::MakeMkv, "makemkv"),
            ("makemkvcon", RipEngine::MakeMkv, "makemkv"),
            ("makemkv+ffmpeg", RipEngine::MakeMkvFfmpeg, "makemkv+ffmpeg"),
            ("makemkv-ffmpeg", RipEngine::MakeMkvFfmpeg, "makemkv+ffmpeg"),
            ("makemkv_ffmpeg", RipEngine::MakeMkvFfmpeg, "makemkv+ffmpeg"),
            (
                "makemkv-compress",
                RipEngine::MakeMkvFfmpeg,
                "makemkv+ffmpeg",
            ),
            (
                " my-plugin ",
                RipEngine::Custom("my-plugin".to_string()),
                "my-plugin",
            ),
        ] {
            let parsed: RipEngine = input.parse().unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.as_str(), canonical);
            assert_eq!(parsed.to_string(), canonical);
        }
    }

    #[test]
    fn test_resolve_effective_transcode_and_output_naming_spec_helpers() {
        // Explicit transcode flag always enables transcoding
        assert!(resolve_effective_transcode(
            true, "auto", "archival", "copy"
        ));
        // MakeMKV+FFmpeg aliases always enable transcoding
        assert!(resolve_effective_transcode(
            false,
            "makemkv+ffmpeg",
            "archival",
            "copy"
        ));
        assert!(resolve_effective_transcode(
            false,
            "MAKEMKV-COMPRESS",
            "archival",
            "copy"
        ));
        // Non-archival + non-copy codec enables transcoding
        assert!(resolve_effective_transcode(
            false, "auto", "standard", "h264"
        ));
        // Archival profile or copy codec disables transcoding when flag is false
        assert!(!resolve_effective_transcode(
            false, "auto", "archival", "h264"
        ));
        assert!(!resolve_effective_transcode(
            false, "auto", "standard", "copy"
        ));

        let mut naming = OutputNamingSpec {
            films_dir: "   ".to_string(),
            tv_dir: "".to_string(),
            explicit_output: Some("   ".to_string()),
            mkv: true,
            iso: false,
            ..Default::default()
        };
        assert_eq!(naming.effective_films_dir(), DEFAULT_FILMS_DIR);
        assert_eq!(naming.effective_tv_dir(), DEFAULT_TV_DIR);
        assert_eq!(naming.explicit_output_path(), None);
        assert_eq!(naming.container_format(), ContainerFormat::Mkv);

        naming.films_dir = " Movies ".to_string();
        naming.tv_dir = " Shows ".to_string();
        naming.explicit_output = Some("  /tmp/custom.mkv  ".to_string());
        naming.iso = true;
        assert_eq!(naming.effective_films_dir(), "Movies");
        assert_eq!(naming.effective_tv_dir(), "Shows");
        assert_eq!(
            naming.explicit_output_path(),
            Some(std::path::PathBuf::from("/tmp/custom.mkv"))
        );
        // ISO takes precedence over MKV
        assert_eq!(naming.container_format(), ContainerFormat::Iso);
    }
}
