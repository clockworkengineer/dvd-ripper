//! TVMaze REST API client for fetching TV series episode names and metadata.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Represents a TV episode returned from TVMaze.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TvMazeEpisode {
    /// Unique TVMaze episode identifier.
    pub id: u64,
    /// Episode title.
    pub name: String,
    /// Season number containing this episode.
    pub season: u32,
    /// Episode number within the season, if assigned (specials may be `None`).
    pub number: Option<u32>,
    /// Episode runtime in minutes, if reported.
    pub runtime: Option<u32>,
    /// Optional episode summary text (may contain HTML markup from TVMaze).
    pub summary: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TvMazeEmbedded {
    episodes: Vec<TvMazeEpisode>,
}

#[derive(Debug, Deserialize)]
struct TvMazeShowResponse {
    #[serde(rename = "_embedded")]
    pub embedded: Option<TvMazeEmbedded>,
}

/// Parses TVMaze JSON response into a list of TV episodes.
pub fn parse_tvmaze_response(json_str: &str) -> Result<Vec<TvMazeEpisode>> {
    let show: TvMazeShowResponse =
        serde_json::from_str(json_str).context("Failed to parse TVMaze show response")?;
    Ok(show.embedded.map(|e| e.episodes).unwrap_or_default())
}

/// Fetches all episodes for a show from TVMaze using the public singlesearch API.
pub fn fetch_tvmaze_episodes(show_name: &str) -> Result<Vec<TvMazeEpisode>> {
    let clean_query = show_name.trim();
    if clean_query.is_empty() {
        return Ok(Vec::new());
    }

    #[cfg(not(feature = "http"))]
    {
        let _ = clean_query;
        Ok(Vec::new())
    }
    #[cfg(feature = "http")]
    {
        let url = format!(
            "https://api.tvmaze.com/singlesearch/shows?q={}&embed=episodes",
            crate::infrastructure::system::url_query_escape(clean_query)
        );

        let response = crate::infrastructure::system::shared_http_client()
            .get(&url)
            .send()?;

        if !response.status().is_success() {
            return Ok(Vec::new());
        }

        let text = crate::infrastructure::system::read_response_text_capped(
            response,
            crate::infrastructure::system::MAX_HTTP_JSON_BYTES,
        )?;
        parse_tvmaze_response(&text)
    }
}

/// Finds the episode title for a specific season and episode number.
pub fn find_episode_title(
    episodes: &[TvMazeEpisode],
    season: u32,
    episode_num: u32,
) -> Option<String> {
    episodes
        .iter()
        .find(|ep| ep.season == season && ep.number == Some(episode_num))
        .map(|ep| ep.name.clone())
}

use crate::domain::entities::media::TvEpisodeMetadata;
use crate::domain::ports::metadata::TvSeriesMetadataProvider;

/// Concrete TvSeriesMetadataProvider implementation using the TVMaze REST API.
#[derive(Debug, Default, Clone, Copy)]
pub struct TvmazeMetadataProvider;

impl TvmazeMetadataProvider {
    /// Creates a new `TvmazeMetadataProvider` instance.
    pub fn new() -> Self {
        Self
    }
}

impl TvSeriesMetadataProvider for TvmazeMetadataProvider {
    fn fetch_episodes(&self, series_name: &str) -> Result<Vec<TvEpisodeMetadata>> {
        let episodes = fetch_tvmaze_episodes(series_name)?;
        Ok(episodes
            .into_iter()
            .map(|ep| TvEpisodeMetadata {
                season: ep.season,
                episode_num: ep.number.unwrap_or(0),
                title: ep.name,
                summary: ep.summary,
                runtime_minutes: ep.runtime,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_tvmaze_response_valid() {
        let sample_json = r#"{
            "id": 526,
            "name": "The Office",
            "_embedded": {
                "episodes": [
                    {
                        "id": 49788,
                        "name": "Pilot",
                        "season": 1,
                        "number": 1,
                        "runtime": 30,
                        "summary": "<p>A documentary crew arrives at Dunder Mifflin.</p>"
                    },
                    {
                        "id": 49789,
                        "name": "Diversity Day",
                        "season": 1,
                        "number": 2,
                        "runtime": 30,
                        "summary": "<p>Michael holds a diversity seminar.</p>"
                    }
                ]
            }
        }"#;

        let episodes = parse_tvmaze_response(sample_json).unwrap();
        assert_eq!(episodes.len(), 2);
        assert_eq!(episodes[0].name, "Pilot");
        assert_eq!(episodes[0].season, 1);
        assert_eq!(episodes[0].number, Some(1));

        let title_e1 = find_episode_title(&episodes, 1, 1);
        assert_eq!(title_e1.as_deref(), Some("Pilot"));

        let title_e2 = find_episode_title(&episodes, 1, 2);
        assert_eq!(title_e2.as_deref(), Some("Diversity Day"));

        let title_e3 = find_episode_title(&episodes, 1, 3);
        assert_eq!(title_e3, None);
    }

    #[test]
    fn test_parse_tvmaze_response_no_episodes() {
        let sample_json = r#"{"id": 999, "name": "Empty Show"}"#;
        let episodes = parse_tvmaze_response(sample_json).unwrap();
        assert!(episodes.is_empty());
    }
}
