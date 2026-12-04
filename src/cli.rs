//! Command-line argument parsing definitions and encoding option conversions.

#[cfg(feature = "cli")]
use crate::domain::defaults::DEFAULT_CLI_INPUT;
use crate::domain::defaults::{
    DEFAULT_ACOUSTIC_PROFILE, DEFAULT_API_BIND_ADDR, DEFAULT_ARGS_INPUT, DEFAULT_CODEC,
    DEFAULT_ENGINE, DEFAULT_FFMPEG_BIN, DEFAULT_FILMS_DIR, DEFAULT_HANDBRAKE_BIN, DEFAULT_HWACCEL,
    DEFAULT_MAKEMKV_BIN, DEFAULT_MIN_FREE_GB, DEFAULT_OCR_LANG, DEFAULT_OUT_DIR, DEFAULT_PRESET,
    DEFAULT_PROFILE, DEFAULT_SEASON, DEFAULT_SECTOR_RETRIES, DEFAULT_START_EPISODE,
    DEFAULT_TESSERACT_BIN, DEFAULT_TV_DIR,
};
#[cfg(feature = "cli")]
use clap::Parser;

/// Command line arguments parsed by clap.
#[cfg_attr(feature = "cli", derive(Parser))]
#[derive(Clone)]
#[cfg_attr(
    feature = "cli",
    command(
        name = "dvd-ripper",
        version,
        about = "Rips a DVD title using FFmpeg's dvdvideo demuxer and creates an MPEG/MPEG-4 file"
    )
)]
pub struct Args {
    /// DVD drive letter, device path, or 'auto' for automatic cross-platform optical drive detection (e.g., auto, D:, /dev/sr0)
    #[cfg_attr(feature = "cli", arg(default_value = DEFAULT_CLI_INPUT))]
    pub input: String,

    /// Output file path. Defaults to output.mp4 (or output.mpg for copy). Overridden if film details are auto-detected.
    #[cfg_attr(feature = "cli", arg(short, long))]
    pub output: Option<String>,

    /// Destination directory for ripped output. Defaults to "Films".
    #[cfg_attr(feature = "cli", arg(short = 'd', long = "out-dir", default_value = DEFAULT_OUT_DIR))]
    pub out_dir: String,

    /// Subfolder name for Movie / Film rips within destination directory (default: "Films")
    #[cfg_attr(feature = "cli", arg(long = "films-dir", default_value = DEFAULT_FILMS_DIR))]
    pub films_dir: String,

    /// Subfolder name for TV Series rips within destination directory (default: "TV")
    #[cfg_attr(feature = "cli", arg(long = "tv-dir", default_value = DEFAULT_TV_DIR))]
    pub tv_dir: String,

    /// Specific DVD title number to rip (e.g. 1, 2). 0 auto-detects the title with the longest duration.
    #[cfg_attr(feature = "cli", arg(short, long, default_value_t = 0))]
    pub title: u32,

    /// Re-encode the video/audio instead of doing a fast lossless stream copy
    #[cfg_attr(feature = "cli", arg(long))]
    pub transcode: bool,

    /// Output container in Matroska (.mkv) format to preserve raw DVD bitmap subtitles losslessly
    #[cfg_attr(feature = "cli", arg(long))]
    pub mkv: bool,

    /// Create an exact archival 1:1 byte-for-byte ISO disc image without re-encoding
    #[cfg_attr(feature = "cli", arg(long))]
    pub iso: bool,

    /// Video codec for transcoding (e.g. h264, hevc, av1, copy)
    #[cfg_attr(feature = "cli", arg(long, default_value = DEFAULT_CODEC))]
    pub codec: String,

    /// Transcoding preset profile (e.g. standard, archival, plex, mobile)
    #[cfg_attr(feature = "cli", arg(long, default_value = DEFAULT_PROFILE))]
    pub profile: String,

    /// FFmpeg preset for H.264 encoding (e.g. veryfast, superfast, ultrafast, fast, medium)
    #[cfg_attr(feature = "cli", arg(long, default_value = DEFAULT_PRESET))]
    pub preset: String,

    /// Optical ripping engine: auto (smart fallback), ffmpeg, handbrake, makemkv, makemkv+ffmpeg, native
    #[cfg_attr(feature = "cli", arg(long = "engine", default_value = DEFAULT_ENGINE))]
    pub engine: String,

    /// Custom path to FFmpeg executable
    #[cfg_attr(feature = "cli", arg(long, default_value = DEFAULT_FFMPEG_BIN))]
    pub ffmpeg: String,

    /// Custom path to HandBrakeCLI executable (default: HandBrakeCLI)
    #[cfg_attr(feature = "cli", arg(
        long = "handbrake",
        alias = "handbrake-path",
        default_value = DEFAULT_HANDBRAKE_BIN
    ))]
    pub handbrake: String,

    /// Custom path to MakeMKV CLI executable (default: makemkvcon)
    #[cfg_attr(feature = "cli", arg(long = "makemkv", alias = "makemkv-path", default_value = DEFAULT_MAKEMKV_BIN))]
    pub makemkv: String,

    /// Hardware acceleration mode for embedded transcoding (e.g. copy, v4l2m2m, vaapi, nvenc, qsv)
    #[cfg_attr(feature = "cli", arg(long = "hwaccel", default_value = DEFAULT_HWACCEL))]
    pub hwaccel: String,

    /// Force command-line interface mode instead of GUI
    #[cfg_attr(feature = "cli", arg(long))]
    pub cli: bool,

    /// Run as a headless embedded appliance daemon watching for optical disc insertion
    #[cfg_attr(feature = "cli", arg(long))]
    pub daemon: bool,

    /// Optional MQTT broker address (e.g. 192.168.1.50:1883) for Home Assistant smart home telemetry
    #[cfg_attr(feature = "cli", arg(long = "mqtt-broker"))]
    pub mqtt_broker: Option<String>,

    /// Enable TV series disc ripping mode
    #[cfg_attr(feature = "cli", arg(long))]
    pub tv: bool,

    /// Season number for TV series mode (e.g. 1 for Season 01)
    #[cfg_attr(feature = "cli", arg(long, default_value_t = DEFAULT_SEASON))]
    pub season: u32,

    /// Starting episode number for the first detected episode title on disc (default: 1)
    #[cfg_attr(feature = "cli", arg(long = "start-episode", default_value_t = DEFAULT_START_EPISODE))]
    pub start_episode: u32,

    /// Ending episode number to restrict episode extraction range (e.g. --end-episode 4)
    #[cfg_attr(feature = "cli", arg(long = "end-episode"))]
    pub end_episode: Option<u32>,

    /// Automatically calculate cumulative episode numbering across multi-disc TV season box sets
    #[cfg_attr(feature = "cli", arg(long = "auto-boxset"))]
    pub auto_boxset: bool,

    /// Automatically rip all detected TV episode titles on the disc sequentially
    #[cfg_attr(feature = "cli", arg(long = "all-episodes"))]
    pub all_episodes: bool,

    /// Include all audio tracks from DVD title in output
    #[cfg_attr(feature = "cli", arg(long = "all-audio"))]
    pub all_audio: bool,

    /// Normalize audio loudness across streams using EBU R128 (-filter:a loudnorm)
    #[cfg_attr(feature = "cli", arg(long = "normalize-audio"))]
    pub normalize_audio: bool,

    /// Apply motion-adaptive video deinterlacing filter to remove comb artifacts (-vf bwdif/yadif)
    #[cfg_attr(feature = "cli", arg(long = "deinterlace"))]
    pub deinterlace: bool,

    /// Deinterlacing algorithm selection: bwdif (default), yadif, or w3fdif
    #[cfg_attr(feature = "cli", arg(long = "deinterlace-algo"))]
    pub deinterlace_algo: Option<String>,

    /// Apply high-quality 3D spatial/temporal denoising filter (-vf hqdn3d)
    #[cfg_attr(feature = "cli", arg(long = "denoise"))]
    pub denoise: bool,

    /// Minimum required free disk space (GB) on output target partition before ripping (default: 10)
    #[cfg_attr(feature = "cli", arg(long = "min-free-gb", default_value_t = DEFAULT_MIN_FREE_GB))]
    pub min_free_gb: u64,

    /// Generate dual audio streams (Track 1: Stereo AAC normalized, Track 2: 5.1 Surround Passthrough)
    #[cfg_attr(feature = "cli", arg(long = "dual-audio"))]
    pub dual_audio: bool,

    /// Preferred audio track language code (e.g. eng, fre, spa)
    #[cfg_attr(feature = "cli", arg(long = "audio-lang"))]
    pub audio_lang: Option<String>,

    /// Comma-separated ranked audio language preference list (e.g. eng,fre,spa)
    #[cfg_attr(feature = "cli", arg(long = "auto-audio-pref"))]
    pub auto_audio_pref: Option<String>,

    /// Extract subtitle tracks from DVD title into output container
    #[cfg_attr(feature = "cli", arg(long))]
    pub subtitles: bool,

    /// Preferred subtitle track language code (e.g. eng, fre, spa)
    #[cfg_attr(feature = "cli", arg(long = "sub-lang"))]
    pub sub_lang: Option<String>,

    /// Subtitle codec format (dvdsub for raw bitmap, subrip/srt for plain text)
    #[cfg_attr(feature = "cli", arg(long = "sub-format"))]
    pub sub_format: Option<String>,

    /// Generate Kodi / Plex / Jellyfin standard .nfo XML metadata sidecar files
    #[cfg_attr(feature = "cli", arg(long = "nfo"))]
    pub nfo: bool,

    /// Extract and preserve DVD chapter timestamp markers into output container metadata
    #[cfg_attr(feature = "cli", arg(long = "chapters", default_value_t = true))]
    pub chapters: bool,

    /// Perform structural copy protection (CSS/CPPM) and bad-sector diagnostic analysis on DVD drive
    #[cfg_attr(feature = "cli", arg(long = "check-protection"))]
    pub check_protection: bool,

    /// Execute optical drive read throughput diagnostic benchmark (MB/s) and exit
    #[cfg_attr(feature = "cli", arg(long = "benchmark"))]
    pub benchmark: bool,

    /// Webhook URL (e.g. Discord, Slack, Ntfy, Telegram) for HTTP status POST notifications
    #[cfg_attr(feature = "cli", arg(long = "webhook-url"))]
    pub webhook_url: Option<String>,

    /// Secret authorization token included in outbound HTTP POST webhook headers
    #[cfg_attr(feature = "cli", arg(long = "webhook-secret"))]
    pub webhook_secret: Option<String>,

    /// Do not overwrite existing destination files (auto-append incremental numeric suffix)
    #[cfg_attr(feature = "cli", arg(long = "no-overwrite"))]
    pub no_overwrite: bool,

    /// Optional post-processing script executable path to run upon rip completion
    #[cfg_attr(feature = "cli", arg(long = "post-script"))]
    pub post_script: Option<String>,

    /// Optional API key parameter to secure REST API endpoints with Bearer token authentication
    #[cfg_attr(feature = "cli", arg(long = "api-key"))]
    pub api_key: Option<String>,

    /// Bind address for the embedded daemon REST API server (default: 127.0.0.1:8080)
    #[cfg_attr(feature = "cli", arg(long = "api-bind", default_value = DEFAULT_API_BIND_ADDR))]
    pub api_bind: String,

    /// Explicitly allow binding the daemon API server to a non-loopback address without an API key
    #[cfg_attr(feature = "cli", arg(long = "allow-unauthenticated-lan"))]
    pub allow_unauthenticated_lan: bool,

    /// Optional path to custom TOML configuration file (e.g. dvd-ripper.toml)
    #[cfg_attr(feature = "cli", arg(short = 'c', long = "config"))]
    pub config: Option<String>,

    /// Optional Plex server base URL (e.g. `http://192.168.1.100:32400`) for library scan triggers
    #[cfg_attr(feature = "cli", arg(long = "plex-url"))]
    pub plex_url: Option<String>,

    /// Optional Plex authentication token (X-Plex-Token)
    #[cfg_attr(feature = "cli", arg(long = "plex-token"))]
    pub plex_token: Option<String>,

    /// Optional Jellyfin server base URL (e.g. `http://192.168.1.100:8096`) for library scan triggers
    #[cfg_attr(feature = "cli", arg(long = "jellyfin-url"))]
    pub jellyfin_url: Option<String>,

    /// Optional Jellyfin API key
    #[cfg_attr(feature = "cli", arg(long = "jellyfin-key"))]
    pub jellyfin_key: Option<String>,

    /// Optional Emby server base URL (e.g. `http://192.168.1.100:8096`) for library scan triggers
    #[cfg_attr(feature = "cli", arg(long = "emby-url"))]
    pub emby_url: Option<String>,

    /// Optional Emby API key
    #[cfg_attr(feature = "cli", arg(long = "emby-key"))]
    pub emby_key: Option<String>,

    /// Search query term to query IMDb/OMDb metadata candidates
    #[cfg_attr(feature = "cli", arg(short = 's', long = "search"))]
    pub search: Option<String>,

    /// Select specific IMDb ID directly (e.g. tt0090605)
    #[cfg_attr(feature = "cli", arg(long = "imdb-id"))]
    pub imdb_id: Option<String>,

    /// Select 1-based index candidate directly from search results
    #[cfg_attr(feature = "cli", arg(long = "select-index"))]
    pub select_index: Option<usize>,

    /// Do not eject optical disc tray upon successful rip completion
    #[cfg_attr(feature = "cli", arg(long = "no-eject"))]
    pub no_eject: bool,

    /// Extract forced-only subtitle streams (foreign dialogue markers)
    #[cfg_attr(feature = "cli", arg(long = "sub-forced-only"))]
    pub sub_forced_only: bool,

    /// Save extracted subtitle stream as a standalone external .srt sidecar file
    #[cfg_attr(feature = "cli", arg(long = "sub-external-srt"))]
    pub sub_external_srt: bool,

    /// Enable on-the-fly Optical Character Recognition (OCR) to convert DVD bitmap subtitles into clean text .srt subtitles
    #[cfg_attr(feature = "cli", arg(long = "ocr"))]
    pub ocr: bool,

    /// Target language code for subtitle OCR extraction (e.g. eng, fra, deu, spa)
    #[cfg_attr(feature = "cli", arg(long = "ocr-lang", default_value = DEFAULT_OCR_LANG))]
    pub ocr_lang: String,

    /// Custom path to Tesseract OCR executable
    #[cfg_attr(feature = "cli", arg(long = "tesseract", default_value = DEFAULT_TESSERACT_BIN))]
    pub tesseract: String,

    /// Select specific audio stream track by 1-based index (e.g. 1 for Director's Commentary, 2 for 5.1 Surround)
    #[cfg_attr(feature = "cli", arg(long = "audio-track"))]
    pub audio_track: Option<u32>,

    /// Automatically fallback to software CPU encoding if hardware acceleration fails
    #[cfg_attr(feature = "cli", arg(long = "hwaccel-fallback"))]
    pub hwaccel_fallback: bool,

    /// Custom metadata title tag for output audio stream (e.g. "Director's Commentary")
    #[cfg_attr(feature = "cli", arg(long = "audio-title"))]
    pub audio_title: Option<String>,

    /// Ignore read errors and discard corrupt packets for scratched discs or copy-protection traps (-err_detect ignore_err -fflags +genpts+discardcorrupt)
    #[cfg_attr(feature = "cli", arg(long = "ignore-errors", default_value_t = true))]
    pub ignore_errors: bool,

    /// Path to JSON-Lines structured audit log file (e.g. audit.jsonl)
    #[cfg_attr(feature = "cli", arg(long = "audit-log"))]
    pub audit_log: Option<String>,

    /// Issue optical drive motor spindown signal upon rip completion
    #[cfg_attr(feature = "cli", arg(long = "spindown"))]
    pub spindown: bool,

    /// Flag extracted subtitle stream as default in output media container
    #[cfg_attr(feature = "cli", arg(long = "sub-default"))]
    pub sub_default: bool,

    /// Comma-separated list of custom metadata tags to include in NFO XML sidecar file
    #[cfg_attr(feature = "cli", arg(long = "tags"))]
    pub tags: Option<String>,

    /// Generate SHA-256 integrity checksum sidecar file (.sha256) alongside converted media
    #[cfg_attr(feature = "cli", arg(long = "checksum"))]
    pub checksum: bool,

    /// Secondary storage fallback directory path if primary storage lacks free space
    #[cfg_attr(feature = "cli", arg(long = "fallback-out-dir"))]
    pub fallback_out_dir: Option<String>,

    /// Hard-burn subtitle text overlay directly onto video frames (-vf subtitles=...)
    #[cfg_attr(feature = "cli", arg(long = "sub-burnin"))]
    pub sub_burnin: bool,

    /// Audio loudness normalization target LUFS value (e.g. -16, -14, -23)
    #[cfg_attr(feature = "cli", arg(long = "norm-target"))]
    pub norm_target: Option<i32>,

    /// Delay in seconds before automatically closing optical disc tray after ejection
    #[cfg_attr(feature = "cli", arg(long = "eject-autoclose"))]
    pub eject_autoclose: Option<u64>,

    /// Custom regex replacement pattern for automated volume label cleaning (e.g. "PATTERN:REPLACEMENT")
    #[cfg_attr(feature = "cli", arg(long = "label-regex-replace"))]
    pub label_regex_replace: Option<String>,

    /// Audio downmix channel matrix selection (stereo, dolphylogic, headphone, mono)
    #[cfg_attr(feature = "cli", arg(long = "audio-downmix"))]
    pub audio_downmix: Option<String>,

    /// Number of retention days after which old rip history records and artifacts are automatically purged
    #[cfg_attr(feature = "cli", arg(long = "auto-cleanup-days"))]
    pub auto_cleanup_days: Option<u64>,

    /// Comma-separated list of optical drive paths for multi-drive appliance pool monitoring
    #[cfg_attr(feature = "cli", arg(long = "drive-pool", alias = "drives"))]
    pub drive_pool: Option<String>,

    /// Automatically identify disc metadata and immediately start ripping without manual web/CLI confirmation
    #[cfg_attr(feature = "cli", arg(long = "auto-rip"))]
    pub auto_rip: bool,

    /// Video SDR tonemapping algorithm curve (mobius, hable, reinhard)
    #[cfg_attr(feature = "cli", arg(long = "tonemap"))]
    pub tonemap: Option<String>,

    /// Starting 1-based chapter index to extract from the selected DVD title (e.g. --start-chapter 2)
    #[cfg_attr(feature = "cli", arg(long = "start-chapter"))]
    pub start_chapter: Option<u32>,

    /// Ending 1-based chapter index to extract from the selected DVD title (e.g. --end-chapter 5)
    #[cfg_attr(feature = "cli", arg(long = "end-chapter"))]
    pub end_chapter: Option<u32>,

    /// Split chapters into individual output files (or auto-segment monolithic Play-All TV titles by chapter groups)
    #[cfg_attr(feature = "cli", arg(long = "split-chapters"))]
    pub split_chapters: bool,

    /// Select specific DVD camera angle (1-based, e.g. --angle 1 for English crawl)
    #[cfg_attr(feature = "cli", arg(long = "angle"))]
    pub angle: Option<u32>,

    /// Automatically detect and crop black letterbox/pillarbox borders (-vf cropdetect)
    #[cfg_attr(feature = "cli", arg(long = "auto-crop"))]
    pub auto_crop: bool,

    /// Apply Inverse Telecine (IVTC) filter (-vf fieldmatch,yadif,decimate) to restore 29.97fps NTSC telecine to 23.976fps progressive
    #[cfg_attr(feature = "cli", arg(long = "detelecine", alias = "ivtc"))]
    pub detelecine: bool,

    /// Custom Constant Rate Factor (CRF 0..51) quality target overriding profile defaults
    #[cfg_attr(feature = "cli", arg(long = "crf"))]
    pub crf: Option<u8>,

    /// Fast spool optical disc to local disk first, eject immediately, and transcode in background queue
    #[cfg_attr(feature = "cli", arg(long = "spool"))]
    pub spool: bool,

    /// Number of sector-level read retries on damaged/scratched optical sectors during ISO rescue
    #[cfg_attr(feature = "cli", arg(long = "sector-retries", default_value_t = DEFAULT_SECTOR_RETRIES))]
    pub sector_retries: u32,

    /// Target output file size in Megabytes (e.g. --target-size-mb 1400) for automatic bitrate calculation
    #[cfg_attr(feature = "cli", arg(long = "target-size-mb"))]
    pub target_size_mb: Option<u32>,

    /// Automatically classify and extract DVD bonus features & extras into Plex/Jellyfin subfolders (Trailers, Deleted Scenes, Featurettes)
    #[cfg_attr(feature = "cli", arg(long = "rip-extras"))]
    pub rip_extras: bool,

    /// Optical drive acoustic noise and speed profile: silent (4x, homelab/living-room quiet), balanced (8x), turbo (max)
    #[cfg_attr(feature = "cli", arg(long = "acoustic-profile", default_value = DEFAULT_ACOUSTIC_PROFILE))]
    pub acoustic_profile: String,

    /// Simultaneously write 1:1 bit-for-bit lossless archival master and streamable compressed video in a single disc read pass
    #[cfg_attr(feature = "cli", arg(long = "dual-output"))]
    pub dual_output: bool,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            input: DEFAULT_ARGS_INPUT.to_string(),
            output: None,
            out_dir: DEFAULT_OUT_DIR.to_string(),
            films_dir: DEFAULT_FILMS_DIR.to_string(),
            tv_dir: DEFAULT_TV_DIR.to_string(),
            title: 0,
            transcode: false,
            mkv: false,
            iso: false,
            codec: DEFAULT_CODEC.to_string(),
            profile: DEFAULT_PROFILE.to_string(),
            preset: DEFAULT_PRESET.to_string(),
            engine: DEFAULT_ENGINE.to_string(),
            ffmpeg: DEFAULT_FFMPEG_BIN.to_string(),
            handbrake: DEFAULT_HANDBRAKE_BIN.to_string(),
            makemkv: DEFAULT_MAKEMKV_BIN.to_string(),
            hwaccel: DEFAULT_HWACCEL.to_string(),
            cli: false,
            daemon: false,
            mqtt_broker: None,
            tv: false,
            season: DEFAULT_SEASON,
            start_episode: DEFAULT_START_EPISODE,
            end_episode: None,
            auto_boxset: false,
            all_episodes: false,
            all_audio: false,
            normalize_audio: false,
            deinterlace: false,
            deinterlace_algo: None,
            denoise: false,
            min_free_gb: DEFAULT_MIN_FREE_GB,
            dual_audio: false,
            audio_lang: None,
            auto_audio_pref: None,
            subtitles: false,
            sub_lang: None,
            sub_format: None,
            nfo: false,
            chapters: true,
            check_protection: false,
            benchmark: false,
            webhook_url: None,
            webhook_secret: None,
            no_overwrite: false,
            post_script: None,
            api_key: None,
            api_bind: DEFAULT_API_BIND_ADDR.to_string(),
            allow_unauthenticated_lan: false,
            config: None,
            plex_url: None,
            plex_token: None,
            jellyfin_url: None,
            jellyfin_key: None,
            emby_url: None,
            emby_key: None,
            search: None,
            imdb_id: None,
            select_index: None,
            no_eject: false,
            sub_forced_only: false,
            sub_external_srt: false,
            ocr: false,
            ocr_lang: DEFAULT_OCR_LANG.to_string(),
            tesseract: DEFAULT_TESSERACT_BIN.to_string(),
            audio_track: None,
            hwaccel_fallback: false,
            audio_title: None,
            audit_log: None,
            spindown: false,
            sub_default: false,
            tags: None,
            checksum: false,
            fallback_out_dir: None,
            sub_burnin: false,
            norm_target: None,
            eject_autoclose: None,
            label_regex_replace: None,
            audio_downmix: None,
            auto_cleanup_days: None,
            drive_pool: None,
            auto_rip: false,
            tonemap: None,
            ignore_errors: true,
            start_chapter: None,
            end_chapter: None,
            split_chapters: false,
            angle: None,
            auto_crop: false,
            detelecine: false,
            crf: None,
            spool: false,
            sector_retries: DEFAULT_SECTOR_RETRIES,
            target_size_mb: None,
            rip_extras: false,
            acoustic_profile: DEFAULT_ACOUSTIC_PROFILE.to_string(),
            dual_output: false,
        }
    }
}

impl std::fmt::Debug for Args {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Args")
            .field("input", &self.input)
            .field("out_dir", &self.out_dir)
            .field("engine", &self.engine)
            .field("codec", &self.codec)
            .field("profile", &self.profile)
            .field("daemon", &self.daemon)
            .field("api_bind", &self.api_bind)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field(
                "webhook_secret",
                &self.webhook_secret.as_ref().map(|_| "[REDACTED]"),
            )
            .field(
                "plex_token",
                &self.plex_token.as_ref().map(|_| "[REDACTED]"),
            )
            .field(
                "jellyfin_key",
                &self.jellyfin_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("emby_key", &self.emby_key.as_ref().map(|_| "[REDACTED]"))
            .finish_non_exhaustive()
    }
}

/// Serializable bundle of encoding, subtitle, audio, filter, and post-rip options synchronized with [`Args`].
#[derive(Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EncodingOptions {
    /// Include all audio streams from the selected DVD title.
    pub all_audio: bool,
    /// Enable EBU R128 loudness normalization across audio streams.
    pub normalize_audio: bool,
    /// Generate dual audio tracks (normalized stereo AAC plus surround passthrough).
    pub dual_audio: bool,
    /// Output to a Matroska (`.mkv`) container instead of MP4.
    pub mkv: bool,
    /// Produce a 1:1 archival `.iso` disc image instead of transcoding.
    pub iso: bool,
    /// Target video codec identifier (e.g. `h264`, `hevc`, `av1`, `copy`).
    pub codec: String,
    /// Transcoding preset profile name (e.g. `standard`, `archival`, `plex`, `mobile`).
    pub profile: String,
    /// Preferred ISO-639 audio track language code (e.g. `eng`, `fre`).
    pub audio_lang: Option<String>,
    /// Extract subtitle streams into the output container.
    pub subtitles: bool,
    /// Preferred ISO-639 subtitle language code (e.g. `eng`, `spa`).
    pub sub_lang: Option<String>,
    /// Subtitle format/codec (`dvdsub`, `subrip`, `srt`).
    pub sub_format: Option<String>,
    /// Optional HTTP webhook URL for rip status notifications.
    pub webhook_url: Option<String>,
    /// Optional authorization secret sent with outbound webhook requests.
    pub webhook_secret: Option<String>,
    /// Avoid overwriting existing output files by appending a numeric suffix.
    pub no_overwrite: bool,
    /// Automatically track cumulative episode numbers across multi-disc TV box sets.
    pub auto_boxset: bool,
    /// Apply motion-adaptive video deinterlacing.
    pub deinterlace: bool,
    /// Deinterlacing algorithm name (`bwdif`, `yadif`, or `w3fdif`).
    pub deinterlace_algo: Option<String>,
    /// Apply 3D spatial/temporal video denoising (`hqdn3d`).
    pub denoise: bool,
    /// Minimum required free disk space in gigabytes before ripping starts.
    pub min_free_gb: u64,
    /// Suppress automatic optical disc tray ejection upon completion.
    pub no_eject: bool,
    /// Extract only forced subtitle streams.
    pub sub_forced_only: bool,
    /// Write extracted subtitles to a standalone external `.srt` sidecar file.
    pub sub_external_srt: bool,
    /// Convert DVD bitmap subtitles to `.srt` text using Tesseract OCR.
    pub ocr: bool,
    /// Target Tesseract language code for subtitle OCR.
    pub ocr_lang: String,
    /// Path or command name for the Tesseract OCR executable.
    pub tesseract: String,
    /// Optional 1-based audio track index override.
    pub audio_track: Option<u32>,
    /// Automatically fall back to software CPU encoding if hardware acceleration fails.
    pub hwaccel_fallback: bool,
    /// Custom metadata title tag applied to the output audio stream.
    pub audio_title: Option<String>,
    /// Optional path to a structured JSON-Lines audit log file.
    pub audit_log: Option<String>,
    /// Issue an optical drive motor spindown command after completion.
    pub spindown: bool,
    /// Mark the extracted subtitle track as the default stream in the container.
    pub sub_default: bool,
    /// Comma-separated custom tags included in generated `.nfo` metadata sidecars.
    pub tags: Option<String>,
    /// Generate a `.sha256` integrity checksum sidecar file alongside the output.
    pub checksum: bool,
    /// Fallback output directory used when primary storage has insufficient free space.
    pub fallback_out_dir: Option<String>,
    /// Hard-burn subtitle overlays directly onto video frames.
    pub sub_burnin: bool,
    /// Target loudness in LUFS for audio normalization (e.g. `-16`, `-23`).
    pub norm_target: Option<i32>,
    /// Delay in seconds before automatically closing an ejected optical tray.
    pub eject_autoclose: Option<u64>,
    /// Optional `PATTERN:REPLACEMENT` regex rule for cleaning disc volume labels.
    pub label_regex_replace: Option<String>,
    /// Optional audio downmix channel matrix (`stereo`, `headphone`, `mono`, etc.).
    pub audio_downmix: Option<String>,
    /// Retention window in days for automatically purging old rip history records.
    pub auto_cleanup_days: Option<u64>,
    /// Comma-separated optical drive paths monitored in multi-drive daemon mode.
    pub drive_pool: Option<String>,
    /// Automatically identify and rip newly inserted discs without manual confirmation.
    pub auto_rip: bool,
    /// Video SDR tonemapping algorithm curve (`mobius`, `hable`, `reinhard`).
    pub tonemap: Option<String>,
    /// Ignore read errors and discard corrupt packets on scratched discs.
    pub ignore_errors: bool,
    /// Optional 1-based starting chapter index to extract.
    #[serde(default)]
    pub start_chapter: Option<u32>,
    /// Optional 1-based ending chapter index to extract.
    #[serde(default)]
    pub end_chapter: Option<u32>,
    /// Split chapters into individual output files or auto-segment Play-All TV discs.
    #[serde(default)]
    pub split_chapters: bool,
    /// Optional 1-based DVD camera angle index.
    #[serde(default)]
    pub angle: Option<u32>,
    /// Automatically detect and crop black letterbox or pillarbox borders.
    #[serde(default)]
    pub auto_crop: bool,
    /// Apply Inverse Telecine (IVTC) filtering to NTSC telecined streams.
    #[serde(default)]
    pub detelecine: bool,
    /// Optional Constant Rate Factor (`0..=51`) overriding profile defaults.
    #[serde(default)]
    pub crf: Option<u8>,
    /// Spool optical disc to local disk before background transcoding.
    #[serde(default)]
    pub spool: bool,
    /// Number of sector-level read retries during scratched-disc ISO rescue.
    #[serde(default)]
    pub sector_retries: u32,
    /// Optional target output file size in megabytes for automatic bitrate calculation.
    #[serde(default)]
    pub target_size_mb: Option<u32>,
    /// Automatically classify and extract DVD bonus features and extras.
    #[serde(default)]
    pub rip_extras: bool,
    /// Optional optical drive acoustic and rotational speed profile (`silent`, `balanced`, `turbo`).
    #[serde(default)]
    pub acoustic_profile: Option<String>,
    /// Simultaneously write lossless archival and streamable compressed outputs in one pass.
    #[serde(default)]
    pub dual_output: bool,
}

impl std::fmt::Debug for EncodingOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EncodingOptions")
            .field("codec", &self.codec)
            .field("profile", &self.profile)
            .field("mkv", &self.mkv)
            .field("iso", &self.iso)
            .field("webhook_url", &self.webhook_url)
            .field(
                "webhook_secret",
                &self.webhook_secret.as_ref().map(|_| "[REDACTED]"),
            )
            .finish_non_exhaustive()
    }
}

/// Single-source-of-truth macro generating bidirectional `Args` <-> `EncodingOptions` field sync.
macro_rules! impl_encoding_options_sync {
    (
        copy: [ $($copy_field:ident),* $(,)? ],
        clone: [ $($clone_field:ident),* $(,)? ]
    ) => {
        impl Args {
            /// Applies the provided [`EncodingOptions`] onto this [`Args`] configuration.
            pub fn apply_encoding_options(&mut self, opts: EncodingOptions) {
                $( self.$copy_field = opts.$copy_field; )*
                $( self.$clone_field = opts.$clone_field; )*
                if opts.sector_retries > 0 {
                    self.sector_retries = opts.sector_retries;
                }
                if let Some(prof) = opts.acoustic_profile {
                    self.acoustic_profile = prof;
                }
            }
        }

        impl EncodingOptionProvider for Args {
            fn build_encoding_options(&self) -> EncodingOptions {
                EncodingOptions {
                    $( $copy_field: self.$copy_field, )*
                    $( $clone_field: self.$clone_field.clone(), )*
                    sector_retries: self.sector_retries,
                    acoustic_profile: Some(self.acoustic_profile.clone()),
                }
            }
        }
    };
}

/// Interface Segregation (ISP/SOLID): Segregated trait for encoding options resolution.
pub trait EncodingOptionProvider {
    /// Extracts a serializable [`EncodingOptions`] snapshot from this configuration source.
    fn build_encoding_options(&self) -> EncodingOptions;
}

impl_encoding_options_sync! {
    copy: [
        all_audio, normalize_audio, dual_audio, mkv, iso, subtitles, no_overwrite, auto_boxset,
        deinterlace, denoise, min_free_gb, no_eject, sub_forced_only, sub_external_srt, ocr,
        audio_track, hwaccel_fallback, spindown, sub_default, checksum, sub_burnin, norm_target,
        eject_autoclose, auto_cleanup_days, auto_rip, ignore_errors, start_chapter, end_chapter,
        split_chapters, angle, auto_crop, detelecine, crf, spool, target_size_mb, rip_extras,
        dual_output
    ],
    clone: [
        codec, profile, audio_lang, sub_lang, sub_format, webhook_url, webhook_secret,
        deinterlace_algo, ocr_lang, tesseract, audio_title, audit_log, tags, fallback_out_dir,
        label_regex_replace, audio_downmix, drive_pool, tonemap
    ]
}

impl Args {
    /// Constructs an [`Args`] configuration for ripping a single movie title.
    pub fn new_movie(
        input: String,
        out_dir: String,
        title: u32,
        transcode: bool,
        preset: String,
        ffmpeg: String,
    ) -> Self {
        Self {
            input,
            out_dir,
            title,
            transcode,
            preset,
            ffmpeg,
            ..Default::default()
        }
    }

    /// Constructs an [`Args`] configuration for ripping a TV series season and starting episode.
    #[allow(clippy::too_many_arguments)]
    pub fn new_tv(
        input: String,
        out_dir: String,
        title: u32,
        season: u32,
        start_ep: u32,
        transcode: bool,
        preset: String,
        ffmpeg: String,
    ) -> Self {
        Self {
            input,
            out_dir,
            title,
            tv: true,
            season,
            start_episode: start_ep,
            transcode,
            preset,
            ffmpeg,
            ..Default::default()
        }
    }
}

/// Single-source-of-truth macro generating bidirectional `Args` <-> `TranscodeOptions` conversions.
macro_rules! impl_transcode_options_sync {
    (
        copy: [ $($copy_field:ident),* $(,)? ],
        clone: [ $($clone_field:ident),* $(,)? ]
    ) => {
        impl From<&Args> for crate::domain::ports::transcoder::TranscodeOptions {
            fn from(args: &Args) -> Self {
                Self {
                    transcode: crate::infrastructure::ffmpeg::is_transcode_enabled(args),
                    $( $copy_field: args.$copy_field, )*
                    $( $clone_field: args.$clone_field.clone(), )*
                }
            }
        }

        impl From<&crate::domain::ports::transcoder::TranscodeOptions> for Args {
            fn from(opt: &crate::domain::ports::transcoder::TranscodeOptions) -> Self {
                Self {
                    transcode: opt.transcode,
                    $( $copy_field: opt.$copy_field, )*
                    $( $clone_field: opt.$clone_field.clone(), )*
                    ..Default::default()
                }
            }
        }
    };
}

impl_transcode_options_sync! {
    copy: [
        mkv, hwaccel_fallback, deinterlace, denoise, all_audio, normalize_audio, norm_target,
        dual_audio, audio_track, subtitles, sub_forced_only, sub_default, sub_burnin,
        ignore_errors, start_chapter, end_chapter, split_chapters, angle, auto_crop, detelecine,
        crf, target_size_mb
    ],
    clone: [
        codec, profile, preset, hwaccel, deinterlace_algo, audio_lang, auto_audio_pref,
        audio_title, audio_downmix, sub_lang, sub_format, tonemap
    ]
}

pub use crate::domain::entities::options::resolve_effective_transcode;

impl From<&Args> for crate::domain::entities::disc::DiscOptions {
    fn from(args: &Args) -> Self {
        Self {
            min_free_gb: args.min_free_gb,
            no_eject: args.no_eject,
            eject_autoclose: args.eject_autoclose,
            spindown: args.spindown,
        }
    }
}

impl From<&crate::domain::entities::disc::DiscOptions> for Args {
    fn from(opt: &crate::domain::entities::disc::DiscOptions) -> Self {
        Self {
            min_free_gb: opt.min_free_gb,
            no_eject: opt.no_eject,
            eject_autoclose: opt.eject_autoclose,
            spindown: opt.spindown,
            ..Default::default()
        }
    }
}

impl From<&Args> for crate::domain::entities::options::VideoEncodingSpec {
    fn from(args: &Args) -> Self {
        Self {
            codec: args.codec.clone(),
            profile: args.profile.clone(),
            preset: args.preset.clone(),
            crf: args.crf,
            target_size_mb: args.target_size_mb,
            hwaccel: args.hwaccel.clone(),
            hwaccel_fallback: args.hwaccel_fallback,
            tonemap: args.tonemap.clone(),
        }
    }
}

impl From<&Args> for crate::domain::entities::options::VideoFilterSpec {
    fn from(args: &Args) -> Self {
        Self {
            deinterlace: args.deinterlace,
            deinterlace_algo: args.deinterlace_algo.clone(),
            denoise: args.denoise,
            auto_crop: args.auto_crop,
            detelecine: args.detelecine,
        }
    }
}

impl From<&Args> for crate::domain::entities::options::AudioEncodingSpec {
    fn from(args: &Args) -> Self {
        Self {
            all_audio: args.all_audio,
            normalize_audio: args.normalize_audio,
            norm_target: args.norm_target,
            dual_audio: args.dual_audio,
            audio_track: args.audio_track,
            audio_lang: args.audio_lang.clone(),
            auto_audio_pref: args.auto_audio_pref.clone(),
            audio_title: args.audio_title.clone(),
            audio_downmix: args.audio_downmix.clone(),
        }
    }
}

impl From<&Args> for crate::domain::entities::options::SubtitleSpec {
    fn from(args: &Args) -> Self {
        Self {
            subtitles: args.subtitles,
            sub_lang: args.sub_lang.clone(),
            sub_format: args.sub_format.clone(),
            sub_forced_only: args.sub_forced_only,
            sub_default: args.sub_default,
            sub_burnin: args.sub_burnin,
            sub_external_srt: args.sub_external_srt,
            ocr: args.ocr,
            ocr_lang: args.ocr_lang.clone(),
        }
    }
}

impl From<&Args> for crate::domain::entities::options::DiscSelectionSpec {
    fn from(args: &Args) -> Self {
        Self {
            title_number: args.title,
            start_chapter: args.start_chapter,
            end_chapter: args.end_chapter,
            split_chapters: args.split_chapters,
            angle: args.angle,
            rip_extras: args.rip_extras,
            sector_retries: args.sector_retries,
        }
    }
}

impl From<&Args> for crate::domain::entities::options::OutputNamingSpec {
    fn from(args: &Args) -> Self {
        Self {
            out_dir: args.out_dir.clone(),
            films_dir: args.films_dir.clone(),
            tv_dir: args.tv_dir.clone(),
            explicit_output: args.output.clone(),
            mkv: args.mkv,
            iso: args.iso,
            no_overwrite: args.no_overwrite,
        }
    }
}

impl Args {
    /// Builds a [`crate::domain::ports::post_processor::PostProcessContext`] domain value object from CLI configuration and rip details.
    pub fn to_post_process_context(
        &self,
        output_file: Option<std::path::PathBuf>,
        title: &str,
        year: Option<u32>,
        dvd_path: std::path::PathBuf,
        poster_bytes: Option<Vec<u8>>,
    ) -> crate::domain::ports::post_processor::PostProcessContext {
        let media_type = if self.tv { "TV Series" } else { "Movie" };
        crate::domain::ports::post_processor::PostProcessContext {
            output_file,
            title: title.to_string(),
            year,
            season: if self.tv { Some(self.season) } else { None },
            episode: if self.tv {
                Some(self.start_episode)
            } else {
                None
            },
            media_type: media_type.to_string(),
            poster_bytes,
            dvd_path,
            nfo_enabled: self.nfo,
            nfo_tags: self.tags.clone(),
            checksum_enabled: self.checksum,
            audit_log_path: self.audit_log.as_ref().map(std::path::PathBuf::from),
            auto_cleanup_days: self.auto_cleanup_days,
            post_script: self.post_script.clone(),
            media_servers_enabled: self.jellyfin_url.is_some()
                || self.plex_url.is_some()
                || self.emby_url.is_some(),
            jellyfin_url: self.jellyfin_url.clone(),
            jellyfin_key: self.jellyfin_key.clone(),
            plex_url: self.plex_url.clone(),
            plex_token: self.plex_token.clone(),
            emby_url: self.emby_url.clone(),
            emby_key: self.emby_key.clone(),
            no_eject: self.no_eject,
            eject_autoclose_secs: self.eject_autoclose,
            spindown: self.spindown,
        }
    }
}

#[cfg(test)]
#[allow(clippy::field_reassign_with_default)]
mod tests {
    use super::*;

    #[test]
    #[cfg(feature = "cli")]
    fn test_args_defaults() {
        let args = Args::default();
        assert_eq!(args.input, "D:\\");
        assert_eq!(args.out_dir, "Films");
        assert_eq!(args.title, 0);
        assert!(!args.transcode);
        assert_eq!(args.preset, "veryfast");
        assert!(!args.tv);
        assert!(!args.all_audio);
        assert!(!args.subtitles);
        assert!(!args.no_overwrite);
    }

    #[test]
    fn test_args_new_movie() {
        let args = Args::new_movie(
            "E:\\".to_string(),
            "MoviesOut".to_string(),
            2,
            true,
            "fast".to_string(),
            "custom_ffmpeg".to_string(),
        );

        assert_eq!(args.input, "E:\\");
        assert_eq!(args.out_dir, "MoviesOut");
        assert_eq!(args.title, 2);
        assert!(args.transcode);
        assert_eq!(args.preset, "fast");
        assert_eq!(args.ffmpeg, "custom_ffmpeg");
        assert!(!args.tv);
    }

    #[test]
    fn test_args_new_tv() {
        let args = Args::new_tv(
            "F:\\".to_string(),
            "TVOut".to_string(),
            1,
            3,
            5,
            false,
            "medium".to_string(),
            "ffmpeg".to_string(),
        );

        assert_eq!(args.input, "F:\\");
        assert_eq!(args.out_dir, "TVOut");
        assert_eq!(args.title, 1);
        assert!(args.tv);
        assert_eq!(args.season, 3);
        assert_eq!(args.start_episode, 5);
        assert!(!args.transcode);
    }

    #[test]
    #[cfg(feature = "cli")]
    fn test_args_search_flags() {
        let mut args = Args::default();
        assert!(args.search.is_none());
        assert!(args.imdb_id.is_none());
        assert!(args.select_index.is_none());

        args.search = Some("Kill Bill".to_string());
        args.imdb_id = Some("tt0266697".to_string());
        args.select_index = Some(1);

        assert_eq!(args.search.as_deref(), Some("Kill Bill"));
        assert_eq!(args.imdb_id.as_deref(), Some("tt0266697"));
        assert_eq!(args.select_index, Some(1));
    }

    #[test]
    fn test_transcode_and_disc_options_conversions() {
        let mut args = Args::default();
        args.transcode = true;
        args.codec = "av1".to_string();
        args.preset = "medium".to_string();
        args.deinterlace = true;
        args.min_free_gb = 50;
        args.no_eject = true;
        args.spindown = true;

        let transcode_opt: crate::domain::ports::transcoder::TranscodeOptions = (&args).into();
        assert!(transcode_opt.transcode);
        assert_eq!(transcode_opt.codec, "av1");
        assert_eq!(transcode_opt.preset, "medium");
        assert!(transcode_opt.deinterlace);

        let disc_opt: crate::domain::entities::disc::DiscOptions = (&args).into();
        assert_eq!(disc_opt.min_free_gb, 50);
        assert!(disc_opt.no_eject);
        assert!(disc_opt.spindown);

        // Convert back to Args
        let back_args = Args::from(&transcode_opt);
        assert!(back_args.transcode);
        assert_eq!(back_args.codec, "av1");
        assert_eq!(back_args.preset, "medium");

        let back_args_disc = Args::from(&disc_opt);
        assert_eq!(back_args_disc.min_free_gb, 50);
        assert!(back_args_disc.no_eject);
    }

    #[test]
    fn test_apply_encoding_options() {
        let mut args = Args::default();
        let enc_opts = EncodingOptions {
            codec: "hevc".to_string(),
            profile: "high".to_string(),
            deinterlace: true,
            deinterlace_algo: Some("yadif".to_string()),
            denoise: true,
            hwaccel_fallback: true,
            norm_target: Some(-14),
            audio_downmix: Some("5.1".to_string()),
            ..Default::default()
        };
        args.apply_encoding_options(enc_opts);
        assert_eq!(args.codec, "hevc");
        assert_eq!(args.profile, "high");
        assert!(args.deinterlace);
        assert_eq!(args.deinterlace_algo.as_deref(), Some("yadif"));
        assert!(args.denoise);
        assert!(args.hwaccel_fallback);
        assert_eq!(args.norm_target, Some(-14));
        assert_eq!(args.audio_downmix.as_deref(), Some("5.1"));
    }

    #[test]
    fn test_domain_specs_conversion_and_post_process_context() {
        let mut args = Args::default();
        args.codec = "hevc".to_string();
        args.crf = Some(20);
        args.auto_crop = true;
        args.detelecine = true;
        args.all_audio = true;
        args.subtitles = true;
        args.start_chapter = Some(2);
        args.end_chapter = Some(5);
        args.mkv = true;
        args.tv = true;
        args.season = 3;
        args.start_episode = 4;
        args.nfo = true;

        let video = crate::domain::entities::options::VideoEncodingSpec::from(&args);
        assert_eq!(video.codec, "hevc");
        assert_eq!(video.crf, Some(20));

        let filters = crate::domain::entities::options::VideoFilterSpec::from(&args);
        assert!(filters.auto_crop);
        assert!(filters.detelecine);

        let audio = crate::domain::entities::options::AudioEncodingSpec::from(&args);
        assert!(audio.all_audio);

        let subs = crate::domain::entities::options::SubtitleSpec::from(&args);
        assert!(subs.subtitles);

        let disc = crate::domain::entities::options::DiscSelectionSpec::from(&args);
        assert_eq!(disc.start_chapter, Some(2));
        assert_eq!(disc.end_chapter, Some(5));

        let naming = crate::domain::entities::options::OutputNamingSpec::from(&args);
        assert!(naming.mkv);

        let post_ctx = args.to_post_process_context(
            Some(std::path::PathBuf::from("tv.mp4")),
            "Lost",
            Some(2004),
            std::path::PathBuf::from("E:\\"),
            None,
        );
        assert_eq!(post_ctx.media_type, "TV Series");
        assert_eq!(post_ctx.title, "Lost");
        assert_eq!(post_ctx.season, Some(3));
        assert_eq!(post_ctx.episode, Some(4));
        assert!(post_ctx.nfo_enabled);
    }

    #[test]
    fn test_resolve_effective_transcode_combinations() {
        // Explicit transcode flag always enables transcoding
        assert!(resolve_effective_transcode(
            true, "makemkv", "archival", "copy"
        ));
        // Hybrid makemkv+ffmpeg (and aliases) always enables transcoding
        assert!(resolve_effective_transcode(
            false,
            "makemkv+ffmpeg",
            "archival",
            "copy"
        ));
        assert!(resolve_effective_transcode(
            false,
            "makemkv-compress",
            "archival",
            "copy"
        ));
        // Archival profile or copy codec without transcode flag stays lossless
        assert!(!resolve_effective_transcode(
            false, "ffmpeg", "archival", "h264"
        ));
        assert!(!resolve_effective_transcode(
            false, "ffmpeg", "balanced", "copy"
        ));
        assert!(!resolve_effective_transcode(
            false, "makemkv", "ARCHIVAL", "COPY"
        ));
        // Non-archival profile + non-copy codec enables transcoding
        assert!(resolve_effective_transcode(
            false, "ffmpeg", "balanced", "h264"
        ));
        assert!(resolve_effective_transcode(
            false,
            "handbrake",
            "high",
            "hevc"
        ));
    }

    #[test]
    fn test_encoding_and_transcode_options_macro_roundtrip() {
        let mut src = Args::default();
        src.transcode = true;
        src.codec = "av1".to_string();
        src.preset = "veryslow".to_string();
        src.crf = Some(23);
        src.profile = "compact".to_string();
        src.hwaccel = "nvenc".to_string();
        src.hwaccel_fallback = true;
        src.deinterlace = true;
        src.deinterlace_algo = Some("bwdif".to_string());
        src.auto_crop = true;
        src.denoise = true;
        src.detelecine = true;
        src.dual_audio = true;
        src.audio_lang = Some("jpn".to_string());
        src.auto_audio_pref = Some("dts,ac3".to_string());
        src.all_audio = true;
        src.audio_track = Some(2);
        src.audio_title = Some("Japanese 5.1".to_string());
        src.audio_downmix = Some("stereo".to_string());
        src.normalize_audio = true;
        src.norm_target = Some(-16);
        src.subtitles = true;
        src.sub_lang = Some("eng".to_string());
        src.sub_format = Some("srt".to_string());
        src.ocr = true;
        src.sub_burnin = true;
        src.sub_forced_only = true;
        src.sub_default = true;
        src.start_chapter = Some(2);
        src.end_chapter = Some(8);
        src.split_chapters = true;
        src.angle = Some(2);
        src.mkv = true;
        src.tonemap = Some("hable".to_string());
        src.target_size_mb = Some(4096);
        src.ignore_errors = true;
        src.sector_retries = 5;

        // EncodingOptions round-trip
        let enc = src.build_encoding_options();
        let mut dst_enc = Args::default();
        dst_enc.apply_encoding_options(enc);
        assert_eq!(dst_enc.codec, "av1");
        assert_eq!(dst_enc.crf, Some(23));
        assert_eq!(dst_enc.deinterlace_algo.as_deref(), Some("bwdif"));
        assert_eq!(dst_enc.audio_title.as_deref(), Some("Japanese 5.1"));
        assert_eq!(dst_enc.tonemap.as_deref(), Some("hable"));
        assert_eq!(dst_enc.sector_retries, 5);
        assert!(dst_enc.sub_burnin);
        assert!(dst_enc.sub_forced_only);
        assert!(dst_enc.sub_default);
        assert!(dst_enc.dual_audio);

        // TranscodeOptions round-trip
        let trans: crate::domain::ports::transcoder::TranscodeOptions = (&src).into();
        let dst_trans = Args::from(&trans);
        assert_eq!(dst_trans.codec, "av1");
        assert_eq!(dst_trans.preset, "veryslow");
        assert_eq!(dst_trans.crf, Some(23));
        assert_eq!(dst_trans.audio_track, Some(2));
        assert_eq!(dst_trans.auto_audio_pref.as_deref(), Some("dts,ac3"));
        assert_eq!(dst_trans.sub_format.as_deref(), Some("srt"));
        assert_eq!(dst_trans.start_chapter, Some(2));
        assert_eq!(dst_trans.end_chapter, Some(8));
        assert_eq!(dst_trans.target_size_mb, Some(4096));
        assert!(dst_trans.split_chapters);
        assert!(dst_trans.ignore_errors);
    }
}
