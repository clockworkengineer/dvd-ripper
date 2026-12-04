//! Domain ports for film/TV metadata providers, episodic catalogs, and disc fingerprint caching.

use crate::domain::entities::media::{FilmMetadata, SearchCandidate, TvEpisodeMetadata};
use anyhow::Result;

/// Abstraction for online and offline film/TV metadata lookups.
pub trait MetadataProvider: Send + Sync {
    /// Searches the metadata backend for candidate films or TV series matching `query`.
    fn search(&self, query: &str) -> Result<Vec<SearchCandidate>>;
    /// Fetches detailed metadata for a single title by its provider or IMDb identifier.
    fn get_details_by_id(&self, id: &str) -> Result<Option<FilmMetadata>>;
    /// Fetches detailed metadata matching a title name and optional release year.
    fn get_details_by_title_and_year(
        &self,
        title: &str,
        year: Option<u32>,
    ) -> Result<Option<FilmMetadata>>;
}

/// Interface Segregation (ISP/SOLID): Abstraction dedicated to TV series episodic catalog queries.
pub trait TvSeriesMetadataProvider: Send + Sync {
    /// Fetches all episodes cataloged for the given television show name.
    fn fetch_episodes(&self, series_name: &str) -> Result<Vec<TvEpisodeMetadata>>;

    /// Finds the episode title for a specific season and episode number.
    fn find_episode_title(
        &self,
        series_name: &str,
        season: u32,
        episode_num: u32,
    ) -> Result<Option<String>> {
        let episodes = self.fetch_episodes(series_name)?;
        Ok(episodes
            .into_iter()
            .find(|ep| ep.season == season && ep.episode_num == episode_num)
            .map(|ep| ep.title))
    }
}

/// Dependency Inversion (DIP/SOLID): Abstraction for persistent disc fingerprint metadata caching.
pub trait DiscFingerprintRepository: Send + Sync {
    /// Looks up cached film/series metadata for a deterministic disc fingerprint hash.
    fn lookup_fingerprint(&self, fingerprint: &str) -> Option<FilmMetadata>;

    /// Persists film/series metadata for a deterministic disc fingerprint hash.
    fn save_fingerprint(&self, fingerprint: &str, metadata: &FilmMetadata) -> Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::MockTvSeriesMetadataProvider;

    #[test]
    fn test_find_episode_title_match() {
        let provider = MockTvSeriesMetadataProvider::new(vec![
            TvEpisodeMetadata {
                season: 1,
                episode_num: 1,
                title: "Pilot".to_string(),
                summary: None,
                runtime_minutes: Some(22),
            },
            TvEpisodeMetadata {
                season: 1,
                episode_num: 2,
                title: "Diversity Day".to_string(),
                summary: None,
                runtime_minutes: Some(22),
            },
        ]);

        assert_eq!(
            provider.find_episode_title("The Office", 1, 2).unwrap(),
            Some("Diversity Day".to_string())
        );
        assert_eq!(
            provider.find_episode_title("The Office", 1, 3).unwrap(),
            None
        );
        assert_eq!(
            provider.find_episode_title("The Office", 2, 1).unwrap(),
            None
        );
    }
}
