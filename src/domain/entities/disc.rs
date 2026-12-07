//! Optical disc, drive status, stream topology, and source path domain entities.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Classification of the physical or mounted optical media format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum OpticalDiscFormat {
    /// Standard DVD-Video disc containing a `VIDEO_TS` structure.
    DvdVideo,
    /// Blu-ray Disc containing a `BDMV` structure.
    BluRay,
    /// Compact Disc Digital Audio (`CDDA`) disc.
    AudioCd,
    /// Unrecognized, empty, or generic data disc.
    #[default]
    Unknown,
}

impl std::fmt::Display for OpticalDiscFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.display_name())
    }
}

impl OpticalDiscFormat {
    /// Human-readable full name for UI banners and logs.
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::DvdVideo => "DVD-Video (VIDEO_TS)",
            Self::BluRay => "Blu-ray Disc (BDMV)",
            Self::AudioCd => "Audio CD (CDDA)",
            Self::Unknown => "Unknown / Data Disc",
        }
    }

    /// Short uppercase badge label for header pills and tabs.
    pub fn short_badge(&self) -> &'static str {
        match self {
            Self::DvdVideo => "DVD-VIDEO",
            Self::BluRay => "BLU-RAY",
            Self::AudioCd => "AUDIO CD",
            Self::Unknown => "NO DISC",
        }
    }

    /// Returns true if the detected optical disc is a Blu-ray (`BDMV`).
    pub fn is_bluray(&self) -> bool {
        matches!(self, Self::BluRay)
    }

    /// Returns true if the detected optical disc is a DVD-Video (`VIDEO_TS`).
    pub fn is_dvd(&self) -> bool {
        matches!(self, Self::DvdVideo)
    }

    /// Returns true if a known optical media format was detected in the drive.
    pub fn is_present(&self) -> bool {
        !matches!(self, Self::Unknown)
    }
}

/// Basic probed duration and title index for a DVD title track.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DvdTitleInfo {
    /// 1-based DVD title number on the disc.
    pub title_num: u32,
    /// Probed duration of the title in seconds.
    pub duration_secs: f64,
}

/// Probed TV episode title candidate on disc.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TvEpisodeInfo {
    /// 1-based DVD title number corresponding to this episode.
    pub title_num: u32,
    /// Sequential episode number assigned within the season.
    pub episode_num: u32,
    /// Probed runtime of the episode in seconds.
    pub duration_secs: f64,
    /// Formatted display or output filename label for the episode.
    pub formatted_name: String,
}

/// Chapter marker metadata.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct Chapter {
    /// 1-based chapter index within the title.
    pub index: u32,
    /// Chapter start timestamp in seconds.
    pub start_secs: f64,
    /// Chapter end timestamp in seconds.
    pub end_secs: f64,
    /// Display title for the chapter marker.
    pub title: String,
}

impl Chapter {
    /// Duration of this chapter in seconds.
    pub fn duration_secs(&self) -> f64 {
        (self.end_secs - self.start_secs).max(0.0)
    }
}

/// Detailed audio track metadata probed from IFO or FFmpeg stream analysis.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct AudioStreamInfo {
    /// 0-based audio stream index within the title.
    pub stream_index: u32,
    /// Audio codec identifier (for example, `"ac3"`, `"dts"`, or `"aac"`).
    pub codec: String,
    /// ISO-639 language code for the audio track (for example, `"eng"`).
    pub language: String,
    /// Number of discrete audio channels.
    pub channels: u32,
    /// Human-readable channel layout label (for example, `"5.1"` or `"stereo"`).
    pub channel_layout: String,
    /// Optional descriptive track title (such as commentary or descriptive audio).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// Normalizes an optional/empty ISO-639 stream language code to uppercase (defaulting to `"UND"`).
pub fn normalize_lang_code(lang: &str) -> String {
    let trimmed = lang.trim();
    if trimmed.is_empty() {
        "UND".to_string()
    } else {
        trimmed.to_uppercase()
    }
}

/// Formats an audio channel count into a human-readable layout label (`"5.1"`, `"2.0"`, `"1.0"`, etc.).
pub fn format_channel_layout(channels: u32, verbose: bool) -> String {
    match (channels, verbose) {
        (6, _) => "5.1".to_string(),
        (2, true) => "2.0 Stereo".to_string(),
        (2, false) => "2.0".to_string(),
        (1, true) => "1.0 Mono".to_string(),
        (1, false) => "1.0".to_string(),
        (n, _) => format!("{}ch", n),
    }
}

impl AudioStreamInfo {
    /// Human-readable summary badge for UI display (e.g., "Track #1: ENG (AC3 5.1)").
    pub fn formatted_label(&self) -> String {
        let lang = normalize_lang_code(&self.language);
        let layout = if !self.channel_layout.is_empty() {
            self.channel_layout.clone()
        } else {
            format_channel_layout(self.channels, true)
        };
        let extra = self
            .title
            .as_deref()
            .map(|t| format!(" - {}", t))
            .unwrap_or_default();
        format!(
            "Track #{}: {} ({} {}){}",
            self.stream_index + 1,
            lang,
            self.codec.to_uppercase(),
            layout,
            extra
        )
    }
}

/// Detailed subtitle stream metadata probed from IFO or FFmpeg stream analysis.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct SubtitleStreamInfo {
    /// 0-based subtitle stream index within the title.
    pub stream_index: u32,
    /// ISO-639 language code for the subtitle track.
    pub language: String,
    /// Subtitle stream format or codec name (for example, `"dvdsub"` or `"pgs"`).
    pub format: String,
    /// Whether the subtitle stream contains only forced subtitles.
    pub forced: bool,
}

impl SubtitleStreamInfo {
    /// Human-readable summary badge for UI display (e.g., `Sub #1: ENG (VobSub) [Forced]`).
    pub fn formatted_label(&self) -> String {
        let lang = normalize_lang_code(&self.language);
        let forced_tag = if self.forced { " [Forced]" } else { "" };
        format!(
            "Sub #{}: {} ({}){}",
            self.stream_index + 1,
            lang,
            self.format,
            forced_tag
        )
    }
}

/// Deep stream, chapter, and video signal topology for a single optical disc title.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct TitleStreamDetails {
    /// 1-based title number on the optical disc.
    pub title_num: u32,
    /// Total duration of the title in seconds.
    pub duration_secs: f64,
    /// Ordered list of chapter markers probed for this title.
    pub chapters: Vec<Chapter>,
    /// Available audio tracks probed for this title.
    pub audio_streams: Vec<AudioStreamInfo>,
    /// Available subtitle tracks probed for this title.
    pub subtitle_streams: Vec<SubtitleStreamInfo>,
    /// Number of camera angles available on this title.
    pub angles: u8,
    /// Optional video frame dimensions as `(width, height)` in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<(u32, u32)>,
    /// Optional display aspect ratio string (for example, `"16:9"` or `"4:3"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    /// Optional nominal video frame rate string (for example, `"29.97"` or `"25"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_rate: Option<String>,
}

/// Comprehensive copy protection diagnostic report.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct DiscCopyProtectionReport {
    /// Whether CSS encryption or structural copy-protection indicators were detected.
    pub has_css_indicators: bool,
    /// Number of `.VOB` video object files discovered on the disc.
    pub vob_count: usize,
    /// Number of `.IFO` navigation files discovered on the disc.
    pub ifo_count: usize,
    /// Total byte size of inspected `VIDEO_TS` files.
    pub total_bytes: u64,
    /// Human-readable diagnostic notes collected during copy-protection inspection.
    pub diagnostic_notes: Vec<String>,
}

/// Full disc inspection entity.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DiscInfo {
    /// System path to the optical device, mount point, directory, or disc image.
    pub device_path: PathBuf,
    /// Optional disc volume label reported by the filesystem.
    pub volume_label: Option<String>,
    /// Deterministic structural fingerprint hash identifying the disc.
    pub fingerprint: String,
    /// All DVD title tracks discovered on the disc.
    pub titles: Vec<DvdTitleInfo>,
    /// Copy protection diagnostic report for the disc.
    pub protection: DiscCopyProtectionReport,
}

/// Represents runtime status of an individual optical drive in a multi-drive appliance pool.
///
/// # Examples
///
/// ```
/// use dvd_ripper::domain::entities::DriveStatusInfo;
///
/// let status = DriveStatusInfo::new("D:\\");
/// assert_eq!(status.drive, "D:\\");
/// assert_eq!(status.status, "Idle");
/// ```
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DriveStatusInfo {
    /// Optical drive path or identifier (for example, `"D:\\"` or `"/dev/sr0"`).
    pub drive: String,
    /// Volume label of the currently inserted disc, if any.
    pub disc: String,
    /// Human-readable status string (for example, `"Idle"` or `"Ripping"`).
    pub status: String,
    /// Currently selected movie or series title associated with this drive.
    pub current_title: String,
    /// Current ripping or transcoding progress percentage in `0.0..=100.0`.
    pub progress: f64,
    /// Formatted instantaneous encoding frame rate string.
    pub fps: String,
    /// Formatted realtime encoding speed multiplier string (for example, `"2.4x"`).
    pub speed: String,
    /// Whether metadata for the inserted disc has been confirmed by the user.
    pub has_selected_movie: bool,
    /// Whether the selected metadata represents a television series.
    pub is_series: bool,
    /// Optional release year of the selected title.
    pub year: Option<u32>,
}

impl DriveStatusInfo {
    /// Creates a new idle [`DriveStatusInfo`] entry for the specified drive identifier.
    pub fn new(drive: &str) -> Self {
        Self {
            drive: drive.to_string(),
            disc: String::new(),
            status: "Idle".to_string(),
            current_title: String::new(),
            progress: 0.0,
            fps: "0".to_string(),
            speed: "0x".to_string(),
            has_selected_movie: false,
            is_series: false,
            year: None,
        }
    }

    /// Returns true if the drive is currently executing an active rip/transcode job.
    pub fn is_active_rip(&self) -> bool {
        let lower = self.status.to_ascii_lowercase();
        lower.contains("ripping") || lower.contains("active")
    }

    /// Resets transient progress counters and clears selection state when transitioning to `"Idle"`.
    pub fn reset(&mut self, status_name: &str) {
        self.status = status_name.to_string();
        self.progress = 0.0;
        self.fps = "0".to_string();
        self.speed = "0x".to_string();
        if status_name == "Idle" {
            self.disc.clear();
            self.current_title.clear();
            self.has_selected_movie = false;
        }
    }

    /// Records newly inserted optical media if the disc volume label changed.
    pub fn set_disc_detected(&mut self, disc_label: &str) {
        if self.disc != disc_label {
            self.disc = disc_label.to_string();
            self.current_title.clear();
            self.has_selected_movie = false;
            self.status = "Detected - Search Required".to_string();
            self.progress = 0.0;
        }
    }

    /// Associates a user-selected film or TV series candidate with this drive.
    pub fn set_selected_metadata(&mut self, title: &str, is_series: bool, year: Option<u32>) {
        self.current_title = title.to_string();
        self.is_series = is_series;
        self.year = year;
        self.has_selected_movie = true;
        self.status = format!("Ready (Selected: {})", title);
    }

    /// Applies an incremental live status/progress update without clearing omitted disc/title labels.
    pub fn apply_update(
        &mut self,
        status: &str,
        disc: &str,
        title: &str,
        progress: f64,
        fps: &str,
        speed: &str,
    ) {
        self.status = status.to_string();
        if !disc.is_empty() {
            self.disc = disc.to_string();
        }
        if !title.is_empty() {
            self.current_title = title.to_string();
        }
        self.progress = progress;
        self.fps = fps.to_string();
        self.speed = speed.to_string();
    }
}

/// Typed, focused configuration options for disc handling and optical drive behavior.
///
/// # Examples
///
/// ```
/// use dvd_ripper::domain::entities::DiscOptions;
///
/// let options = DiscOptions {
///     min_free_gb: 25,
///     no_eject: true,
///     ..Default::default()
/// };
/// assert_eq!(options.min_free_gb, 25);
/// assert!(options.no_eject);
/// ```
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscOptions {
    /// Minimum free disk space in gigabytes required before starting a rip.
    pub min_free_gb: u64,
    /// Whether to skip automatically ejecting the optical tray after ripping completes.
    pub no_eject: bool,
    /// Optional delay in seconds before automatically closing an ejected drive tray.
    pub eject_autoclose: Option<u64>,
    /// Whether to spin down the optical drive motor after ripping completes.
    pub spindown: bool,
}

impl Default for DiscOptions {
    fn default() -> Self {
        Self {
            min_free_gb: crate::domain::defaults::DEFAULT_MIN_FREE_GB,
            no_eject: false,
            eject_autoclose: None,
            spindown: false,
        }
    }
}

/// Optical drive throughput diagnostic benchmark measuring read speed (MB/s) and demuxer FPS.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DriveBenchmarkReport {
    /// Optical drive path that was benchmarked.
    pub drive_path: String,
    /// Elapsed benchmark duration in seconds.
    pub test_duration_secs: u64,
    /// Total number of bytes read from the disc during the benchmark.
    pub read_bytes: u64,
    /// Measured sequential read throughput in megabytes per second.
    pub read_speed_mbps: f64,
    /// Measured demuxing throughput in megabytes per second.
    pub demux_speed_mbps: f64,
    /// Formatted demuxer frame rate measured during the benchmark.
    pub fps: String,
    /// Human-readable summary rating of drive performance.
    pub rating_summary: String,
}

/// Type-safe DVD optical source abstraction supporting physical devices, drive letters, directories, and ISO files.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum DvdSource {
    /// Optical device path (e.g. `/dev/sr0`, `\\.\D:`).
    Device(PathBuf),
    /// Windows drive letter (e.g. `'D'`).
    DriveLetter(char),
    /// File system directory containing `VIDEO_TS` (e.g. `/media/disc` or `D:\VIDEO_TS`).
    Directory(PathBuf),
    /// Archival disc image file (e.g. `disc.iso`).
    IsoImage(PathBuf),
}

impl DvdSource {
    /// Parses an optical source string into a strongly-typed [`DvdSource`].
    #[must_use]
    pub fn parse(input: &str) -> Self {
        let trimmed = input.trim();
        let path = std::path::Path::new(trimmed);
        let is_disc_image = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("iso") || e.eq_ignore_ascii_case("img"));

        let bytes = trimmed.as_bytes();
        let is_drive_spec =
            (bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
                || (bytes.len() == 3
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && (bytes[2] == b'\\' || bytes[2] == b'/'))
                || (cfg!(windows) && bytes.len() == 1 && bytes[0].is_ascii_alphabetic());

        if is_disc_image {
            Self::IsoImage(path.to_path_buf())
        } else if is_drive_spec {
            let ch = trimmed.chars().next().unwrap_or('D').to_ascii_uppercase();
            Self::DriveLetter(ch)
        } else if trimmed.starts_with("/dev/") || trimmed.starts_with(r"\\.\") {
            Self::Device(path.to_path_buf())
        } else {
            Self::Directory(path.to_path_buf())
        }
    }

    /// Normalizes the source to a standard system path for playback or ripping engines.
    #[must_use]
    pub fn to_normalized_path(&self) -> PathBuf {
        match self {
            Self::DriveLetter(c) => {
                #[cfg(target_os = "windows")]
                {
                    PathBuf::from(format!(r"{}:\", c.to_ascii_uppercase()))
                }
                #[cfg(not(target_os = "windows"))]
                {
                    PathBuf::from(format!("/media/{}", c.to_ascii_uppercase()))
                }
            }
            Self::Device(p) | Self::Directory(p) | Self::IsoImage(p) => p.clone(),
        }
    }
}

impl std::fmt::Display for DvdSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_normalized_path().display())
    }
}

impl std::str::FromStr for DvdSource {
    type Err = std::convert::Infallible;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self::parse(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dvd_title_info() {
        let title = DvdTitleInfo {
            title_num: 1,
            duration_secs: 7200.0,
        };
        let cloned = title.clone();
        assert_eq!(title, cloned);
        let json = serde_json::to_string(&title).unwrap();
        let de: DvdTitleInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(title, de);
    }

    fn assert_clone_and_serde_roundtrip<T>(value: &T)
    where
        T: Clone + PartialEq + std::fmt::Debug + serde::Serialize + serde::de::DeserializeOwned,
    {
        let cloned = value.clone();
        assert_eq!(*value, cloned);
        let json = serde_json::to_string(value).unwrap();
        let de: T = serde_json::from_str(&json).unwrap();
        assert_eq!(*value, de);
    }

    #[test]
    fn test_tv_episode_info() {
        let ep = TvEpisodeInfo {
            title_num: 2,
            episode_num: 1,
            duration_secs: 1800.0,
            formatted_name: "Show S01E01".to_string(),
        };
        assert_clone_and_serde_roundtrip(&ep);
    }

    #[test]
    fn test_chapter() {
        let mut ch = Chapter::default();
        assert_eq!(ch.index, 0);
        ch.index = 1;
        ch.start_secs = 0.0;
        ch.end_secs = 300.0;
        ch.title = "Intro".to_string();
        assert_clone_and_serde_roundtrip(&ch);
    }

    #[test]
    fn test_disc_copy_protection_report() {
        let mut rep = DiscCopyProtectionReport::default();
        assert!(!rep.has_css_indicators);
        rep.has_css_indicators = true;
        rep.vob_count = 5;
        rep.ifo_count = 2;
        rep.total_bytes = 4_700_000_000;
        rep.diagnostic_notes
            .push("CSS encrypted sectors detected".to_string());
        assert_clone_and_serde_roundtrip(&rep);
    }

    #[test]
    fn test_disc_info() {
        let disc = DiscInfo {
            device_path: PathBuf::from("D:\\"),
            volume_label: Some("TEST_DISC".to_string()),
            fingerprint: "abcdef123456".to_string(),
            titles: vec![DvdTitleInfo {
                title_num: 1,
                duration_secs: 5400.0,
            }],
            protection: DiscCopyProtectionReport::default(),
        };
        assert_clone_and_serde_roundtrip(&disc);
    }

    #[test]
    fn test_drive_status_info() {
        let status = DriveStatusInfo::new("E:\\");
        assert_eq!(status.drive, "E:\\");
        assert_eq!(status.status, "Idle");
        assert_eq!(status.progress, 0.0);
        assert_eq!(status.fps, "0");
        assert_eq!(status.speed, "0x");
        assert!(!status.has_selected_movie);
        assert!(!status.is_series);
        assert_eq!(status.year, None);
        assert_clone_and_serde_roundtrip(&status);
    }

    #[test]
    fn test_disc_options() {
        let opts = DiscOptions::default();
        assert_eq!(opts.min_free_gb, 10);
        assert!(!opts.no_eject);
        assert_eq!(opts.eject_autoclose, None);
        assert!(!opts.spindown);

        let custom = DiscOptions {
            min_free_gb: 20,
            no_eject: true,
            eject_autoclose: Some(30),
            spindown: true,
        };
        assert_clone_and_serde_roundtrip(&custom);
    }

    #[test]
    fn test_title_stream_details_and_stream_labels() {
        let ch = Chapter {
            index: 1,
            start_secs: 60.0,
            end_secs: 360.0,
            title: "Chapter 01".to_string(),
        };
        assert_eq!(ch.duration_secs(), 300.0);

        let audio = AudioStreamInfo {
            stream_index: 0,
            codec: "ac3".to_string(),
            language: "eng".to_string(),
            channels: 6,
            channel_layout: String::new(),
            title: Some("Surround".to_string()),
        };
        assert_eq!(
            audio.formatted_label(),
            "Track #1: ENG (AC3 5.1) - Surround"
        );

        let sub = SubtitleStreamInfo {
            stream_index: 1,
            language: "spa".to_string(),
            format: "dvdsub".to_string(),
            forced: true,
        };
        assert_eq!(sub.formatted_label(), "Sub #2: SPA (dvdsub) [Forced]");

        let details = TitleStreamDetails {
            title_num: 1,
            duration_secs: 5400.0,
            chapters: vec![ch],
            audio_streams: vec![audio],
            subtitle_streams: vec![sub],
            angles: 2,
            resolution: Some((720, 480)),
            aspect_ratio: Some("16:9".to_string()),
            frame_rate: Some("29.97".to_string()),
        };
        let json = serde_json::to_string(&details).unwrap();
        let de: TitleStreamDetails = serde_json::from_str(&json).unwrap();
        assert_eq!(details, de);
    }

    #[test]
    fn test_dvd_source_parsing_and_normalization() {
        assert_eq!(DvdSource::parse("D:"), DvdSource::DriveLetter('D'));
        #[cfg(target_os = "windows")]
        assert_eq!(DvdSource::parse("e"), DvdSource::DriveLetter('E'));
        #[cfg(not(target_os = "windows"))]
        assert_eq!(
            DvdSource::parse("e"),
            DvdSource::Directory(PathBuf::from("e"))
        );
        assert_eq!(DvdSource::parse("D:\\"), DvdSource::DriveLetter('D'));
        assert_eq!(
            DvdSource::parse("/dev/sr0"),
            DvdSource::Device(PathBuf::from("/dev/sr0"))
        );
        assert_eq!(
            DvdSource::parse("C:\\Movies\\movie.iso"),
            DvdSource::IsoImage(PathBuf::from("C:\\Movies\\movie.iso"))
        );
        let src = DvdSource::DriveLetter('F');
        let normalized = src.to_normalized_path();
        #[cfg(target_os = "windows")]
        assert_eq!(normalized, PathBuf::from("F:\\"));
        #[cfg(not(target_os = "windows"))]
        assert_eq!(normalized, PathBuf::from("/media/F"));
    }
}
