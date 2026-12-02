//! OMDb, TMDB, and IMDb Suggest REST metadata clients and [`MetadataProvider`] adapter.

use crate::domain::entities::media::{FilmMetadata, SearchCandidate};
use crate::domain::naming::{format_episode_name_with_title, parse_season_disc_from_label};
use crate::domain::ports::metadata::MetadataProvider;
use crate::domain::value_objects::sanitize_filename;
use crate::infrastructure::metadata::cache::DiskFingerprintCache;
use crate::infrastructure::system::http::{shared_http_client, url_query_escape};
use anyhow::{Context, Result, anyhow};
use serde::Deserialize;

const DEFAULT_OMDB_API_KEY: &str = "trilogy";

/// Single movie/series detail response from the OMDb API.
#[derive(Deserialize, Debug)]
pub struct OmdbResponse {
    #[serde(rename = "Title")]
    pub title: Option<String>,
    #[serde(rename = "Year")]
    pub year: Option<String>,
    #[serde(rename = "Runtime")]
    pub runtime: Option<String>,
    #[serde(rename = "Plot")]
    pub plot: Option<String>,
    #[serde(rename = "Poster")]
    pub poster: Option<String>,
    #[serde(rename = "Genre")]
    pub genre: Option<String>,
    #[serde(rename = "Director")]
    pub director: Option<String>,
    #[serde(rename = "Actors")]
    pub actors: Option<String>,
    #[serde(rename = "imdbRating")]
    pub imdb_rating: Option<String>,
    #[serde(rename = "Type")]
    pub type_field: Option<String>,
    #[serde(rename = "totalSeasons")]
    pub total_seasons: Option<String>,
    #[serde(rename = "Response")]
    pub response: Option<String>,
}

/// Single search entry from OMDb (`s=`).
#[derive(Deserialize, Debug)]
pub struct OmdbSearchItem {
    #[serde(rename = "Title")]
    pub title: Option<String>,
    #[serde(rename = "Year")]
    pub year: Option<String>,
    #[serde(rename = "imdbID")]
    pub imdb_id: Option<String>,
    #[serde(rename = "Type")]
    pub type_field: Option<String>,
    #[serde(rename = "Poster")]
    pub poster: Option<String>,
}

impl From<&OmdbSearchItem> for SearchCandidate {
    fn from(item: &OmdbSearchItem) -> Self {
        Self {
            title: item.title.clone().unwrap_or_default(),
            year: item.year.as_deref().and_then(parse_year_from_str),
            imdb_id: item.imdb_id.clone().unwrap_or_default(),
            type_field: item
                .type_field
                .clone()
                .unwrap_or_else(|| "movie".to_string()),
            poster_url: item.poster.clone().filter(|p| p != "N/A"),
        }
    }
}

#[derive(Deserialize, Debug)]
struct OmdbSearchResponse {
    #[serde(rename = "Search")]
    search: Option<Vec<OmdbSearchItem>>,
    #[serde(rename = "Response")]
    response: Option<String>,
}

#[derive(Deserialize, Debug)]
struct TmdbSearchResultItem {
    id: Option<u64>,
    title: Option<String>,
    name: Option<String>,
    release_date: Option<String>,
    first_air_date: Option<String>,
    overview: Option<String>,
    poster_path: Option<String>,
    vote_average: Option<f64>,
    media_type: Option<String>,
}

#[derive(Deserialize, Debug)]
struct TmdbSearchContainer {
    results: Option<Vec<TmdbSearchResultItem>>,
}

#[derive(Deserialize, Debug)]
struct ImdbEntry {
    l: String,
    y: Option<u32>,
    q: Option<String>,
}

#[derive(Deserialize, Debug)]
struct ImdbSuggestResponse {
    d: Vec<ImdbEntry>,
}

/// Parses an OMDb runtime string (e.g. `"137 min"`) into total seconds.
pub fn parse_runtime_minutes(s: &str) -> Option<f64> {
    let clean = s.trim_end_matches("min").trim();
    let mins: f64 = clean.parse().ok()?;
    (mins > 0.0).then_some(mins * 60.0)
}

/// Parses a release year string (e.g. `"1986"`, `"1986–"`, `"2021-05-14"`) into a 4-digit year (`1888..=2100`).
pub fn parse_year_from_str(s: &str) -> Option<u32> {
    let clean: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if clean.len() >= 4
        && let Ok(yr) = clean[..4].parse::<u32>()
        && (1888..=2100).contains(&yr)
    {
        return Some(yr);
    }
    None
}

/// Parses an ISO 8601 duration string (e.g. `"PT2H17M"`, `"PT1H30M15S"`) into total seconds.
pub fn parse_iso_duration(s: &str) -> Option<f64> {
    let rest = s.strip_prefix("PT")?;
    let mut total_secs = 0.0f64;
    let mut current_num = String::new();
    for c in rest.chars() {
        if c.is_ascii_digit() || c == '.' {
            current_num.push(c);
        } else {
            let val: f64 = current_num.parse().ok()?;
            current_num.clear();
            match c {
                'H' => total_secs += val * 3600.0,
                'M' => total_secs += val * 60.0,
                'S' => total_secs += val,
                _ => {}
            }
        }
    }
    (total_secs > 0.0).then_some(total_secs)
}

/// Normalizes a title query for metadata searches (`"dr "` -> `"doctor "`, `"vol1"` -> `"vol 1"`).
pub fn normalize_search_title(title: &str) -> String {
    let clean = if title.starts_with("dr ") {
        title.replacen("dr ", "doctor ", 1)
    } else if title.starts_with("dr. ") {
        title.replacen("dr. ", "doctor ", 1)
    } else {
        title.to_string()
    };

    clean
        .replace("vol1", "vol 1")
        .replace("vol2", "vol 2")
        .replace("vol3", "vol 3")
        .replace("vol4", "vol 4")
}

/// Normalizes and validates an IMDb ID string (`" tt0090605 "` -> `Some("tt0090605")`).
pub fn normalize_imdb_id(raw_id: &str) -> Option<String> {
    let trimmed = raw_id.trim();
    if trimmed.starts_with("tt")
        && trimmed.len() >= 9
        && trimmed[2..].chars().all(|c| c.is_ascii_digit())
    {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn non_na(opt: Option<String>) -> Option<String> {
    opt.filter(|v| v != "N/A" && !v.trim().is_empty())
}

fn parse_omdb_response(omdb: OmdbResponse) -> Option<FilmMetadata> {
    if omdb.response.as_deref() != Some("True") {
        return None;
    }
    let title = omdb.title?;
    let year = omdb.year.as_deref().and_then(parse_year_from_str);
    let runtime_secs = omdb.runtime.as_deref().and_then(parse_runtime_minutes);
    let poster_url = non_na(omdb.poster);
    let plot = non_na(omdb.plot);
    let genre = non_na(omdb.genre);
    let director = non_na(omdb.director);
    let actors = non_na(omdb.actors);
    let rating = non_na(omdb.imdb_rating);
    let is_series = omdb.type_field.as_deref() == Some("series");
    let total_seasons = omdb
        .total_seasons
        .as_deref()
        .and_then(|s| s.parse::<u32>().ok());

    let poster_bytes = poster_url.as_deref().and_then(|p_url| {
        shared_http_client()
            .get(p_url)
            .send()
            .ok()?
            .bytes()
            .ok()
            .map(|b| b.to_vec())
    });

    Some(FilmMetadata {
        title,
        year,
        runtime_secs,
        poster_url,
        plot,
        genre,
        director,
        actors,
        rating,
        is_series,
        total_seasons,
        poster_bytes,
    })
}

fn effective_omdb_key(custom_key: Option<&str>) -> &str {
    custom_key
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .unwrap_or(DEFAULT_OMDB_API_KEY)
}

/// Fetches candidate search matches from OMDb for interactive UI selection.
pub fn fetch_search_candidates_with_key(
    query: &str,
    api_key: Option<&str>,
) -> Vec<SearchCandidate> {
    let key = effective_omdb_key(api_key);
    let parsed_info = parse_season_disc_from_label(query);
    let mut search_terms = Vec::new();

    if !parsed_info.clean_title.is_empty() {
        search_terms.push(normalize_search_title(&parsed_info.clean_title));
    }
    let cleaned_raw = query.replace(['_', '-'], " ").trim().to_lowercase();
    if !cleaned_raw.is_empty() && !search_terms.contains(&cleaned_raw) {
        search_terms.push(cleaned_raw);
    }
    if search_terms.is_empty() {
        search_terms.push(query.to_string());
    }

    let mut results = Vec::new();
    for term in search_terms {
        let url = format!(
            "https://www.omdbapi.com/?s={}&apikey={}",
            url_query_escape(&term),
            url_query_escape(key)
        );
        if let Ok(resp) = shared_http_client().get(&url).send()
            && let Ok(text) = resp.text()
            && let Ok(omdb_search) = serde_json::from_str::<OmdbSearchResponse>(&text)
            && omdb_search.response.as_deref() == Some("True")
            && let Some(items) = omdb_search.search
        {
            for item in &items {
                if item.title.is_some() && item.imdb_id.is_some() {
                    let candidate = SearchCandidate::from(item);
                    if !results.contains(&candidate) {
                        results.push(candidate);
                    }
                }
            }
        }
        if !results.is_empty() {
            break;
        }
    }
    results
}

/// Fetches candidate search matches using the default OMDb API key.
pub fn fetch_search_candidates(query: &str) -> Vec<SearchCandidate> {
    fetch_search_candidates_with_key(query, None)
}

/// Queries OMDb API by IMDb ID (`i=tt...`) using an optional custom API key.
pub fn lookup_omdb_by_id_with_key(imdb_id: &str, api_key: Option<&str>) -> Option<FilmMetadata> {
    let key = effective_omdb_key(api_key);
    let url = format!(
        "https://www.omdbapi.com/?i={}&apikey={}",
        url_query_escape(imdb_id),
        url_query_escape(key)
    );
    let text = shared_http_client().get(&url).send().ok()?.text().ok()?;
    let omdb: OmdbResponse = serde_json::from_str(&text).ok()?;
    parse_omdb_response(omdb)
}

/// Queries OMDb API by IMDb ID (`i=tt...`) using the default API key.
pub fn lookup_omdb_by_id(imdb_id: &str) -> Option<FilmMetadata> {
    lookup_omdb_by_id_with_key(imdb_id, None)
}

fn lookup_omdb_search_with_key(query: &str, api_key: Option<&str>) -> Option<FilmMetadata> {
    let key = effective_omdb_key(api_key);
    let url = format!(
        "https://www.omdbapi.com/?s={}&apikey={}",
        url_query_escape(query),
        url_query_escape(key)
    );
    let text = shared_http_client().get(&url).send().ok()?.text().ok()?;
    let omdb_search: OmdbSearchResponse = serde_json::from_str(&text).ok()?;
    if omdb_search.response.as_deref() == Some("True")
        && let Some(first) = omdb_search.search.and_then(|v| v.into_iter().next())
        && let Some(ref imdb_id) = first.imdb_id
    {
        return lookup_omdb_by_id_with_key(imdb_id, api_key);
    }
    None
}

/// Queries OMDb API by exact title (`t=`), falling back to search (`s=`).
pub fn lookup_omdb_details_with_key(query: &str, api_key: Option<&str>) -> Option<FilmMetadata> {
    let key = effective_omdb_key(api_key);
    let url = format!(
        "https://www.omdbapi.com/?t={}&apikey={}",
        url_query_escape(query),
        url_query_escape(key)
    );
    if let Ok(resp) = shared_http_client().get(&url).send()
        && let Ok(text) = resp.text()
        && let Ok(omdb) = serde_json::from_str::<OmdbResponse>(&text)
        && let Some(meta) = parse_omdb_response(omdb)
    {
        return Some(meta);
    }
    lookup_omdb_search_with_key(query, api_key)
}

/// Queries OMDb API by title using the default API key.
pub fn lookup_omdb_details(query: &str) -> Option<FilmMetadata> {
    lookup_omdb_details_with_key(query, None)
}

/// Resolves the TMDB API key from `TMDB_API_KEY` environment variable or built-in fallback.
pub fn get_tmdb_api_key() -> String {
    std::env::var("TMDB_API_KEY").unwrap_or_else(|_| "3aec63790d50f3b9fc2efb4c15a8cf99".to_string())
}

/// Queries TMDB multi-search endpoint for movie/TV metadata details.
pub fn lookup_tmdb_details(query: &str) -> Option<FilmMetadata> {
    let api_key = get_tmdb_api_key();
    let url = reqwest::Url::parse_with_params(
        "https://api.themoviedb.org/3/search/multi",
        &[("api_key", api_key.as_str()), ("query", query)],
    )
    .ok()?;

    let text = shared_http_client().get(url).send().ok()?.text().ok()?;
    let resp: TmdbSearchContainer = serde_json::from_str(&text).ok()?;
    let item = resp.results?.into_iter().next()?;

    let title = item.title.or(item.name)?;
    let year = item
        .release_date
        .as_deref()
        .or(item.first_air_date.as_deref())
        .and_then(parse_year_from_str);
    let plot = item.overview.filter(|p| !p.is_empty());
    let rating = item.vote_average.map(|v| format!("{:.1}", v));
    let is_series = item.media_type.as_deref() == Some("tv");

    let (poster_url, poster_bytes) = if let Some(path) = item.poster_path {
        let full_url = format!("https://image.tmdb.org/t/p/w500{}", path);
        let bytes = shared_http_client()
            .get(&full_url)
            .send()
            .ok()
            .and_then(|r| r.bytes().ok())
            .map(|b| b.to_vec());
        (Some(full_url), bytes)
    } else {
        (None, None)
    };

    Some(FilmMetadata {
        title,
        year,
        runtime_secs: None,
        poster_url,
        plot,
        genre: None,
        director: None,
        actors: None,
        rating,
        is_series,
        total_seasons: None,
        poster_bytes,
    })
}

/// Queries TMDB to fetch a formatted TV episode filename including the episode title.
pub fn fetch_tv_episode_title(show_name: &str, season: u32, episode_num: u32) -> String {
    let clean_show = sanitize_filename(show_name);
    let api_key = get_tmdb_api_key();
    if let Ok(url) = reqwest::Url::parse_with_params(
        "https://api.themoviedb.org/3/search/tv",
        &[("api_key", api_key.as_str()), ("query", clean_show.as_str())],
    ) && let Ok(resp) = shared_http_client().get(url).send()
        && let Ok(text) = resp.text()
        && let Ok(data) = serde_json::from_str::<TmdbSearchContainer>(&text)
        && let Some(show_id) = data.results.and_then(|r| r.into_iter().next()).and_then(|s| s.id)
    {
        let ep_url = format!(
            "https://api.themoviedb.org/3/tv/{}/season/{}/episode/{}",
            show_id, season, episode_num
        );
        if let Ok(ep_url_parsed) =
            reqwest::Url::parse_with_params(&ep_url, &[("api_key", api_key.as_str())])
            && let Ok(ep_resp) = shared_http_client().get(ep_url_parsed).send()
            && let Ok(ep_text) = ep_resp.text()
            && let Ok(ep_json) = serde_json::from_str::<serde_json::Value>(&ep_text)
            && let Some(ep_name) = ep_json.get("name").and_then(|n| n.as_str())
            && !ep_name.trim().is_empty()
        {
            return format_episode_name_with_title(&clean_show, season, episode_num, Some(ep_name));
        }
    }

    format_episode_name_with_title(&clean_show, season, episode_num, None)
}

/// Resolves a raw DVD volume label, fingerprint, or title query across cache, TMDB, OMDb, and IMDb Suggest.
pub fn lookup_film_details_with_key(query: &str, api_key: Option<&str>) -> Result<FilmMetadata> {
    if query.starts_with("disc_")
        && let Some(cached) = DiskFingerprintCache::new().lookup(query)
    {
        return Ok(cached);
    }

    let parsed_info = parse_season_disc_from_label(query);
    let mut candidates = Vec::new();

    if !parsed_info.clean_title.is_empty() {
        let clean = normalize_search_title(&parsed_info.clean_title);
        candidates.push(clean.clone());
        if let Some(root) = clean.split(" vol ").next() {
            let root_str = root.trim().to_string();
            if !root_str.is_empty() && root_str != clean {
                candidates.push(root_str);
            }
        }
    }

    let cleaned_raw = query.replace(['_', '-'], " ").trim().to_lowercase();
    if cleaned_raw.is_empty() {
        return Err(anyhow!("Cleaned query is empty"));
    }

    let cleaned = normalize_search_title(&cleaned_raw);
    if !candidates.contains(&cleaned) {
        candidates.push(cleaned.clone());
    }
    if let Some(root) = cleaned.split(" vol").next() {
        let root_str = root.trim().to_string();
        if !root_str.is_empty() && !candidates.contains(&root_str) {
            candidates.push(root_str);
        }
    }

    for cand in &candidates {
        if let Some(tmdb_res) = lookup_tmdb_details(cand) {
            return Ok(tmdb_res);
        }
        if let Some(omdb_res) = lookup_omdb_details_with_key(cand, api_key) {
            return Ok(omdb_res);
        }
    }

    if let Some(tmdb_res) = lookup_tmdb_details(query) {
        return Ok(tmdb_res);
    }
    if let Some(omdb_res) = lookup_omdb_details_with_key(query, api_key) {
        return Ok(omdb_res);
    }

    // Fallback to IMDb Suggest JSONP API
    let first_char = cleaned
        .chars()
        .next()
        .ok_or_else(|| anyhow!("Empty query"))?;
    let mut url = reqwest::Url::parse("https://sg.media-imdb.com")?;
    url.set_path(&format!("suggests/{}/{}.json", first_char, cleaned));

    let response_text = shared_http_client()
        .get(url)
        .send()
        .context("Failed to send request to IMDb Suggest API")?
        .text()
        .context("Failed to read response body from IMDb Suggest API")?;

    let start_idx = response_text
        .find('{')
        .ok_or_else(|| anyhow!("Invalid JSONP response from IMDb: opening bracket not found"))?;
    let end_idx = response_text
        .rfind('}')
        .ok_or_else(|| anyhow!("Invalid JSONP response from IMDb: closing bracket not found"))?;
    if start_idx >= end_idx {
        return Err(anyhow!("Invalid JSONP response bounds"));
    }

    let parsed: ImdbSuggestResponse = serde_json::from_str(&response_text[start_idx..=end_idx])
        .context("Failed to parse IMDb Suggest JSON response")?;
    let best_match = parsed
        .d
        .iter()
        .find(|entry| entry.q.as_deref() == Some("feature"))
        .or_else(|| parsed.d.first())
        .ok_or_else(|| anyhow!("No match found on IMDb for query: {}", query))?;

    Ok(FilmMetadata {
        title: best_match.l.clone(),
        year: best_match.y,
        ..Default::default()
    })
}

/// Resolves film details using the default API key.
pub fn lookup_film_details(query: &str) -> Result<FilmMetadata> {
    lookup_film_details_with_key(query, None)
}

/// Concrete OMDb REST API metadata provider implementing [`MetadataProvider`].
#[derive(Debug, Default, Clone)]
pub struct OmdbMetadataProvider {
    pub custom_api_key: Option<String>,
}

impl OmdbMetadataProvider {
    pub fn new(api_key: Option<String>) -> Self {
        Self {
            custom_api_key: api_key,
        }
    }
}

impl MetadataProvider for OmdbMetadataProvider {
    fn search(&self, query: &str) -> Result<Vec<SearchCandidate>> {
        Ok(fetch_search_candidates_with_key(
            query,
            self.custom_api_key.as_deref(),
        ))
    }

    fn get_details_by_id(&self, id: &str) -> Result<Option<FilmMetadata>> {
        Ok(lookup_omdb_by_id_with_key(
            id,
            self.custom_api_key.as_deref(),
        ))
    }

    fn get_details_by_title_and_year(
        &self,
        title: &str,
        year: Option<u32>,
    ) -> Result<Option<FilmMetadata>> {
        let q = match year {
            Some(y) => format!("{} {}", title, y),
            None => title.to_string(),
        };
        Ok(lookup_film_details_with_key(&q, self.custom_api_key.as_deref()).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_omdb_metadata_parsers_and_provider_lifecycle() {
        assert_eq!(parse_runtime_minutes("137 min"), Some(8220.0));
        assert_eq!(parse_runtime_minutes("invalid"), None);
        assert_eq!(parse_iso_duration("PT2H17M"), Some(8220.0));
        assert_eq!(parse_iso_duration("PT1H30M15S"), Some(5415.0));
        assert_eq!(parse_iso_duration("invalid"), None);
        assert_eq!(parse_year_from_str("1986–"), Some(1986));
        assert_eq!(parse_year_from_str("2021-05-14"), Some(2021));
        assert_eq!(parse_year_from_str("invalid"), None);
        assert_eq!(normalize_search_title("dr who"), "doctor who");
        assert_eq!(normalize_search_title("kill bill vol1"), "kill bill vol 1");
        assert_eq!(
            normalize_imdb_id(" tt0090605 "),
            Some("tt0090605".to_string())
        );
        assert_eq!(normalize_imdb_id("invalid"), None);

        let omdb_item = OmdbSearchItem {
            title: Some("Aliens".to_string()),
            year: Some("1986".to_string()),
            imdb_id: Some("tt0090605".to_string()),
            type_field: Some("movie".to_string()),
            poster: Some("N/A".to_string()),
        };
        let cand = SearchCandidate::from(&omdb_item);
        assert_eq!(cand.title, "Aliens");
        assert_eq!(cand.year, Some(1986));
        assert_eq!(cand.poster_url, None);

        let provider = OmdbMetadataProvider::new(Some("custom_key".to_string()));
        assert_eq!(provider.custom_api_key.as_deref(), Some("custom_key"));
        assert_eq!(
            effective_omdb_key(provider.custom_api_key.as_deref()),
            "custom_key"
        );
        assert_eq!(effective_omdb_key(None), DEFAULT_OMDB_API_KEY);
    }
}
