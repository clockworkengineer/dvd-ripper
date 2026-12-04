//! Domain port abstraction for post-transcoding pipeline processing.

use anyhow::Result;
use std::path::PathBuf;

/// Contextual metadata and configuration passed to post-processors upon rip completion.
#[derive(Clone, Default)]
pub struct PostProcessContext {
    /// Path to the completed output media file, if one was written.
    pub output_file: Option<PathBuf>,
    /// Display title of the ripped movie or TV series.
    pub title: String,
    /// Optional release year of the title.
    pub year: Option<u32>,
    /// Optional season number for television episodes.
    pub season: Option<u32>,
    /// Optional episode number for television episodes.
    pub episode: Option<u32>,
    /// Media category label (for example, `"Movie"` or `"TV Series"`).
    pub media_type: String,
    /// Optional raw JPEG/PNG poster artwork bytes for sidecar image writing.
    pub poster_bytes: Option<Vec<u8>>,
    /// Source optical drive or disc path that was ripped.
    pub dvd_path: PathBuf,
    /// Whether to write Kodi/Jellyfin `.nfo` sidecar metadata files.
    pub nfo_enabled: bool,
    /// Optional custom comma-separated tags to embed in generated `.nfo` metadata.
    pub nfo_tags: Option<String>,
    /// Whether to generate a checksum sidecar file for the output media.
    pub checksum_enabled: bool,
    /// Optional filesystem path to append a structured audit log entry.
    pub audit_log_path: Option<PathBuf>,
    /// Optional retention threshold in days for automatic cleanup of old temporary artifacts.
    pub auto_cleanup_days: Option<u64>,
    /// Optional user-configured shell command or script to execute after ripping.
    pub post_script: Option<String>,
    /// Whether library refresh triggers for external media servers are enabled.
    pub media_servers_enabled: bool,
    /// Optional Jellyfin server base URL.
    pub jellyfin_url: Option<String>,
    /// Optional Jellyfin API key used to authenticate library refresh requests.
    pub jellyfin_key: Option<String>,
    /// Optional Plex Media Server base URL.
    pub plex_url: Option<String>,
    /// Optional Plex authentication token.
    pub plex_token: Option<String>,
    /// Optional Emby server base URL.
    pub emby_url: Option<String>,
    /// Optional Emby API key.
    pub emby_key: Option<String>,
    /// Whether to skip automatically ejecting the optical tray after post-processing.
    pub no_eject: bool,
    /// Optional delay in seconds before automatically closing an ejected drive tray.
    pub eject_autoclose_secs: Option<u64>,
    /// Whether to spin down the optical drive motor after post-processing.
    pub spindown: bool,
}

impl std::fmt::Debug for PostProcessContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PostProcessContext")
            .field("output_file", &self.output_file)
            .field("title", &self.title)
            .field("year", &self.year)
            .field("season", &self.season)
            .field("episode", &self.episode)
            .field("media_type", &self.media_type)
            .field("dvd_path", &self.dvd_path)
            .field("nfo_enabled", &self.nfo_enabled)
            .field("checksum_enabled", &self.checksum_enabled)
            .field("media_servers_enabled", &self.media_servers_enabled)
            .field("jellyfin_url", &self.jellyfin_url)
            .field(
                "jellyfin_key",
                &self.jellyfin_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("plex_url", &self.plex_url)
            .field(
                "plex_token",
                &self.plex_token.as_ref().map(|_| "[REDACTED]"),
            )
            .field("emby_url", &self.emby_url)
            .field("emby_key", &self.emby_key.as_ref().map(|_| "[REDACTED]"))
            .field("no_eject", &self.no_eject)
            .field("spindown", &self.spindown)
            .finish()
    }
}

impl PostProcessContext {
    /// Creates a new [`PostProcessContext`] with default movie settings for the given output file, title, and disc path.
    pub fn new(
        output_file: Option<PathBuf>,
        title: impl Into<String>,
        dvd_path: impl Into<PathBuf>,
    ) -> Self {
        Self {
            output_file,
            title: title.into(),
            dvd_path: dvd_path.into(),
            media_type: "Movie".to_string(),
            ..Default::default()
        }
    }

    /// Creates a [`PostProcessContext`] pre-populated with release year, media type, and optional poster artwork bytes.
    pub fn new_with_details(
        output_file: Option<PathBuf>,
        title: &str,
        year: Option<u32>,
        media_type: &str,
        dvd_path: PathBuf,
        poster_bytes: Option<Vec<u8>>,
    ) -> Self {
        let mut ctx = Self::new(output_file, title, dvd_path)
            .with_year(year)
            .with_poster_bytes(poster_bytes);
        ctx.media_type = media_type.to_string();
        ctx
    }

    /// Sets the optional release year for this post-processing context.
    pub fn with_year(mut self, year: Option<u32>) -> Self {
        self.year = year;
        self
    }

    /// Marks the context as a television episode with the specified season and episode numbers.
    pub fn with_tv_season_episode(mut self, season: u32, episode: u32) -> Self {
        self.season = Some(season);
        self.episode = Some(episode);
        self.media_type = "TV Series".to_string();
        self
    }

    /// Configures `.nfo` sidecar metadata generation and optional custom tags.
    pub fn with_nfo(mut self, enabled: bool, tags: Option<String>) -> Self {
        self.nfo_enabled = enabled;
        self.nfo_tags = tags;
        self
    }

    /// Enables or disables checksum sidecar file generation.
    pub fn with_checksum(mut self, enabled: bool) -> Self {
        self.checksum_enabled = enabled;
        self
    }

    /// Sets the optional audit log file path.
    pub fn with_audit_log(mut self, path: Option<PathBuf>) -> Self {
        self.audit_log_path = path;
        self
    }

    /// Attaches optional raw poster artwork bytes for sidecar artwork output.
    pub fn with_poster_bytes(mut self, poster_bytes: Option<Vec<u8>>) -> Self {
        self.poster_bytes = poster_bytes;
        self
    }

    /// Configures post-rip optical drive eject, spindown, and tray auto-close behavior.
    pub fn with_eject_options(
        mut self,
        no_eject: bool,
        spindown: bool,
        autoclose_secs: Option<u64>,
    ) -> Self {
        self.no_eject = no_eject;
        self.spindown = spindown;
        self.eject_autoclose_secs = autoclose_secs;
        self
    }
}

/// Open/Closed Principle (OCP/SOLID): Pluggable post-processing action executed after rip completion.
pub trait PostProcessor: Send + Sync {
    /// Executes the post-processing action against the completed rip context.
    ///
    /// # Errors
    /// Returns an error if the post-processing action fails critically.
    fn process(&self, ctx: &PostProcessContext) -> Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::RecordingPostProcessor;

    #[test]
    fn test_mock_post_processor() {
        let proc = RecordingPostProcessor::new();
        let ctx = PostProcessContext::new(
            Some(PathBuf::from("test.mp4")),
            "Inception",
            PathBuf::from("D:\\"),
        );
        proc.process(&ctx).unwrap();
        assert!(proc.was_called());
        assert_eq!(proc.recorded_titles(), vec!["Inception".to_string()]);
    }

    #[test]
    fn test_post_process_context_new_with_details() {
        let ctx = PostProcessContext::new_with_details(
            Some(PathBuf::from("out.mp4")),
            "The Matrix",
            Some(1999),
            "Movie",
            PathBuf::from("D:\\"),
            Some(vec![1, 2, 3]),
        );

        assert_eq!(ctx.media_type, "Movie");
        assert_eq!(ctx.title, "The Matrix");
        assert_eq!(ctx.year, Some(1999));
        assert_eq!(ctx.output_file, Some(PathBuf::from("out.mp4")));
        assert_eq!(ctx.dvd_path, PathBuf::from("D:\\"));
        assert_eq!(ctx.poster_bytes, Some(vec![1, 2, 3]));

        let cloned = ctx.clone();
        assert_eq!(cloned.title, ctx.title);
    }

    #[test]
    fn test_post_process_context_fluent_builder() {
        let ctx = PostProcessContext::new(
            Some(PathBuf::from("S01E01.mp4")),
            "Breaking Bad",
            PathBuf::from("D:\\"),
        )
        .with_year(Some(2008))
        .with_tv_season_episode(1, 1)
        .with_nfo(true, Some("Drama,Crime".to_string()))
        .with_checksum(true)
        .with_audit_log(Some(PathBuf::from("tv_audit.log")))
        .with_poster_bytes(Some(vec![4, 5, 6]))
        .with_eject_options(true, true, Some(10));

        assert_eq!(ctx.media_type, "TV Series");
        assert_eq!(ctx.title, "Breaking Bad");
        assert_eq!(ctx.year, Some(2008));
        assert_eq!(ctx.season, Some(1));
        assert_eq!(ctx.episode, Some(1));
        assert!(ctx.nfo_enabled);
        assert_eq!(ctx.nfo_tags.as_deref(), Some("Drama,Crime"));
        assert!(ctx.checksum_enabled);
        assert_eq!(ctx.audit_log_path, Some(PathBuf::from("tv_audit.log")));
        assert!(ctx.no_eject);
        assert!(ctx.spindown);
        assert_eq!(ctx.eject_autoclose_secs, Some(10));
        assert_eq!(ctx.poster_bytes, Some(vec![4, 5, 6]));
    }
}
