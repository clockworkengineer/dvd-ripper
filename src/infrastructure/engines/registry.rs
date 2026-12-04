//! Open/Closed Principle (OCP/SOLID): Dynamic Transcoder Registry and Factory SPI.
//!
//! Allows registering new transcoding engines without modifying core dispatchers or GUI controllers.

use super::{HandBrakeTranscoder, MakeMkvFfmpegTranscoder, MakeMkvTranscoder, NativeIfoTranscoder};
use crate::domain::entities::disc::OpticalDiscFormat;
use crate::domain::ports::transcoder::{TranscodeOptions, Transcoder};
use crate::infrastructure::ffmpeg::FfmpegTranscoder;
use anyhow::{Result, anyhow};
use std::sync::Arc;

/// Static UI & capability metadata descriptor for a selectable ripping/transcoding engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineDescriptor {
    /// Canonical identifier stored in config and CLI (`"auto"`, `"ffmpeg"`, `"native"`, `"handbrake"`, `"makemkv"`, `"makemkv+ffmpeg"`).
    pub id: &'static str,
    /// Accepted CLI/config alias strings that map to `id`.
    pub aliases: &'static [&'static str],
    /// Compact display label for selector chips.
    pub chip_label: &'static str,
    /// Full human-readable display label.
    pub display_name: &'static str,
    /// Short compatibility tag shown in tooltips and legends.
    pub format_tag: &'static str,
    /// Whether this engine supports standard DVD-Video (`VIDEO_TS`).
    pub supports_dvd: bool,
    /// Whether this engine supports unencrypted Blu-ray (`BDMV`).
    pub supports_bluray: bool,
    /// Whether this engine natively decrypts commercial AACS/BD+ Blu-ray discs.
    pub supports_encrypted_bluray: bool,
    /// Whether this engine supports RedBook Audio CD (`CDDA`).
    pub supports_audio_cd: bool,
    /// Concise description of how the engine works.
    pub description: &'static str,
}

impl EngineDescriptor {
    /// Returns true if this engine is relevant and usable for the given detected disc format.
    pub fn is_relevant_for(&self, format: OpticalDiscFormat, is_encrypted: bool) -> bool {
        match format {
            OpticalDiscFormat::DvdVideo => self.supports_dvd,
            OpticalDiscFormat::BluRay => {
                if is_encrypted {
                    self.supports_encrypted_bluray
                } else {
                    self.supports_bluray
                }
            }
            OpticalDiscFormat::AudioCd => self.supports_audio_cd,
            // When no disc is detected yet, keep all engines selectable for pre-configuration.
            OpticalDiscFormat::Unknown => true,
        }
    }
}

/// Ordered catalog of all selectable transcoding engines exposed in the desktop UI.
pub const ENGINE_DESCRIPTORS: &[EngineDescriptor] = &[
    EngineDescriptor {
        id: "auto",
        aliases: &[],
        chip_label: "⚡ Auto",
        display_name: "Auto (Smart Fallback)",
        format_tag: "DVD + Blu-ray",
        supports_dvd: true,
        supports_bluray: true,
        supports_encrypted_bluray: true,
        supports_audio_cd: true,
        description: "Automatically selects and cascades through compatible engines for the inserted disc format.",
    },
    EngineDescriptor {
        id: "ffmpeg",
        aliases: &["default", "ffmpeg-default"],
        chip_label: "🎬 FFmpeg",
        display_name: "FFmpeg (DVD-Video Demuxer)",
        format_tag: "DVD Only",
        supports_dvd: true,
        supports_bluray: false,
        supports_encrypted_bluray: false,
        supports_audio_cd: true,
        description: "Standard FFmpeg dvdvideo demuxer and encoder with full video filter support (DVD-Video only).",
    },
    EngineDescriptor {
        id: "native",
        aliases: &["ifo", "cell", "native-ifo"],
        chip_label: "🦀 Native IFO",
        display_name: "Native IFO Cell Extractor (Pure Rust)",
        format_tag: "DVD Only",
        supports_dvd: true,
        supports_bluray: false,
        supports_encrypted_bluray: false,
        supports_audio_cd: false,
        description: "Pure Rust VIDEO_TS.IFO / VOB sector extractor that bypasses ARccOS bad-sector traps (DVD-Video only).",
    },
    EngineDescriptor {
        id: "handbrake",
        aliases: &["handbrakecli", "hb"],
        chip_label: "🍍 HandBrake",
        display_name: "HandBrakeCLI",
        format_tag: "DVD + Unencrypted BD",
        supports_dvd: true,
        supports_bluray: true,
        supports_encrypted_bluray: false,
        supports_audio_cd: false,
        description: "Optical transcoder using libdvdnav/libbluray (supports DVD-Video and unencrypted Blu-ray).",
    },
    EngineDescriptor {
        id: "makemkv",
        aliases: &["makemkvcon", "mkv"],
        chip_label: "💿 MakeMKV",
        display_name: "MakeMKV (Lossless 1:1 MKV)",
        format_tag: "DVD + Blu-ray (AACS/BD+)",
        supports_dvd: true,
        supports_bluray: true,
        supports_encrypted_bluray: true,
        supports_audio_cd: false,
        description: "Native CSS/AACS/BD+ hardware decryption with lossless bit-for-bit MKV remuxing.",
    },
    EngineDescriptor {
        id: "makemkv+ffmpeg",
        aliases: &["makemkv-ffmpeg", "makemkv_ffmpeg", "makemkv-compress"],
        chip_label: "🔀 MakeMKV + FFmpeg",
        display_name: "MakeMKV + FFmpeg (Decrypt & Compress)",
        format_tag: "DVD + Blu-ray (AACS/BD+)",
        supports_dvd: true,
        supports_bluray: true,
        supports_encrypted_bluray: true,
        supports_audio_cd: false,
        description: "Two-stage pipeline: MakeMKV decrypts DVD or Blu-ray, then FFmpeg compresses to H.264/HEVC/AV1.",
    },
];

/// Returns all selectable UI engine descriptors in display order.
pub fn all_engine_descriptors() -> &'static [EngineDescriptor] {
    ENGINE_DESCRIPTORS
}

/// Normalizes engine alias strings into their canonical UI identifier.
pub fn canonical_engine_id(engine_name: &str) -> &'static str {
    let lower = engine_name.trim().to_lowercase();
    ENGINE_DESCRIPTORS
        .iter()
        .find(|d| d.id == lower || d.aliases.iter().any(|a| *a == lower))
        .map(|d| d.id)
        .unwrap_or("auto")
}

/// Returns the [`EngineDescriptor`] for an engine name or alias.
pub fn find_engine_descriptor(engine_name: &str) -> &'static EngineDescriptor {
    let canonical = canonical_engine_id(engine_name);
    ENGINE_DESCRIPTORS
        .iter()
        .find(|d| d.id == canonical)
        .unwrap_or(&ENGINE_DESCRIPTORS[0])
}

/// Checks whether the specified engine is relevant and enabled for the given optical disc format.
pub fn is_engine_relevant_for_disc(
    engine_name: &str,
    format: OpticalDiscFormat,
    is_encrypted: bool,
) -> bool {
    find_engine_descriptor(engine_name).is_relevant_for(format, is_encrypted)
}

/// Returns a clear user-facing explanation when an engine is disabled for the current disc format.
pub fn engine_incompatibility_reason(
    engine_name: &str,
    format: OpticalDiscFormat,
    is_encrypted: bool,
) -> Option<&'static str> {
    if is_engine_relevant_for_disc(engine_name, format, is_encrypted) {
        return None;
    }
    let canonical = canonical_engine_id(engine_name);
    match (canonical, format) {
        ("ffmpeg", OpticalDiscFormat::BluRay) => Some(
            "DVD-Video only: FFmpeg uses the dvdvideo demuxer and cannot rip Blu-ray (BDMV) discs. Use MakeMKV, MakeMKV + FFmpeg, or Auto.",
        ),
        ("native", OpticalDiscFormat::BluRay) => Some(
            "DVD-Video only: Native IFO Cell Extractor parses VIDEO_TS.IFO tables and cannot read Blu-ray (BDMV) discs.",
        ),
        ("handbrake", OpticalDiscFormat::BluRay) if is_encrypted => Some(
            "AACS copy protection detected on this Blu-ray disc. HandBrakeCLI cannot decrypt commercial AACS/BD+ discs — use MakeMKV, MakeMKV + FFmpeg, or Auto.",
        ),
        (_, OpticalDiscFormat::AudioCd) => {
            Some("Not supported for Audio CD (CDDA). Use FFmpeg or Auto for FLAC extraction.")
        }
        _ => Some("This transcoder is not compatible with the currently inserted optical disc."),
    }
}

/// Returns the recommended fallback engine ID when the currently selected engine is incompatible with the inserted disc.
pub fn recommended_engine_for_disc(
    format: OpticalDiscFormat,
    _want_transcode: bool,
) -> &'static str {
    match format {
        OpticalDiscFormat::BluRay => "auto",
        OpticalDiscFormat::DvdVideo => "auto",
        OpticalDiscFormat::AudioCd => "ffmpeg",
        OpticalDiscFormat::Unknown => "auto",
    }
}

/// Configuration paths and binary identifiers for transcoding engines.
#[derive(Debug, Clone, Default)]
pub struct EngineConfig {
    /// Configured path or command name for the `ffmpeg` executable.
    pub ffmpeg_bin: String,
    /// Configured path or command name for the `makemkvcon` executable.
    pub makemkv_bin: String,
    /// Configured path or command name for the `HandBrakeCLI` executable.
    pub handbrake_bin: String,
}

impl EngineConfig {
    /// Creates a new `EngineConfig` with explicit binary paths or names.
    pub fn new(
        ffmpeg_bin: impl Into<String>,
        makemkv_bin: impl Into<String>,
        handbrake_bin: impl Into<String>,
    ) -> Self {
        Self {
            ffmpeg_bin: ffmpeg_bin.into(),
            makemkv_bin: makemkv_bin.into(),
            handbrake_bin: handbrake_bin.into(),
        }
    }

    /// Returns the configured FFmpeg binary or the default `"ffmpeg"` when blank.
    pub fn effective_ffmpeg_bin(&self) -> &str {
        if self.ffmpeg_bin.trim().is_empty() {
            "ffmpeg"
        } else {
            &self.ffmpeg_bin
        }
    }

    /// Returns the configured HandBrakeCLI binary or the default `"HandBrakeCLI"` when blank.
    pub fn effective_handbrake_bin(&self) -> &str {
        if self.handbrake_bin.trim().is_empty() {
            "HandBrakeCLI"
        } else {
            &self.handbrake_bin
        }
    }

    /// Returns the configured MakeMKV CLI binary or the default `"makemkvcon"` when blank.
    pub fn effective_makemkv_bin(&self) -> &str {
        if self.makemkv_bin.trim().is_empty() {
            "makemkvcon"
        } else {
            &self.makemkv_bin
        }
    }
}

/// Factory interface for dynamic instantiation and capability query of transcoding engines (OCP).
pub trait TranscoderFactory: Send + Sync {
    /// Canonical identifier for the engine (e.g., "ffmpeg", "handbrake").
    fn engine_id(&self) -> &'static str;

    /// Aliases or alternative names for the engine (defaults to catalog aliases if present).
    fn aliases(&self) -> &'static [&'static str] {
        ENGINE_DESCRIPTORS
            .iter()
            .find(|d| d.id == self.engine_id())
            .map(|d| d.aliases)
            .unwrap_or(&[])
    }

    /// Checks if a requested engine name matches this factory.
    fn matches(&self, engine_name: &str) -> bool {
        let name_lower = engine_name.trim().to_lowercase();
        self.engine_id() == name_lower || self.aliases().iter().any(|a| *a == name_lower)
    }

    /// Checks whether this engine supports ripping the given optical disc format.
    fn supports_disc_format(&self, format: OpticalDiscFormat, is_encrypted: bool) -> bool {
        is_engine_relevant_for_disc(self.engine_id(), format, is_encrypted)
    }

    /// Checks whether the engine binary is installed and executable.
    fn is_available(&self, config: &EngineConfig) -> bool;

    /// Instantiates the engine wrapped in a thread-safe reference counted pointer.
    fn create(
        &self,
        config: &EngineConfig,
        options: TranscodeOptions,
    ) -> Result<Arc<dyn Transcoder>>;
}

/// Factory for the default [`FfmpegTranscoder`].
pub struct FfmpegTranscoderFactory;

impl TranscoderFactory for FfmpegTranscoderFactory {
    fn engine_id(&self) -> &'static str {
        "ffmpeg"
    }

    fn is_available(&self, config: &EngineConfig) -> bool {
        crate::infrastructure::system::command_exists(config.effective_ffmpeg_bin())
    }

    fn create(
        &self,
        config: &EngineConfig,
        options: TranscodeOptions,
    ) -> Result<Arc<dyn Transcoder>> {
        Ok(Arc::new(FfmpegTranscoder::with_options(
            config.effective_ffmpeg_bin(),
            options,
        )))
    }
}

/// Factory for the pure Rust [`NativeIfoTranscoder`].
pub struct NativeIfoTranscoderFactory;

impl TranscoderFactory for NativeIfoTranscoderFactory {
    fn engine_id(&self) -> &'static str {
        "native"
    }

    fn is_available(&self, config: &EngineConfig) -> bool {
        crate::infrastructure::system::command_exists(config.effective_ffmpeg_bin())
    }

    fn create(
        &self,
        config: &EngineConfig,
        options: TranscodeOptions,
    ) -> Result<Arc<dyn Transcoder>> {
        Ok(Arc::new(NativeIfoTranscoder::new(
            config.effective_ffmpeg_bin(),
            options,
        )))
    }
}

/// Factory for [`HandBrakeTranscoder`].
pub struct HandBrakeTranscoderFactory;

impl TranscoderFactory for HandBrakeTranscoderFactory {
    fn engine_id(&self) -> &'static str {
        "handbrake"
    }

    fn is_available(&self, config: &EngineConfig) -> bool {
        HandBrakeTranscoder::is_available(config.effective_handbrake_bin())
    }

    fn create(
        &self,
        config: &EngineConfig,
        options: TranscodeOptions,
    ) -> Result<Arc<dyn Transcoder>> {
        Ok(Arc::new(HandBrakeTranscoder::new(
            config.effective_handbrake_bin(),
            options,
        )))
    }
}

/// Factory for [`MakeMkvTranscoder`].
pub struct MakeMkvTranscoderFactory;

impl TranscoderFactory for MakeMkvTranscoderFactory {
    fn engine_id(&self) -> &'static str {
        "makemkv"
    }

    fn is_available(&self, config: &EngineConfig) -> bool {
        MakeMkvTranscoder::is_available(config.effective_makemkv_bin())
    }

    fn create(
        &self,
        config: &EngineConfig,
        _options: TranscodeOptions,
    ) -> Result<Arc<dyn Transcoder>> {
        Ok(Arc::new(MakeMkvTranscoder::new(
            config.effective_makemkv_bin(),
        )))
    }
}

/// Factory for [`MakeMkvFfmpegTranscoder`].
pub struct MakeMkvFfmpegTranscoderFactory;

impl TranscoderFactory for MakeMkvFfmpegTranscoderFactory {
    fn engine_id(&self) -> &'static str {
        "makemkv+ffmpeg"
    }

    fn is_available(&self, config: &EngineConfig) -> bool {
        MakeMkvTranscoder::is_available(config.effective_makemkv_bin())
            && crate::infrastructure::system::command_exists(config.effective_ffmpeg_bin())
    }

    fn create(
        &self,
        config: &EngineConfig,
        options: TranscodeOptions,
    ) -> Result<Arc<dyn Transcoder>> {
        Ok(Arc::new(MakeMkvFfmpegTranscoder::new(
            config.effective_makemkv_bin(),
            config.effective_ffmpeg_bin(),
            options,
        )))
    }
}

/// Extensible Registry of Transcoder Factories (OCP).
pub struct TranscoderRegistry {
    factories: Vec<Box<dyn TranscoderFactory>>,
}

impl Default for TranscoderRegistry {
    fn default() -> Self {
        let mut registry = Self {
            factories: Vec::new(),
        };
        registry.register(Box::new(FfmpegTranscoderFactory));
        registry.register(Box::new(NativeIfoTranscoderFactory));
        registry.register(Box::new(HandBrakeTranscoderFactory));
        registry.register(Box::new(MakeMkvTranscoderFactory));
        registry.register(Box::new(MakeMkvFfmpegTranscoderFactory));
        registry
    }
}

impl TranscoderRegistry {
    /// Constructs an empty registry.
    pub fn new() -> Self {
        Self {
            factories: Vec::new(),
        }
    }

    /// Registers a new transcoder factory (Open for Extension).
    pub fn register(&mut self, factory: Box<dyn TranscoderFactory>) {
        self.factories.push(factory);
    }

    /// Finds a factory matching the specified engine name or alias.
    pub fn find_factory(&self, engine_name: &str) -> Option<&dyn TranscoderFactory> {
        self.factories
            .iter()
            .find(|f| f.matches(engine_name))
            .map(|f| f.as_ref())
    }

    /// Checks if a designated engine is installed and available.
    pub fn is_available(&self, engine_name: &str, config: &EngineConfig) -> bool {
        self.find_factory(engine_name)
            .map(|f| f.is_available(config))
            .unwrap_or(false)
    }

    /// Instantiates the designated transcoder engine.
    ///
    /// Falls back to FFmpeg if the engine name is unrecognized or defaults.
    pub fn create_transcoder(
        &self,
        engine_name: &str,
        config: &EngineConfig,
        options: TranscodeOptions,
    ) -> Result<Arc<dyn Transcoder>> {
        if let Some(factory) = self.find_factory(engine_name) {
            factory.create(config, options)
        } else {
            // Unrecognized engine - fallback gracefully to FFmpeg
            if let Some(ffmpeg_factory) = self.find_factory("ffmpeg") {
                ffmpeg_factory.create(config, options)
            } else {
                Err(anyhow!(
                    "No available transcoder engine found for '{}'",
                    engine_name
                ))
            }
        }
    }

    /// Lists all registered canonical engine IDs.
    pub fn list_engines(&self) -> Vec<&'static str> {
        self.factories.iter().map(|f| f.engine_id()).collect()
    }

    /// Lists registered engine IDs that are relevant for the given optical disc format.
    pub fn list_engines_for_format(
        &self,
        format: OpticalDiscFormat,
        is_encrypted: bool,
    ) -> Vec<&'static str> {
        self.factories
            .iter()
            .filter(|f| f.supports_disc_format(format, is_encrypted))
            .map(|f| f.engine_id())
            .collect()
    }

    fn push_makemkv_if_available(
        &self,
        engines: &mut Vec<(&'static str, Arc<dyn Transcoder>)>,
        config: &EngineConfig,
        options: &TranscodeOptions,
    ) {
        if self.is_available("makemkv", config) {
            let mkv_engine = if options.transcode {
                "makemkv+ffmpeg"
            } else {
                "makemkv"
            };
            if let Ok(mkv) = self.create_transcoder(mkv_engine, config, options.clone()) {
                engines.push((mkv_engine, mkv));
            }
        }
    }

    /// Builds the effective [`Transcoder`] for `engine_name` (including disc-format-aware `"auto"`
    /// fallback orchestration), returning both the transcoder and the ordered names of selected engines.
    ///
    /// For Blu-ray (`BDMV`) discs in `"auto"` mode, DVD-only `ffmpeg` and `native` engines are skipped
    /// in favor of `makemkv` / `makemkv+ffmpeg` (and `handbrake` when unencrypted).
    pub fn build_transcoder_for_disc(
        &self,
        engine_name: &str,
        disc_format: OpticalDiscFormat,
        is_encrypted: bool,
        config: &EngineConfig,
        options: TranscodeOptions,
    ) -> Result<(Arc<dyn Transcoder>, Vec<&'static str>)> {
        if !engine_name.eq_ignore_ascii_case("auto") {
            if let Some(factory) = self.find_factory(engine_name) {
                let transcoder = factory.create(config, options)?;
                return Ok((transcoder, vec![factory.engine_id()]));
            }
            let transcoder = self
                .create_transcoder(engine_name, config, options.clone())
                .unwrap_or_else(|_| {
                    Arc::new(FfmpegTranscoder::with_options(
                        config.effective_ffmpeg_bin(),
                        options,
                    ))
                });
            let id = canonical_engine_id(engine_name);
            return Ok((transcoder, vec![id]));
        }

        if disc_format.is_bluray() {
            let mut engines: Vec<(&'static str, Arc<dyn Transcoder>)> = Vec::new();
            self.push_makemkv_if_available(&mut engines, config, &options);
            if !is_encrypted
                && self.is_available("handbrake", config)
                && let Ok(hb) = self.create_transcoder("handbrake", config, options.clone())
            {
                engines.push(("handbrake", hb));
            }
            if engines.is_empty() {
                return Err(anyhow!(
                    "No Blu-ray compatible transcoder is available. Please install MakeMKV (makemkvcon) and configure its path in Settings."
                ));
            }
            let names: Vec<&'static str> = engines.iter().map(|(n, _)| *n).collect();
            return Ok((Arc::new(super::AutoFallbackTranscoder::new(engines)), names));
        }

        let ffmpeg_bin = config.effective_ffmpeg_bin();
        let ffmpeg_transcoder = self
            .create_transcoder("ffmpeg", config, options.clone())
            .unwrap_or_else(|_| {
                Arc::new(FfmpegTranscoder::with_options(ffmpeg_bin, options.clone()))
            });
        let native_transcoder = self
            .create_transcoder("native", config, options.clone())
            .unwrap_or_else(|_| Arc::new(NativeIfoTranscoder::new(ffmpeg_bin, options.clone())));

        let mut engines: Vec<(&'static str, Arc<dyn Transcoder>)> =
            vec![("ffmpeg", ffmpeg_transcoder), ("native", native_transcoder)];
        if self.is_available("handbrake", config)
            && let Ok(hb) = self.create_transcoder("handbrake", config, options.clone())
        {
            engines.push(("handbrake", hb));
        }
        self.push_makemkv_if_available(&mut engines, config, &options);
        let names: Vec<&'static str> = engines.iter().map(|(n, _)| *n).collect();
        Ok((Arc::new(super::AutoFallbackTranscoder::new(engines)), names))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_engine_relevance_for_dvd_vs_bluray() {
        // DVD-Video enables all transcoders
        for desc in all_engine_descriptors() {
            assert!(
                is_engine_relevant_for_disc(desc.id, OpticalDiscFormat::DvdVideo, false),
                "Expected '{}' to be enabled for DVD-Video",
                desc.id
            );
            assert!(
                engine_incompatibility_reason(desc.id, OpticalDiscFormat::DvdVideo, false)
                    .is_none()
            );
        }

        // Unencrypted Blu-ray disables DVD-only FFmpeg and Native IFO
        assert!(is_engine_relevant_for_disc(
            "auto",
            OpticalDiscFormat::BluRay,
            false
        ));
        assert!(is_engine_relevant_for_disc(
            "makemkv",
            OpticalDiscFormat::BluRay,
            false
        ));
        assert!(is_engine_relevant_for_disc(
            "makemkv+ffmpeg",
            OpticalDiscFormat::BluRay,
            false
        ));
        assert!(is_engine_relevant_for_disc(
            "handbrake",
            OpticalDiscFormat::BluRay,
            false
        ));
        assert!(!is_engine_relevant_for_disc(
            "ffmpeg",
            OpticalDiscFormat::BluRay,
            false
        ));
        assert!(!is_engine_relevant_for_disc(
            "native",
            OpticalDiscFormat::BluRay,
            false
        ));
        assert!(
            engine_incompatibility_reason("ffmpeg", OpticalDiscFormat::BluRay, false)
                .unwrap()
                .contains("DVD-Video only")
        );
        assert!(
            engine_incompatibility_reason("native", OpticalDiscFormat::BluRay, false)
                .unwrap()
                .contains("DVD-Video only")
        );

        // AACS-encrypted Blu-ray disables FFmpeg, Native IFO, and HandBrake
        assert!(is_engine_relevant_for_disc(
            "auto",
            OpticalDiscFormat::BluRay,
            true
        ));
        assert!(is_engine_relevant_for_disc(
            "makemkv",
            OpticalDiscFormat::BluRay,
            true
        ));
        assert!(is_engine_relevant_for_disc(
            "makemkv+ffmpeg",
            OpticalDiscFormat::BluRay,
            true
        ));
        assert!(!is_engine_relevant_for_disc(
            "handbrake",
            OpticalDiscFormat::BluRay,
            true
        ));
        assert!(!is_engine_relevant_for_disc(
            "ffmpeg",
            OpticalDiscFormat::BluRay,
            true
        ));
        assert!(!is_engine_relevant_for_disc(
            "native",
            OpticalDiscFormat::BluRay,
            true
        ));
        assert!(
            engine_incompatibility_reason("handbrake", OpticalDiscFormat::BluRay, true)
                .unwrap()
                .contains("AACS")
        );

        // Audio CD enables only auto and ffmpeg
        assert!(is_engine_relevant_for_disc(
            "auto",
            OpticalDiscFormat::AudioCd,
            false
        ));
        assert!(is_engine_relevant_for_disc(
            "ffmpeg",
            OpticalDiscFormat::AudioCd,
            false
        ));
        assert!(!is_engine_relevant_for_disc(
            "native",
            OpticalDiscFormat::AudioCd,
            false
        ));
        assert!(!is_engine_relevant_for_disc(
            "makemkv",
            OpticalDiscFormat::AudioCd,
            false
        ));

        // Unknown / No disc allows pre-configuring any engine
        for desc in all_engine_descriptors() {
            assert!(is_engine_relevant_for_disc(
                desc.id,
                OpticalDiscFormat::Unknown,
                false
            ));
        }

        // Registry format filtering
        let registry = TranscoderRegistry::default();
        let bd_aacs = registry.list_engines_for_format(OpticalDiscFormat::BluRay, true);
        assert_eq!(bd_aacs, vec!["makemkv", "makemkv+ffmpeg"]);
        let bd_plain = registry.list_engines_for_format(OpticalDiscFormat::BluRay, false);
        assert_eq!(bd_plain, vec!["handbrake", "makemkv", "makemkv+ffmpeg"]);
        let dvd_engines = registry.list_engines_for_format(OpticalDiscFormat::DvdVideo, false);
        assert_eq!(dvd_engines.len(), 5);
    }

    #[test]
    fn test_registry_default_factories_registered() {
        let registry = TranscoderRegistry::default();
        let engines = registry.list_engines();
        assert!(engines.contains(&"ffmpeg"));
        assert!(engines.contains(&"native"));
        assert!(engines.contains(&"handbrake"));
        assert!(engines.contains(&"makemkv"));
        assert!(engines.contains(&"makemkv+ffmpeg"));
    }

    #[test]
    fn test_registry_alias_matching() {
        let registry = TranscoderRegistry::default();
        assert!(registry.find_factory("makemkv-ffmpeg").is_some());
        assert!(registry.find_factory("makemkv_ffmpeg").is_some());
        assert!(registry.find_factory("makemkv-compress").is_some());
        assert!(registry.find_factory("handbrakecli").is_some());
        assert!(registry.find_factory("native-ifo").is_some());
    }

    struct StubFactory(&'static str);
    impl TranscoderFactory for StubFactory {
        fn engine_id(&self) -> &'static str {
            self.0
        }
        fn is_available(&self, _cfg: &EngineConfig) -> bool {
            true
        }
        fn create(
            &self,
            _cfg: &EngineConfig,
            _opts: TranscodeOptions,
        ) -> Result<Arc<dyn Transcoder>> {
            Ok(Arc::new(
                crate::domain::ports::testing::MockTranscoder::new(),
            ))
        }
    }

    #[test]
    fn test_registry_extensibility_custom_factory() {
        let mut registry = TranscoderRegistry::default();
        registry.register(Box::new(StubFactory("custom-mock")));
        assert!(registry.find_factory("custom-mock").is_some());
    }

    #[test]
    fn test_build_transcoder_for_disc_explicit_and_dvd_auto() {
        let registry = TranscoderRegistry::default();
        let cfg = EngineConfig {
            ffmpeg_bin: "ffmpeg".to_string(),
            handbrake_bin: "nonexistent_hb_xyz".to_string(),
            makemkv_bin: "nonexistent_mkv_xyz".to_string(),
        };

        // Explicit engine selection returns single canonical ID
        let (_, names) = registry
            .build_transcoder_for_disc(
                "native-ifo",
                OpticalDiscFormat::DvdVideo,
                false,
                &cfg,
                TranscodeOptions::default(),
            )
            .unwrap();
        assert_eq!(names, vec!["native"]);

        // DVD auto mode always starts with ffmpeg + native
        let (_, dvd_names) = registry
            .build_transcoder_for_disc(
                "auto",
                OpticalDiscFormat::DvdVideo,
                false,
                &cfg,
                TranscodeOptions::default(),
            )
            .unwrap();
        assert_eq!(dvd_names, vec!["ffmpeg", "native"]);

        // Blu-ray auto mode without MakeMKV/HandBrake returns a helpful error
        let bd_err = registry
            .build_transcoder_for_disc(
                "auto",
                OpticalDiscFormat::BluRay,
                true,
                &cfg,
                TranscodeOptions::default(),
            )
            .err()
            .expect("expected Blu-ray auto mode to fail when no BD engine is installed");
        assert!(
            bd_err
                .to_string()
                .contains("No Blu-ray compatible transcoder")
        );
    }

    #[test]
    fn test_build_transcoder_for_disc_bluray_auto_routing_with_mock_factories() {
        let mut registry = TranscoderRegistry::new();
        registry.register(Box::new(StubFactory("makemkv")));
        registry.register(Box::new(StubFactory("makemkv+ffmpeg")));
        registry.register(Box::new(StubFactory("handbrake")));

        let cfg = EngineConfig::default();

        // Encrypted Blu-ray, lossless (!transcode): makemkv only (handbrake skipped)
        let opts_lossless = TranscodeOptions {
            transcode: false,
            ..Default::default()
        };
        let (_, enc_names) = registry
            .build_transcoder_for_disc("auto", OpticalDiscFormat::BluRay, true, &cfg, opts_lossless)
            .unwrap();
        assert_eq!(enc_names, vec!["makemkv"]);

        // Unencrypted Blu-ray, transcode enabled: makemkv+ffmpeg then handbrake
        let opts_transcode = TranscodeOptions {
            transcode: true,
            ..Default::default()
        };
        let (_, plain_names) = registry
            .build_transcoder_for_disc(
                "auto",
                OpticalDiscFormat::BluRay,
                false,
                &cfg,
                opts_transcode,
            )
            .unwrap();
        assert_eq!(plain_names, vec!["makemkv+ffmpeg", "handbrake"]);

        // Empty registry error path
        let empty = TranscoderRegistry::new();
        assert!(!empty.is_available("ffmpeg", &cfg));
        assert!(
            empty
                .create_transcoder("unknown", &cfg, TranscodeOptions::default())
                .is_err()
        );
    }
}
