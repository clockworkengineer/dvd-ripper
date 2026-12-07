//! Persistent TOML configuration file loader and merger for `dvd-ripper` user defaults.

use crate::cli::Args;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Application configuration structure stored in `~/.dvd-ripper/config.toml` or explicit `--config` path.
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct AppConfig {
    /// Default destination root directory for ripped media.
    pub out_dir: Option<String>,
    /// Subfolder name for movie rips within `out_dir`.
    pub films_dir: Option<String>,
    /// Subfolder name for TV series rips within `out_dir`.
    pub tv_dir: Option<String>,
    /// Default video codec identifier (e.g. `h264`, `hevc`, `av1`, `copy`).
    pub codec: Option<String>,
    /// Default transcoding preset profile (e.g. `standard`, `archival`, `plex`, `mobile`).
    pub profile: Option<String>,
    /// Default FFmpeg encoder speed preset (e.g. `veryfast`, `fast`, `medium`).
    pub preset: Option<String>,
    /// Default optical ripping engine (e.g. `auto`, `ffmpeg`, `handbrake`, `makemkv`).
    pub engine: Option<String>,
    /// Custom path or command name for the `HandBrakeCLI` executable.
    #[serde(default, alias = "handbrake_path")]
    pub handbrake: Option<String>,
    /// Custom path or command name for the MakeMKV CLI (`makemkvcon`) executable.
    #[serde(default, alias = "makemkv_path")]
    pub makemkv: Option<String>,
    /// Optional MQTT broker address (`host:port`) for smart-home telemetry.
    pub mqtt_broker: Option<String>,
    /// Optional HTTP webhook URL for rip lifecycle notifications.
    pub webhook_url: Option<String>,
    /// Optional Bearer API key securing the embedded REST API endpoints.
    pub api_key: Option<String>,
    /// Optional Plex server base URL for post-rip library scans.
    pub plex_url: Option<String>,
    /// Optional Plex authentication token (`X-Plex-Token`).
    pub plex_token: Option<String>,
    /// Optional Jellyfin server base URL for post-rip library scans.
    pub jellyfin_url: Option<String>,
    /// Optional Jellyfin API key.
    pub jellyfin_key: Option<String>,
    /// Optional Emby server base URL for post-rip library scans.
    pub emby_url: Option<String>,
    /// Optional Emby API key.
    pub emby_key: Option<String>,
    /// Optional external post-processing script path executed after rip completion.
    pub post_script: Option<String>,
    /// Whether to automatically track cumulative TV episode numbers across multi-disc box sets.
    pub auto_boxset: Option<bool>,
    /// Whether to enable motion-adaptive video deinterlacing.
    pub deinterlace: Option<bool>,
    /// Preferred deinterlacing filter algorithm (`bwdif`, `yadif`, or `w3fdif`).
    pub deinterlace_algo: Option<String>,
    /// Whether to apply 3D spatial/temporal video denoising (`hqdn3d`).
    pub denoise: Option<bool>,
    /// Minimum free disk space threshold in gigabytes required before starting a rip.
    pub min_free_gb: Option<u64>,
    /// Whether to suppress automatic optical tray ejection after a rip finishes.
    pub no_eject: Option<bool>,
    /// Whether to extract only forced subtitle tracks.
    pub sub_forced_only: Option<bool>,
    /// Whether to save extracted subtitles as external `.srt` sidecar files.
    pub sub_external_srt: Option<bool>,
    /// Optional 1-based audio stream track index to select.
    pub audio_track: Option<u32>,
    /// Optional file path for structured JSON-Lines rip audit logs.
    pub audit_log: Option<String>,
    /// Whether to issue an optical drive motor spindown command upon completion.
    pub spindown: Option<bool>,
    /// Whether to mark the extracted subtitle stream as default in the container.
    pub sub_default: Option<bool>,
    /// Comma-separated custom metadata tags written into generated `.nfo` sidecar files.
    pub tags: Option<String>,
    /// Whether to generate a `.sha256` integrity checksum sidecar file.
    pub checksum: Option<bool>,
    /// Fallback output directory used when `out_dir` has insufficient free disk space.
    pub fallback_out_dir: Option<String>,
    /// Whether to hard-burn subtitles directly into the video frames.
    pub sub_burnin: Option<bool>,
    /// Target integrated loudness in LUFS for audio normalization (e.g. `-16`, `-23`).
    pub norm_target: Option<i32>,
    /// Optional delay in seconds before automatically closing an ejected optical tray.
    pub eject_autoclose: Option<u64>,
    /// Optional `PATTERN:REPLACEMENT` regex rule applied when cleaning disc volume labels.
    pub label_regex_replace: Option<String>,
    /// Optional audio channel downmix matrix (e.g. `stereo`, `mono`, `headphone`).
    pub audio_downmix: Option<String>,
    /// Optional retention window in days for pruning old rip history entries and artifacts.
    pub auto_cleanup_days: Option<u64>,
    /// Comma-separated list of optical drive paths monitored by multi-drive daemon mode.
    pub drive_pool: Option<String>,
    /// Whether daemon mode automatically identifies and rips newly inserted discs.
    pub auto_rip: Option<bool>,
    /// Optional SDR tonemapping algorithm curve (`mobius`, `hable`, `reinhard`).
    pub tonemap: Option<String>,
    /// Whether to run subtitle OCR to convert DVD bitmap subtitles into `.srt` text.
    pub ocr: Option<bool>,
    /// Target Tesseract language code for subtitle OCR (e.g. `eng`, `fra`).
    pub ocr_lang: Option<String>,
    /// Custom path or command name for the Tesseract OCR executable.
    pub tesseract: Option<String>,
    /// Whether to ignore read errors and discard corrupt packets on scratched discs.
    pub ignore_errors: Option<bool>,
    /// Whether to dump a 1:1 archival `.iso` disc image by default.
    pub iso: Option<bool>,
    /// Whether to automatically detect and crop black letterbox or pillarbox bars.
    #[serde(default)]
    pub auto_crop: Option<bool>,
    /// Whether to apply Inverse Telecine (IVTC) filtering to NTSC telecined content.
    #[serde(default)]
    pub detelecine: Option<bool>,
    /// Optional custom Constant Rate Factor (`0..=51`) overriding profile quality defaults.
    #[serde(default)]
    pub crf: Option<u8>,
    /// Whether to spool optical discs to local storage before background transcoding.
    #[serde(default)]
    pub spool: Option<bool>,
    /// Number of sector-level read retries attempted during scratched-disc ISO rescue.
    #[serde(default)]
    pub sector_retries: Option<u32>,
    /// Optical drive rotational speed and acoustic noise profile (`silent`, `balanced`, `turbo`).
    #[serde(default)]
    pub acoustic_profile: Option<String>,
    /// Whether to produce both lossless archival and compressed outputs in a single pass.
    #[serde(default)]
    pub dual_output: Option<bool>,
    /// Persisted horizontal screen position of the desktop GUI window.
    #[serde(default)]
    pub window_pos_x: Option<f32>,
    /// Persisted vertical screen position of the desktop GUI window.
    #[serde(default)]
    pub window_pos_y: Option<f32>,
    /// Persisted width of the desktop GUI window in logical pixels.
    #[serde(default)]
    pub window_width: Option<f32>,
    /// Persisted height of the desktop GUI window in logical pixels.
    #[serde(default)]
    pub window_height: Option<f32>,
    /// Whether the desktop GUI window was maximized when last closed.
    #[serde(default)]
    pub window_maximized: Option<bool>,
    /// Persisted `[x, y, width, height]` rectangles for floating GUI subwindows keyed by ID.
    #[serde(default)]
    pub subwindow_rects: Option<std::collections::BTreeMap<String, [f32; 4]>>,
    /// Optional path to the application file log.
    #[serde(default)]
    pub log_file: Option<String>,
    /// Whether persistent file logging is enabled.
    #[serde(default)]
    pub file_log_enabled: Option<bool>,
    /// Bind address (`host:port`) for the embedded daemon HTTP REST API server.
    #[serde(default)]
    pub api_bind_addr: Option<String>,
    /// Persisted GUI complexity toggle (`true` = Simple Mode, `false` = Advanced Mode).
    #[serde(default)]
    pub simple_mode: Option<bool>,
    /// Recently chosen output directories for quick recall in the GUI (up to 5).
    #[serde(default)]
    pub recent_out_dirs: Option<Vec<String>>,
    /// Recently searched movie/TV titles for quick recall in the GUI (up to 5).
    #[serde(default)]
    pub recent_searches: Option<Vec<String>>,
}

impl std::fmt::Debug for AppConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppConfig")
            .field("out_dir", &self.out_dir)
            .field("films_dir", &self.films_dir)
            .field("tv_dir", &self.tv_dir)
            .field("codec", &self.codec)
            .field("profile", &self.profile)
            .field("preset", &self.preset)
            .field("engine", &self.engine)
            .field("api_bind_addr", &self.api_bind_addr)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("plex_url", &self.plex_url)
            .field(
                "plex_token",
                &self.plex_token.as_ref().map(|_| "[REDACTED]"),
            )
            .field("jellyfin_url", &self.jellyfin_url)
            .field(
                "jellyfin_key",
                &self.jellyfin_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("emby_url", &self.emby_url)
            .field("emby_key", &self.emby_key.as_ref().map(|_| "[REDACTED]"))
            .finish_non_exhaustive()
    }
}

impl AppConfig {
    /// Clamps numeric fields and strips control characters to harden untrusted TOML config files.
    pub fn sanitize_bounds(&mut self) {
        if let Some(ref mut target) = self.norm_target {
            *target = (*target).clamp(-70, -5);
        }
        if let Some(ref mut secs) = self.eject_autoclose {
            *secs = (*secs).min(3600);
        }
        if let Some(ref mut days) = self.auto_cleanup_days {
            *days = (*days).min(3650);
        }
        if let Some(ref mut gb) = self.min_free_gb {
            *gb = (*gb).min(100_000);
        }
        let strip_ctrl = |opt: &mut Option<String>| {
            if let Some(val) = opt
                && val.chars().any(|c| c.is_control() || c == '\0')
            {
                *val = val
                    .chars()
                    .filter(|c| !c.is_control() && *c != '\0')
                    .collect();
            }
        };
        strip_ctrl(&mut self.out_dir);
        strip_ctrl(&mut self.films_dir);
        strip_ctrl(&mut self.tv_dir);
        strip_ctrl(&mut self.codec);
        strip_ctrl(&mut self.profile);
        strip_ctrl(&mut self.preset);
        strip_ctrl(&mut self.engine);
        strip_ctrl(&mut self.handbrake);
        strip_ctrl(&mut self.makemkv);
        strip_ctrl(&mut self.post_script);
        strip_ctrl(&mut self.api_bind_addr);
    }
}

fn try_load_config_file(path: &Path) -> Option<AppConfig> {
    if !path.exists() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path)
            && (meta.permissions().mode() & 0o077) != 0
        {
            eprintln!(
                "[Config Security Warning] Configuration file '{}' is group/world-accessible; recommend `chmod 600`.",
                path.display()
            );
        }
    }
    match crate::infrastructure::storage::fs_util::read_to_string_capped(
        path,
        crate::infrastructure::storage::fs_util::MAX_CONFIG_FILE_BYTES,
    ) {
        Ok(content) => match parse_config_toml(&content) {
            Ok(mut cfg) => {
                cfg.sanitize_bounds();
                Some(cfg)
            }
            Err(e) => {
                eprintln!(
                    "[Config Warning] Failed to parse TOML configuration '{}': {}",
                    path.display(),
                    e
                );
                None
            }
        },
        Err(e) => {
            eprintln!(
                "[Config Warning] Failed to read configuration '{}': {}",
                path.display(),
                e
            );
            None
        }
    }
}

/// Loads configuration strictly from an explicit `--config` path or `~/.dvd-ripper/config.toml`.
///
/// Does **not** auto-load untrusted `./dvd-ripper.toml` from the current working directory
/// unless explicitly requested via `custom_path`.
pub fn load_config(custom_path: Option<&str>) -> AppConfig {
    if let Some(path_str) = custom_path {
        if let Some(cfg) = try_load_config_file(Path::new(path_str)) {
            return cfg;
        }
        eprintln!(
            "[Config Warning] Explicit config path '{}' could not be loaded; falling back to defaults.",
            path_str
        );
        return AppConfig::default();
    }

    let home_config = crate::infrastructure::storage::get_app_data_dir().join("config.toml");
    if let Some(cfg) = try_load_config_file(&home_config) {
        return cfg;
    }

    AppConfig::default()
}

/// Returns the default global configuration file path (~/.dvd-ripper/config.toml).
pub fn get_default_config_path() -> std::path::PathBuf {
    crate::infrastructure::storage::get_app_data_dir().join("config.toml")
}

/// Saves an AppConfig struct to the default configuration file (~/.dvd-ripper/config.toml).
pub fn save_default_config(config: &AppConfig) -> anyhow::Result<()> {
    let target = get_default_config_path();
    save_config(config, &target)
}

/// Saves an AppConfig struct to TOML file using atomic write with owner-only (`0o600` Unix) permissions.
pub fn save_config(config: &AppConfig, target_path: &Path) -> anyhow::Result<()> {
    let toml_str = toml::to_string_pretty(config)?;
    crate::infrastructure::storage::fs_util::atomic_write_private_file(target_path, toml_str)?;
    Ok(())
}

/// Parses TOML content string into an AppConfig struct.
pub fn parse_config_toml(content: &str) -> anyhow::Result<AppConfig> {
    let cfg: AppConfig = toml::from_str(content)?;
    Ok(cfg)
}

macro_rules! merge_str_default {
    ($args:expr, $config:expr, $field:ident, $default:expr) => {
        if let Some(ref val) = $config.$field
            && $args.$field == $default
        {
            $args.$field = val.clone();
        }
    };
}

macro_rules! merge_opt {
    ($args:expr, $config:expr, $field:ident) => {
        if $args.$field.is_none() && $config.$field.is_some() {
            $args.$field = $config.$field.clone();
        }
    };
}

macro_rules! merge_bool {
    ($args:expr, $config:expr, $field:ident) => {
        if let Some(val) = $config.$field
            && !$args.$field
        {
            $args.$field = val;
        }
    };
}

macro_rules! merge_num_default {
    ($args:expr, $config:expr, $field:ident, $default:expr) => {
        if let Some(val) = $config.$field
            && $args.$field == $default
        {
            $args.$field = val;
        }
    };
}

/// Merges loaded TOML config options into CLI Args if CLI flags were omitted.
pub fn apply_config_defaults(args: &mut Args, config: &AppConfig) {
    use crate::domain::defaults::{
        DEFAULT_ACOUSTIC_PROFILE, DEFAULT_CODEC, DEFAULT_ENGINE, DEFAULT_FILMS_DIR,
        DEFAULT_HANDBRAKE_BIN, DEFAULT_MAKEMKV_BIN, DEFAULT_MIN_FREE_GB, DEFAULT_OCR_LANG,
        DEFAULT_OUT_DIR, DEFAULT_PRESET, DEFAULT_PROFILE, DEFAULT_SECTOR_RETRIES,
        DEFAULT_TESSERACT_BIN, DEFAULT_TV_DIR,
    };

    merge_str_default!(args, config, out_dir, DEFAULT_OUT_DIR);
    merge_str_default!(args, config, films_dir, DEFAULT_FILMS_DIR);
    merge_str_default!(args, config, tv_dir, DEFAULT_TV_DIR);
    merge_str_default!(args, config, codec, DEFAULT_CODEC);
    if let Some(ref addr) = config.api_bind_addr
        && args.api_bind == crate::domain::defaults::DEFAULT_API_BIND_ADDR
    {
        args.api_bind = addr.clone();
    }
    // Allow environment variables to supply secrets without exposing them in process command lines.
    if args.api_key.is_none() {
        args.api_key = std::env::var("DVD_RIPPER_API_KEY")
            .ok()
            .filter(|s| !s.trim().is_empty());
    }
    if args.webhook_secret.is_none() {
        args.webhook_secret = std::env::var("DVD_RIPPER_WEBHOOK_SECRET")
            .ok()
            .filter(|s| !s.trim().is_empty());
    }
    if args.plex_token.is_none() {
        args.plex_token = std::env::var("DVD_RIPPER_PLEX_TOKEN")
            .ok()
            .filter(|s| !s.trim().is_empty());
    }
    if args.jellyfin_key.is_none() {
        args.jellyfin_key = std::env::var("DVD_RIPPER_JELLYFIN_KEY")
            .ok()
            .filter(|s| !s.trim().is_empty());
    }
    if args.emby_key.is_none() {
        args.emby_key = std::env::var("DVD_RIPPER_EMBY_KEY")
            .ok()
            .filter(|s| !s.trim().is_empty());
    }
    merge_str_default!(args, config, profile, DEFAULT_PROFILE);
    merge_str_default!(args, config, preset, DEFAULT_PRESET);
    merge_str_default!(args, config, engine, DEFAULT_ENGINE);
    merge_str_default!(args, config, handbrake, DEFAULT_HANDBRAKE_BIN);
    merge_str_default!(args, config, makemkv, DEFAULT_MAKEMKV_BIN);
    merge_str_default!(args, config, ocr_lang, DEFAULT_OCR_LANG);
    merge_str_default!(args, config, tesseract, DEFAULT_TESSERACT_BIN);
    merge_str_default!(args, config, acoustic_profile, DEFAULT_ACOUSTIC_PROFILE);

    merge_opt!(args, config, mqtt_broker);
    merge_opt!(args, config, webhook_url);
    merge_opt!(args, config, api_key);
    merge_opt!(args, config, plex_url);
    merge_opt!(args, config, plex_token);
    merge_opt!(args, config, jellyfin_url);
    merge_opt!(args, config, jellyfin_key);
    merge_opt!(args, config, emby_url);
    merge_opt!(args, config, emby_key);
    merge_opt!(args, config, post_script);
    merge_opt!(args, config, deinterlace_algo);
    merge_opt!(args, config, audio_track);
    merge_opt!(args, config, audit_log);
    merge_opt!(args, config, tags);
    merge_opt!(args, config, fallback_out_dir);
    merge_opt!(args, config, norm_target);
    merge_opt!(args, config, eject_autoclose);
    merge_opt!(args, config, label_regex_replace);
    merge_opt!(args, config, audio_downmix);
    merge_opt!(args, config, auto_cleanup_days);
    merge_opt!(args, config, drive_pool);
    merge_opt!(args, config, tonemap);
    merge_opt!(args, config, crf);

    merge_bool!(args, config, auto_boxset);
    merge_bool!(args, config, deinterlace);
    merge_bool!(args, config, denoise);
    merge_bool!(args, config, no_eject);
    merge_bool!(args, config, sub_forced_only);
    merge_bool!(args, config, sub_external_srt);
    merge_bool!(args, config, spindown);
    merge_bool!(args, config, sub_default);
    merge_bool!(args, config, checksum);
    merge_bool!(args, config, sub_burnin);
    merge_bool!(args, config, auto_rip);
    merge_bool!(args, config, ocr);
    merge_bool!(args, config, iso);
    merge_bool!(args, config, auto_crop);
    merge_bool!(args, config, detelecine);
    merge_bool!(args, config, spool);
    merge_bool!(args, config, dual_output);

    merge_num_default!(args, config, min_free_gb, DEFAULT_MIN_FREE_GB);
    merge_num_default!(args, config, sector_retries, DEFAULT_SECTOR_RETRIES);

    if let Some(val) = config.ignore_errors {
        args.ignore_errors = val;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_config_toml() {
        let toml_str = r#"
            out_dir = "Movies"
            codec = "hevc"
            profile = "plex"
            mqtt_broker = "192.168.1.50:1883"
            api_key = "secret_key"
            log_file = "C:/Logs/dvd.log"
            file_log_enabled = true
        "#;

        let cfg = parse_config_toml(toml_str).unwrap();
        assert_eq!(cfg.out_dir, Some("Movies".to_string()));
        assert_eq!(cfg.codec, Some("hevc".to_string()));
        assert_eq!(cfg.profile, Some("plex".to_string()));
        assert_eq!(cfg.mqtt_broker, Some("192.168.1.50:1883".to_string()));
        assert_eq!(cfg.api_key, Some("secret_key".to_string()));
        assert_eq!(cfg.log_file, Some("C:/Logs/dvd.log".to_string()));
        assert_eq!(cfg.file_log_enabled, Some(true));
    }

    #[test]
    fn test_apply_config_defaults() {
        let mut args = Args::default();
        let cfg = AppConfig {
            out_dir: Some("CustomMedia".to_string()),
            films_dir: Some("Movies".to_string()),
            tv_dir: Some("Series".to_string()),
            codec: Some("av1".to_string()),
            api_key: Some("test_api_key".to_string()),
            ocr: Some(true),
            ocr_lang: Some("fra".to_string()),
            tesseract: Some("tesseract-ocr".to_string()),
            ..Default::default()
        };

        apply_config_defaults(&mut args, &cfg);
        assert_eq!(args.out_dir, "CustomMedia");
        assert_eq!(args.films_dir, "Movies");
        assert_eq!(args.tv_dir, "Series");
        assert_eq!(args.codec, "av1");
        assert_eq!(args.api_key, Some("test_api_key".to_string()));
        assert!(args.ocr);
        assert_eq!(args.ocr_lang, "fra");
        assert_eq!(args.tesseract, "tesseract-ocr");
    }

    #[test]
    fn test_apply_config_all_branches() {
        let mut args = Args::default();
        let cfg = AppConfig {
            profile: Some("jellyfin".to_string()),
            webhook_url: Some("http://webhook.local".to_string()),
            plex_url: Some("http://plex.local".to_string()),
            jellyfin_url: Some("http://jf.local".to_string()),
            emby_url: Some("http://emby.local".to_string()),
            deinterlace: Some(true),
            deinterlace_algo: Some("bwdif".to_string()),
            denoise: Some(true),
            min_free_gb: Some(25),
            no_eject: Some(true),
            sub_forced_only: Some(true),
            sub_external_srt: Some(true),
            audio_track: Some(2),
            audit_log: Some("audit.log".to_string()),
            spindown: Some(true),
            sub_default: Some(true),
            tags: Some("Action".to_string()),
            checksum: Some(true),
            fallback_out_dir: Some("Fallback".to_string()),
            sub_burnin: Some(true),
            norm_target: Some(-16),
            eject_autoclose: Some(15),
            label_regex_replace: Some("s/foo/bar/".to_string()),
            audio_downmix: Some("stereo".to_string()),
            auto_cleanup_days: Some(30),
            drive_pool: Some("D:,E:".to_string()),
            auto_rip: Some(true),
            tonemap: Some("mobius".to_string()),
            ignore_errors: Some(true),
            iso: Some(true),
            ..Default::default()
        };

        apply_config_defaults(&mut args, &cfg);
        assert_eq!(args.profile, "jellyfin");
        assert_eq!(args.webhook_url, Some("http://webhook.local".to_string()));
        assert!(args.deinterlace);
        assert_eq!(args.deinterlace_algo.as_deref(), Some("bwdif"));
        assert!(args.denoise);
        assert_eq!(args.min_free_gb, 25);
        assert!(args.no_eject);
        assert!(args.sub_forced_only);
        assert!(args.sub_external_srt);
        assert_eq!(args.audio_track, Some(2));
        assert!(args.spindown);
        assert!(args.sub_default);
        assert!(args.checksum);
        assert!(args.sub_burnin);
        assert_eq!(args.norm_target, Some(-16));
        assert_eq!(args.eject_autoclose, Some(15));
        assert_eq!(args.audio_downmix, Some("stereo".to_string()));
        assert_eq!(args.auto_cleanup_days, Some(30));
        assert_eq!(args.drive_pool, Some("D:,E:".to_string()));
        assert!(args.auto_rip);
        assert!(args.ignore_errors);
        assert!(args.iso);
    }

    #[test]
    fn test_config_file_persistence_and_repo() {
        let temp = std::env::temp_dir().join(format!(
            "test_config_{}.toml",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cfg = AppConfig {
            out_dir: Some("C:\\Saved".to_string()),
            codec: Some("hevc".to_string()),
            ..Default::default()
        };

        let res = save_config(&cfg, &temp);
        assert!(res.is_ok());

        let loaded = load_config(Some(&temp.to_string_lossy()));
        assert_eq!(loaded.out_dir, Some("C:\\Saved".to_string()));
        assert_eq!(loaded.codec, Some("hevc".to_string()));

        let _ = get_default_config_path();
        let _ = std::fs::remove_file(&temp);
    }

    #[test]
    fn test_config_window_geometry_and_subwindow_rects_persistence() {
        let mut sub_rects = std::collections::BTreeMap::new();
        sub_rects.insert("help_modal".to_string(), [120.0, 80.0, 620.0, 480.0]);
        let cfg = AppConfig {
            window_pos_x: Some(150.0),
            window_pos_y: Some(90.0),
            window_width: Some(1024.0),
            window_height: Some(960.0),
            window_maximized: Some(false),
            subwindow_rects: Some(sub_rects),
            ..Default::default()
        };

        let toml_str = toml::to_string_pretty(&cfg).unwrap();
        let parsed = parse_config_toml(&toml_str).unwrap();
        assert_eq!(parsed.window_pos_x, Some(150.0));
        assert_eq!(parsed.window_pos_y, Some(90.0));
        assert_eq!(parsed.window_width, Some(1024.0));
        assert_eq!(parsed.window_height, Some(960.0));
        assert_eq!(parsed.window_maximized, Some(false));
        assert_eq!(
            parsed
                .subwindow_rects
                .as_ref()
                .and_then(|m| m.get("help_modal"))
                .copied(),
            Some([120.0, 80.0, 620.0, 480.0])
        );
    }

    #[test]
    fn test_config_sanitize_bounds_debug_redaction_and_precedence() {
        use crate::domain::ports::testing::TestTempDir;

        let mut cfg = AppConfig {
            out_dir: Some("Films\x00\nDir".to_string()),
            codec: Some("hevc\r".to_string()),
            post_script: Some("hook.bat\x07".to_string()),
            api_bind_addr: Some("127.0.0.1:8080\n".to_string()),
            norm_target: Some(-200),
            eject_autoclose: Some(99_999),
            auto_cleanup_days: Some(99_999),
            min_free_gb: Some(999_999),
            api_key: Some("TOP_SECRET_API_KEY".to_string()),
            plex_token: Some("TOP_SECRET_PLEX".to_string()),
            jellyfin_key: Some("TOP_SECRET_JF".to_string()),
            emby_key: Some("TOP_SECRET_EMBY".to_string()),
            ..Default::default()
        };

        // Debug must redact all secret fields
        let dbg = format!("{:?}", cfg);
        assert!(!dbg.contains("TOP_SECRET_API_KEY"));
        assert!(!dbg.contains("TOP_SECRET_PLEX"));
        assert!(!dbg.contains("TOP_SECRET_JF"));
        assert!(!dbg.contains("TOP_SECRET_EMBY"));
        assert!(dbg.contains("[REDACTED]"));

        // sanitize_bounds clamps numeric values and strips control characters
        cfg.sanitize_bounds();
        assert_eq!(cfg.out_dir.as_deref(), Some("FilmsDir"));
        assert_eq!(cfg.codec.as_deref(), Some("hevc"));
        assert_eq!(cfg.post_script.as_deref(), Some("hook.bat"));
        assert_eq!(cfg.api_bind_addr.as_deref(), Some("127.0.0.1:8080"));
        assert_eq!(cfg.norm_target, Some(-70));
        assert_eq!(cfg.eject_autoclose, Some(3600));
        assert_eq!(cfg.auto_cleanup_days, Some(3650));
        assert_eq!(cfg.min_free_gb, Some(100_000));

        // Explicit non-default CLI arguments must NOT be overwritten by config defaults
        let mut args = Args::default();
        args.out_dir = "ExplicitCliDir".to_string();
        args.codec = "av1".to_string();
        args.api_bind = "127.0.0.1:9999".to_string();
        apply_config_defaults(&mut args, &cfg);
        assert_eq!(args.out_dir, "ExplicitCliDir");
        assert_eq!(args.codec, "av1");
        assert_eq!(args.api_bind, "127.0.0.1:9999");

        // Missing or corrupt explicit config file falls back gracefully to default
        let dir = TestTempDir::new("config_corrupt");
        let missing = dir.file("missing.toml");
        assert!(
            load_config(Some(&missing.to_string_lossy()))
                .out_dir
                .is_none()
        );

        let corrupt = dir.file("corrupt.toml");
        std::fs::write(&corrupt, b"not = [valid toml").unwrap();
        assert!(
            load_config(Some(&corrupt.to_string_lossy()))
                .out_dir
                .is_none()
        );

        // GUI UX preference persistence roundtrip (simple_mode, recent_out_dirs, recent_searches)
        let ux_cfg = AppConfig {
            simple_mode: Some(false),
            recent_out_dirs: Some(vec!["D:\\Rips".to_string(), "E:\\Archive".to_string()]),
            recent_searches: Some(vec!["Inception".to_string(), "The Office".to_string()]),
            ..Default::default()
        };
        let ux_toml = toml::to_string_pretty(&ux_cfg).unwrap();
        let parsed_ux = parse_config_toml(&ux_toml).unwrap();
        assert_eq!(parsed_ux.simple_mode, Some(false));
        assert_eq!(
            parsed_ux.recent_out_dirs.as_deref(),
            Some(&["D:\\Rips".to_string(), "E:\\Archive".to_string()][..])
        );
        assert_eq!(
            parsed_ux.recent_searches.as_deref(),
            Some(&["Inception".to_string(), "The Office".to_string()][..])
        );
    }
}
