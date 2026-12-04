//! Canonical default configuration values shared across CLI, TOML config, domain specs, and GUI.

/// Default CLI positional input value (cross-platform optical drive auto-detection).
pub const DEFAULT_CLI_INPUT: &str = "auto";

/// Default programmatic `Args::default()` drive path.
pub const DEFAULT_ARGS_INPUT: &str = "D:\\";

/// Default root destination directory for ripped media.
pub const DEFAULT_OUT_DIR: &str = "Films";

/// Default subfolder name for Movie / Film rips.
pub const DEFAULT_FILMS_DIR: &str = "Films";

/// Default subfolder name for TV Series rips.
pub const DEFAULT_TV_DIR: &str = "TV";

/// Default video codec identifier.
pub const DEFAULT_CODEC: &str = "h264";

/// Default transcoding quality profile.
pub const DEFAULT_PROFILE: &str = "standard";

/// Default encoder speed preset.
pub const DEFAULT_PRESET: &str = "veryfast";

/// Default optical ripping/transcoding engine selector.
pub const DEFAULT_ENGINE: &str = "auto";

/// Default FFmpeg binary name.
pub const DEFAULT_FFMPEG_BIN: &str = "ffmpeg";

/// Default HandBrakeCLI binary name.
pub const DEFAULT_HANDBRAKE_BIN: &str = "HandBrakeCLI";

/// Default MakeMKV CLI binary name.
pub const DEFAULT_MAKEMKV_BIN: &str = "makemkvcon";

/// Default hardware acceleration mode.
pub const DEFAULT_HWACCEL: &str = "copy";

/// Default Tesseract OCR binary name.
pub const DEFAULT_TESSERACT_BIN: &str = "tesseract";

/// Default ISO-639-2 OCR language code.
pub const DEFAULT_OCR_LANG: &str = "eng";

/// Default optical drive acoustic noise profile.
pub const DEFAULT_ACOUSTIC_PROFILE: &str = "balanced";

/// Default TV season number.
pub const DEFAULT_SEASON: u32 = 1;

/// Default TV starting episode number.
pub const DEFAULT_START_EPISODE: u32 = 1;

/// Default minimum free disk space threshold in GiB before starting a rip.
pub const DEFAULT_MIN_FREE_GB: u64 = 10;

/// Default number of sector-level read retries on damaged optical discs.
pub const DEFAULT_SECTOR_RETRIES: u32 = 2;

/// Default subtitle stream format identifier.
pub const DEFAULT_SUB_FORMAT: &str = "dvdsub";

/// Default motion-adaptive deinterlacing filter algorithm.
pub const DEFAULT_DEINTERLACE_ALGO: &str = "bwdif";

/// Default EBU R128 loudness normalization target in LUFS.
pub const DEFAULT_NORM_TARGET: f64 = -23.0;

/// Default local bind address for the embedded REST API & dashboard server.
pub const DEFAULT_API_BIND_ADDR: &str = "127.0.0.1:8080";
