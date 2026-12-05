//! OMDb, TMDB, and IMDb Suggest REST metadata clients and [`MetadataProvider`] adapter.

use crate::domain::entities::media::{FilmMetadata, SearchCandidate};
use crate::domain::naming::{format_episode_name_with_title, parse_season_disc_from_label};
use crate::domain::ports::metadata::MetadataProvider;
use crate::domain::value_objects::sanitize_filename;
use crate::infrastructure::metadata::cache::DiskFingerprintCache;
#[cfg(not(feature = "http"))]
#[allow(unused_imports)]
use crate::infrastructure::system::http::url_query_escape;
#[cfg(feature = "http")]
use crate::infrastructure::system::http::{
    MAX_HTTP_IMAGE_BYTES, MAX_HTTP_JSON_BYTES, read_response_bytes_capped,
    read_response_text_capped, shared_http_client, url_query_escape, validate_safe_http_url,
};
#[allow(unused_imports)]
use anyhow::{Context, Result, anyhow};
use serde::Deserialize;
use std::fmt;

/// Single movie/series detail response from the OMDb API.
#[derive(Deserialize, Debug)]
pub struct OmdbResponse {
    /// Film or series title (`Title`).
    #[serde(rename = "Title")]
    pub title: Option<String>,
    /// Release year or year range string (`Year`).
    #[serde(rename = "Year")]
    pub year: Option<String>,
    /// Runtime string reported by OMDb (e.g., `"136 min"`).
    #[serde(rename = "Runtime")]
    pub runtime: Option<String>,
    /// Short plot synopsis (`Plot`).
    #[serde(rename = "Plot")]
    pub plot: Option<String>,
    /// Poster image URL or `"N/A"` (`Poster`).
    #[serde(rename = "Poster")]
    pub poster: Option<String>,
    /// Comma-separated genre list (`Genre`).
    #[serde(rename = "Genre")]
    pub genre: Option<String>,
    /// Director credit string (`Director`).
    #[serde(rename = "Director")]
    pub director: Option<String>,
    /// Comma-separated cast list (`Actors`).
    #[serde(rename = "Actors")]
    pub actors: Option<String>,
    /// IMDb rating string such as `"8.7"` (`imdbRating`).
    #[serde(rename = "imdbRating")]
    pub imdb_rating: Option<String>,
    /// Media type reported by OMDb, such as `"movie"` or `"series"` (`Type`).
    #[serde(rename = "Type")]
    pub type_field: Option<String>,
    /// Total number of seasons as a string for series entries (`totalSeasons`).
    #[serde(rename = "totalSeasons")]
    pub total_seasons: Option<String>,
    /// OMDb API status flag (`"True"` or `"False"`).
    #[serde(rename = "Response")]
    pub response: Option<String>,
}

/// Single search entry from OMDb (`s=`).
#[derive(Deserialize, Debug)]
pub struct OmdbSearchItem {
    /// Matched title string (`Title`).
    #[serde(rename = "Title")]
    pub title: Option<String>,
    /// Release year or year range string (`Year`).
    #[serde(rename = "Year")]
    pub year: Option<String>,
    /// IMDb identifier (e.g., `"tt0133093"`) (`imdbID`).
    #[serde(rename = "imdbID")]
    pub imdb_id: Option<String>,
    /// Media type such as `"movie"` or `"series"` (`Type`).
    #[serde(rename = "Type")]
    pub type_field: Option<String>,
    /// Poster image URL or `"N/A"` (`Poster`).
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

#[cfg(any(test, feature = "http"))]
#[derive(Deserialize, Debug)]
struct OmdbSearchResponse {
    #[serde(rename = "Search")]
    search: Option<Vec<OmdbSearchItem>>,
    #[serde(rename = "Response")]
    response: Option<String>,
}

#[cfg(any(test, feature = "http"))]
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

#[cfg(any(test, feature = "http"))]
#[derive(Deserialize, Debug)]
struct TmdbSearchContainer {
    results: Option<Vec<TmdbSearchResultItem>>,
}

#[cfg(any(test, feature = "http"))]
#[derive(Deserialize, Debug, Clone)]
struct ImdbSuggestImage {
    #[serde(rename = "imageUrl")]
    image_url: Option<String>,
}

#[cfg(any(test, feature = "http"))]
#[derive(Deserialize, Debug, Clone)]
struct ImdbEntry {
    id: Option<String>,
    l: String,
    y: Option<u32>,
    q: Option<String>,
    qid: Option<String>,
    s: Option<String>,
    i: Option<ImdbSuggestImage>,
}

#[cfg(any(test, feature = "http"))]
#[derive(Deserialize, Debug)]
struct ImdbSuggestResponse {
    #[serde(default)]
    d: Vec<ImdbEntry>,
}

#[cfg(any(test, feature = "http"))]
fn classify_imdb_entry_type(q: Option<&str>, qid: Option<&str>) -> (&'static str, bool) {
    let qid_lower = qid.unwrap_or("").to_ascii_lowercase();
    let q_lower = q.unwrap_or("").to_ascii_lowercase();
    if matches!(qid_lower.as_str(), "tvseries" | "tvminiseries")
        || q_lower.contains("tv series")
        || q_lower.contains("tv mini")
    {
        ("series", true)
    } else if qid_lower == "tvepisode" || q_lower.contains("episode") {
        ("episode", true)
    } else if qid_lower == "videogame" || q_lower.contains("video game") {
        ("game", false)
    } else if qid_lower == "video" || q_lower == "video" {
        ("video", false)
    } else {
        ("movie", false)
    }
}

#[cfg(any(test, feature = "http"))]
fn candidate_sort_key(cand: &SearchCandidate, query_lower: &str) -> (u8, u8) {
    let title_lower = cand.title.trim().to_ascii_lowercase();
    let match_tier = if !query_lower.is_empty() && title_lower == query_lower {
        0
    } else if !query_lower.is_empty() && title_lower.starts_with(query_lower) {
        1
    } else if !query_lower.is_empty() && title_lower.contains(query_lower) {
        2
    } else {
        3
    };
    let type_tier = match cand.type_field.to_ascii_lowercase().as_str() {
        "movie" | "series" => 0,
        "episode" => 1,
        "video" => 2,
        "game" => 3,
        _ => 2,
    };
    (match_tier, type_tier)
}

#[cfg(any(test, feature = "http"))]
fn rank_search_candidates(candidates: &mut [SearchCandidate], query: &str) {
    let query_lower = query.trim().to_ascii_lowercase();
    candidates.sort_by_key(|c| candidate_sort_key(c, &query_lower));
}

#[cfg(any(test, feature = "http"))]
fn parse_imdb_suggest_entries(raw: &str) -> Option<Vec<ImdbEntry>> {
    let trimmed = raw.trim();
    let json_slice = if trimmed.starts_with('{') {
        trimmed
    } else {
        let start_idx = trimmed.find('{')?;
        let end_idx = trimmed.rfind('}')?;
        if start_idx >= end_idx {
            return None;
        }
        &trimmed[start_idx..=end_idx]
    };
    let parsed: ImdbSuggestResponse = serde_json::from_str(json_slice).ok()?;
    Some(
        parsed
            .d
            .into_iter()
            .filter(|e| e.id.as_deref().is_some_and(|id| id.starts_with("tt")))
            .collect(),
    )
}

#[cfg(any(test, feature = "http"))]
fn parse_imdb_suggest_candidates(raw: &str, query: &str) -> Vec<SearchCandidate> {
    let Some(entries) = parse_imdb_suggest_entries(raw) else {
        return Vec::new();
    };
    let mut results = Vec::new();
    for entry in entries {
        let Some(imdb_id) = entry.id.filter(|id| id.starts_with("tt")) else {
            continue;
        };
        let (type_field, _) = classify_imdb_entry_type(entry.q.as_deref(), entry.qid.as_deref());
        let poster_url = entry
            .i
            .and_then(|img| img.image_url)
            .filter(|u| !u.trim().is_empty());
        let cand = SearchCandidate {
            title: entry.l,
            year: entry.y,
            imdb_id,
            type_field: type_field.to_string(),
            poster_url,
        };
        if !results
            .iter()
            .any(|c: &SearchCandidate| c.imdb_id == cand.imdb_id)
        {
            results.push(cand);
        }
    }
    rank_search_candidates(&mut results, query);
    results
}

#[cfg(any(test, feature = "http"))]
fn select_best_imdb_entry<'a>(entries: &'a [ImdbEntry], query: &str) -> Option<&'a ImdbEntry> {
    let query_lower = query.trim().to_ascii_lowercase();
    entries.iter().min_by_key(|entry| {
        let (type_field, _) = classify_imdb_entry_type(entry.q.as_deref(), entry.qid.as_deref());
        let title_lower = entry.l.trim().to_ascii_lowercase();
        let match_tier = if !query_lower.is_empty() && title_lower == query_lower {
            0u8
        } else if !query_lower.is_empty() && title_lower.starts_with(&query_lower) {
            1
        } else if !query_lower.is_empty() && title_lower.contains(&query_lower) {
            2
        } else {
            3
        };
        let type_tier = match type_field {
            "movie" | "series" => 0u8,
            "episode" => 1,
            "video" => 2,
            _ => 3,
        };
        (match_tier, type_tier)
    })
}

#[cfg(any(test, feature = "http"))]
fn strip_basic_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(feature = "http")]
fn fetch_imdb_suggest_json(query: &str) -> Option<String> {
    let clean = query.trim().to_lowercase();
    if clean.is_empty() {
        return None;
    }
    let bucket = clean
        .chars()
        .find(|c| c.is_ascii_alphanumeric())
        .unwrap_or('x');
    let escaped_path = url_query_escape(&clean).replace('+', "%20");
    let url = format!(
        "https://v3.sg.media-imdb.com/suggestion/{}/{}.json",
        bucket, escaped_path
    );
    let resp = shared_http_client().get(&url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    read_response_text_capped(resp, MAX_HTTP_JSON_BYTES).ok()
}

#[cfg(feature = "http")]
fn enrich_series_metadata_from_tvmaze(meta: &mut FilmMetadata) {
    #[derive(Deserialize)]
    struct TvMazeRating {
        average: Option<f64>,
    }
    #[derive(Deserialize)]
    struct TvMazeImage {
        original: Option<String>,
        medium: Option<String>,
    }
    #[derive(Deserialize)]
    struct TvMazeShowInfo {
        genres: Option<Vec<String>>,
        runtime: Option<u32>,
        #[serde(rename = "averageRuntime")]
        average_runtime: Option<u32>,
        rating: Option<TvMazeRating>,
        summary: Option<String>,
        image: Option<TvMazeImage>,
    }

    let url = format!(
        "https://api.tvmaze.com/singlesearch/shows?q={}",
        url_query_escape(&meta.title)
    );
    let Ok(resp) = shared_http_client().get(&url).send() else {
        return;
    };
    if !resp.status().is_success() {
        return;
    }
    let Ok(text) = read_response_text_capped(resp, MAX_HTTP_JSON_BYTES) else {
        return;
    };
    let Ok(info) = serde_json::from_str::<TvMazeShowInfo>(&text) else {
        return;
    };
    if meta.plot.is_none()
        && let Some(raw_summary) = info.summary
    {
        let clean = strip_basic_html_tags(&raw_summary);
        if !clean.is_empty() {
            meta.plot = Some(clean);
        }
    }
    if meta.genre.is_none()
        && let Some(genres) = info.genres
        && !genres.is_empty()
    {
        meta.genre = Some(genres.join(", "));
    }
    if meta.rating.is_none()
        && let Some(avg) = info.rating.and_then(|r| r.average)
    {
        meta.rating = Some(format!("{:.1}", avg));
    }
    if meta.runtime_secs.is_none()
        && let Some(mins) = info.runtime.or(info.average_runtime)
        && mins > 0
    {
        meta.runtime_secs = Some((mins as f64) * 60.0);
    }
    if meta.poster_url.is_none()
        && let Some(img) = info.image
        && let Some(p_url) = img.original.or(img.medium)
    {
        meta.poster_url = Some(p_url);
    }
}

#[cfg(feature = "http")]
fn imdb_entry_to_film_metadata(entry: &ImdbEntry) -> FilmMetadata {
    let (_, is_series) = classify_imdb_entry_type(entry.q.as_deref(), entry.qid.as_deref());
    let poster_url = entry
        .i
        .as_ref()
        .and_then(|img| img.image_url.clone())
        .filter(|u| !u.trim().is_empty());
    let actors = entry
        .s
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let mut meta = FilmMetadata {
        title: entry.l.clone(),
        year: entry.y,
        poster_url,
        actors,
        is_series,
        ..Default::default()
    };

    if is_series {
        enrich_series_metadata_from_tvmaze(&mut meta);
    }

    if let Some(ref p_url) = meta.poster_url
        && let Ok(safe_url) = validate_safe_http_url(p_url)
        && let Ok(resp) = shared_http_client().get(safe_url).send()
        && resp.status().is_success()
    {
        meta.poster_bytes = read_response_bytes_capped(resp, MAX_HTTP_IMAGE_BYTES).ok();
    }

    meta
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

#[cfg(any(test, feature = "http"))]
fn non_na(opt: Option<String>) -> Option<String> {
    opt.filter(|v| v != "N/A" && !v.trim().is_empty())
}

#[cfg(any(test, feature = "http"))]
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

    #[cfg(feature = "http")]
    let poster_bytes = poster_url.as_deref().and_then(|p_url| {
        let safe_url = validate_safe_http_url(p_url).ok()?;
        let resp = shared_http_client().get(safe_url).send().ok()?;
        if !resp.status().is_success() {
            return None;
        }
        read_response_bytes_capped(resp, MAX_HTTP_IMAGE_BYTES).ok()
    });
    #[cfg(not(feature = "http"))]
    let poster_bytes = None;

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

fn effective_omdb_key(custom_key: Option<&str>) -> Option<String> {
    if let Some(k) = custom_key.map(str::trim).filter(|k| !k.is_empty()) {
        return Some(k.to_string());
    }
    std::env::var("OMDB_API_KEY")
        .ok()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

/// Fetches candidate search matches from OMDb (when an API key is configured) with automatic
/// keyless fallback to IMDb Suggest v3, ranked with exact title matches first.
pub fn fetch_search_candidates_with_key(
    query: &str,
    api_key: Option<&str>,
) -> Vec<SearchCandidate> {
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

    #[cfg(not(feature = "http"))]
    {
        let _ = (effective_omdb_key(api_key), &search_terms);
        Vec::new()
    }
    #[cfg(feature = "http")]
    {
        let mut results = Vec::new();

        if let Some(key) = effective_omdb_key(api_key) {
            for term in &search_terms {
                let url = format!(
                    "https://www.omdbapi.com/?s={}&apikey={}",
                    url_query_escape(term),
                    url_query_escape(&key)
                );
                if let Ok(resp) = shared_http_client().get(&url).send()
                    && let Ok(text) = read_response_text_capped(resp, MAX_HTTP_JSON_BYTES)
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
        }

        if results.is_empty() {
            for term in &search_terms {
                if let Some(raw_json) = fetch_imdb_suggest_json(term) {
                    let imdb_cands = parse_imdb_suggest_candidates(&raw_json, term);
                    if !imdb_cands.is_empty() {
                        results = imdb_cands;
                        break;
                    }
                }
            }
        }

        if let Some(primary) = search_terms.first() {
            rank_search_candidates(&mut results, primary);
        }
        results
    }
}

/// Fetches candidate search matches using `OMDB_API_KEY` (when configured) or keyless IMDb Suggest.
pub fn fetch_search_candidates(query: &str) -> Vec<SearchCandidate> {
    fetch_search_candidates_with_key(query, None)
}

/// Queries OMDb API by IMDb ID (`i=tt...`) using an optional custom API key, falling back
/// to keyless IMDb Suggest v3 (plus TVMaze enrichment for TV series) when no OMDb key is set.
pub fn lookup_omdb_by_id_with_key(imdb_id: &str, api_key: Option<&str>) -> Option<FilmMetadata> {
    #[cfg(not(feature = "http"))]
    {
        let _ = (imdb_id, api_key);
        None
    }
    #[cfg(feature = "http")]
    {
        let clean_id = normalize_imdb_id(imdb_id)?;
        if let Some(key) = effective_omdb_key(api_key) {
            let url = format!(
                "https://www.omdbapi.com/?i={}&apikey={}",
                url_query_escape(&clean_id),
                url_query_escape(&key)
            );
            if let Ok(resp) = shared_http_client().get(&url).send()
                && let Ok(text) = read_response_text_capped(resp, MAX_HTTP_JSON_BYTES)
                && let Ok(omdb) = serde_json::from_str::<OmdbResponse>(&text)
                && let Some(meta) = parse_omdb_response(omdb)
            {
                return Some(meta);
            }
        }

        // Keyless fallback via IMDb Suggest v3 exact ID lookup (+ TVMaze details for TV series)
        let raw_json = fetch_imdb_suggest_json(&clean_id)?;
        let entries = parse_imdb_suggest_entries(&raw_json)?;
        let matched = entries
            .iter()
            .find(|e| e.id.as_deref() == Some(clean_id.as_str()))?;
        Some(imdb_entry_to_film_metadata(matched))
    }
}

/// Queries OMDb API by IMDb ID (`i=tt...`) using `OMDB_API_KEY` if configured.
pub fn lookup_omdb_by_id(imdb_id: &str) -> Option<FilmMetadata> {
    lookup_omdb_by_id_with_key(imdb_id, None)
}

#[cfg(feature = "http")]
fn lookup_omdb_search_with_key(query: &str, api_key: Option<&str>) -> Option<FilmMetadata> {
    let key = effective_omdb_key(api_key)?;
    let url = format!(
        "https://www.omdbapi.com/?s={}&apikey={}",
        url_query_escape(query),
        url_query_escape(&key)
    );
    let resp = shared_http_client().get(&url).send().ok()?;
    let text = read_response_text_capped(resp, MAX_HTTP_JSON_BYTES).ok()?;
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
    #[cfg(not(feature = "http"))]
    {
        let _ = (query, api_key);
        None
    }
    #[cfg(feature = "http")]
    {
        let key = effective_omdb_key(api_key)?;
        let url = format!(
            "https://www.omdbapi.com/?t={}&apikey={}",
            url_query_escape(query),
            url_query_escape(&key)
        );
        if let Ok(resp) = shared_http_client().get(&url).send()
            && let Ok(text) = read_response_text_capped(resp, MAX_HTTP_JSON_BYTES)
            && let Ok(omdb) = serde_json::from_str::<OmdbResponse>(&text)
            && let Some(meta) = parse_omdb_response(omdb)
        {
            return Some(meta);
        }
        lookup_omdb_search_with_key(query, api_key)
    }
}

/// Queries OMDb API by title using `OMDB_API_KEY` if configured.
pub fn lookup_omdb_details(query: &str) -> Option<FilmMetadata> {
    lookup_omdb_details_with_key(query, None)
}

/// Resolves the TMDB API key from the `TMDB_API_KEY` environment variable (no hardcoded fallback).
pub fn get_tmdb_api_key() -> Option<String> {
    std::env::var("TMDB_API_KEY")
        .ok()
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

#[cfg(any(test, feature = "http"))]
fn is_safe_tmdb_poster_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.contains("..")
        && !path.contains('?')
        && !path.contains('#')
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'.'))
}

#[cfg(feature = "http")]
fn send_tmdb_get(
    endpoint: &str,
    query_param: Option<(&str, &str)>,
    api_key: &str,
) -> Option<String> {
    // Support both TMDB v4 Bearer tokens and v3 API keys cleanly without leaking v4 tokens in URLs.
    let (url, use_bearer) = if api_key.contains('.') {
        let u = match query_param {
            Some((k, v)) => format!("{}?{}={}", endpoint, k, url_query_escape(v)),
            None => endpoint.to_string(),
        };
        (u, true)
    } else {
        let u = match query_param {
            Some((k, v)) => format!(
                "{}?api_key={}&{}={}",
                endpoint,
                url_query_escape(api_key),
                k,
                url_query_escape(v)
            ),
            None => format!("{}?api_key={}", endpoint, url_query_escape(api_key)),
        };
        (u, false)
    };
    let mut req = shared_http_client().get(&url);
    if use_bearer {
        req = req.header("Authorization", format!("Bearer {}", api_key));
    }
    let resp = req.send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    read_response_text_capped(resp, MAX_HTTP_JSON_BYTES).ok()
}

/// Queries TMDB multi-search endpoint for movie/TV metadata details.
pub fn lookup_tmdb_details(query: &str) -> Option<FilmMetadata> {
    #[cfg(not(feature = "http"))]
    {
        let _ = query;
        None
    }
    #[cfg(feature = "http")]
    {
        let api_key = get_tmdb_api_key()?;
        let text = send_tmdb_get(
            "https://api.themoviedb.org/3/search/multi",
            Some(("query", query)),
            &api_key,
        )?;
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

        let (poster_url, poster_bytes) = if let Some(path) = item.poster_path
            && is_safe_tmdb_poster_path(&path)
        {
            let full_url = format!("https://image.tmdb.org/t/p/w500{}", path);
            let bytes = validate_safe_http_url(&full_url)
                .ok()
                .and_then(|u| shared_http_client().get(u).send().ok())
                .filter(|r| r.status().is_success())
                .and_then(|r| read_response_bytes_capped(r, MAX_HTTP_IMAGE_BYTES).ok());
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
}

/// Queries TMDB to fetch a formatted TV episode filename including the episode title.
pub fn fetch_tv_episode_title(show_name: &str, season: u32, episode_num: u32) -> String {
    let clean_show = sanitize_filename(show_name);
    #[cfg(feature = "http")]
    if let Some(api_key) = get_tmdb_api_key()
        && let Some(text) = send_tmdb_get(
            "https://api.themoviedb.org/3/search/tv",
            Some(("query", clean_show.as_str())),
            &api_key,
        )
        && let Ok(data) = serde_json::from_str::<TmdbSearchContainer>(&text)
        && let Some(show_id) = data
            .results
            .and_then(|r| r.into_iter().next())
            .and_then(|s| s.id)
    {
        let ep_url = format!(
            "https://api.themoviedb.org/3/tv/{}/season/{}/episode/{}",
            show_id, season, episode_num
        );
        if let Some(ep_text) = send_tmdb_get(&ep_url, None, &api_key)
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

    // Fallback to keyless IMDb Suggest v3 API (requires `http` feature)
    #[cfg(not(feature = "http"))]
    {
        Err(anyhow!(
            "Online metadata lookup disabled (enable the `http` feature)"
        ))
    }
    #[cfg(feature = "http")]
    {
        for cand in &candidates {
            if let Some(raw_json) = fetch_imdb_suggest_json(cand)
                && let Some(entries) = parse_imdb_suggest_entries(&raw_json)
                && let Some(best_match) = select_best_imdb_entry(&entries, cand)
            {
                return Ok(imdb_entry_to_film_metadata(best_match));
            }
        }
        Err(anyhow!("No match found on IMDb for query: {}", query))
    }
}

/// Resolves film details using the default API key.
pub fn lookup_film_details(query: &str) -> Result<FilmMetadata> {
    lookup_film_details_with_key(query, None)
}

/// Concrete OMDb REST API metadata provider implementing [`MetadataProvider`].
#[derive(Default, Clone)]
pub struct OmdbMetadataProvider {
    /// Optional user-supplied OMDb API key overriding the built-in default key.
    pub custom_api_key: Option<String>,
}

impl fmt::Debug for OmdbMetadataProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OmdbMetadataProvider")
            .field(
                "custom_api_key",
                &self.custom_api_key.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

impl OmdbMetadataProvider {
    /// Creates a new `OmdbMetadataProvider` with an optional custom OMDb API key.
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
        assert!(!format!("{:?}", provider).contains("custom_key"));
        assert_eq!(
            effective_omdb_key(provider.custom_api_key.as_deref()).as_deref(),
            Some("custom_key")
        );
        assert!(is_safe_tmdb_poster_path("/abc123.jpg"));
        assert!(!is_safe_tmdb_poster_path("/../evil.jpg"));
        assert!(!is_safe_tmdb_poster_path("https://evil.com/x.jpg"));
    }

    #[test]
    fn test_imdb_suggest_ranking_prefers_exact_tv_series_over_unrelated_feature() {
        // Real IMDb Suggest v3 payload structure returned for "Game Of Thrones"
        let sample = r#"{
            "d": [
                {"id": "nm0000123", "l": "Some Actor", "s": "Actor"},
                {"id": "tt31205904", "l": "Aegon's Conquest", "q": "feature", "qid": "movie", "y": 2029},
                {"id": "tt3131362", "l": "Sex Game of Thrones", "q": "video", "qid": "video", "y": 2012},
                {"i": {"imageUrl": "https://m.media-amazon.com/images/got.jpg"}, "id": "tt0944947", "l": "Game of Thrones", "q": "TV series", "qid": "tvSeries", "s": "Emilia Clarke, Peter Dinklage", "y": 2011},
                {"id": "tt10090796", "l": "Game of Thrones: The Last Watch", "q": "TV movie", "qid": "tvMovie", "y": 2019},
                {"id": "tt11198330", "l": "House of the Dragon", "q": "TV series", "qid": "tvSeries", "y": 2022}
            ]
        }"#;

        let candidates = parse_imdb_suggest_candidates(sample, "Game Of Thrones");
        // Non-title person entry (`nm...`) must be excluded
        assert!(candidates.iter().all(|c| c.imdb_id.starts_with("tt")));
        assert_eq!(candidates.len(), 5);
        // Exact match "Game of Thrones" (2011, series) MUST rank #1 ahead of "Aegon's Conquest"
        assert_eq!(candidates[0].imdb_id, "tt0944947");
        assert_eq!(candidates[0].title, "Game of Thrones");
        assert_eq!(candidates[0].year, Some(2011));
        assert_eq!(candidates[0].type_field, "series");
        assert_eq!(
            candidates[0].poster_url.as_deref(),
            Some("https://m.media-amazon.com/images/got.jpg")
        );
        // Prefix movie match beats unrelated feature & video entries
        assert_eq!(candidates[1].imdb_id, "tt10090796");

        let entries = parse_imdb_suggest_entries(sample).unwrap();
        let best = select_best_imdb_entry(&entries, "Game Of Thrones").unwrap();
        assert_eq!(best.id.as_deref(), Some("tt0944947"));
        assert_eq!(best.l, "Game of Thrones");
        assert_eq!(
            classify_imdb_entry_type(best.q.as_deref(), best.qid.as_deref()),
            ("series", true)
        );
        assert_eq!(
            strip_basic_html_tags("<p>Based on <i>A Song of Ice</i> &amp; Fire.</p>"),
            "Based on A Song of Ice & Fire."
        );
    }

    #[test]
    fn test_omdb_response_parsing_classification_and_edge_cases() {
        // parse_omdb_response: Response=False or missing Title returns None
        let failed = OmdbResponse {
            title: Some("Aliens".to_string()),
            year: None,
            runtime: None,
            plot: None,
            poster: None,
            genre: None,
            director: None,
            actors: None,
            imdb_rating: None,
            type_field: None,
            total_seasons: None,
            response: Some("False".to_string()),
        };
        assert!(parse_omdb_response(failed).is_none());

        let no_title = OmdbResponse {
            title: None,
            year: None,
            runtime: None,
            plot: None,
            poster: None,
            genre: None,
            director: None,
            actors: None,
            imdb_rating: None,
            type_field: None,
            total_seasons: None,
            response: Some("True".to_string()),
        };
        assert!(parse_omdb_response(no_title).is_none());

        // Valid series response filters "N/A" fields and parses total_seasons & runtime (no HTTP when poster is N/A)
        let valid_series = OmdbResponse {
            title: Some("Breaking Bad".to_string()),
            year: Some("2008–2013".to_string()),
            runtime: Some("49 min".to_string()),
            plot: Some("A chemistry teacher turns to cooking meth.".to_string()),
            poster: Some("N/A".to_string()),
            genre: Some("Crime, Drama".to_string()),
            director: Some("N/A".to_string()),
            actors: Some("Bryan Cranston, Aaron Paul".to_string()),
            imdb_rating: Some("9.5".to_string()),
            type_field: Some("series".to_string()),
            total_seasons: Some("5".to_string()),
            response: Some("True".to_string()),
        };
        let meta = parse_omdb_response(valid_series).unwrap();
        assert_eq!(meta.title, "Breaking Bad");
        assert_eq!(meta.year, Some(2008));
        assert_eq!(meta.runtime_secs, Some(2940.0));
        assert!(meta.is_series);
        assert_eq!(meta.total_seasons, Some(5));
        assert_eq!(meta.poster_url, None);
        assert_eq!(meta.director, None);
        assert_eq!(meta.rating.as_deref(), Some("9.5"));

        // classify_imdb_entry_type covers all media types
        assert_eq!(
            classify_imdb_entry_type(None, Some("tvSeries")),
            ("series", true)
        );
        assert_eq!(
            classify_imdb_entry_type(None, Some("tvMiniSeries")),
            ("series", true)
        );
        assert_eq!(
            classify_imdb_entry_type(Some("TV mini-series"), None),
            ("series", true)
        );
        assert_eq!(
            classify_imdb_entry_type(None, Some("tvEpisode")),
            ("episode", true)
        );
        assert_eq!(
            classify_imdb_entry_type(Some("TV episode"), None),
            ("episode", true)
        );
        assert_eq!(
            classify_imdb_entry_type(None, Some("videoGame")),
            ("game", false)
        );
        assert_eq!(
            classify_imdb_entry_type(Some("Video game"), None),
            ("game", false)
        );
        assert_eq!(
            classify_imdb_entry_type(None, Some("video")),
            ("video", false)
        );
        assert_eq!(
            classify_imdb_entry_type(Some("feature"), Some("movie")),
            ("movie", false)
        );

        // JSONP wrapper parsing & malformed payloads & duplicate deduplication
        let jsonp = r#"imdb$aliens({"d":[{"id":"tt0090605","l":"Aliens","y":1986,"qid":"movie","i":{"imageUrl":""}},{"id":"tt0090605","l":"Aliens","y":1986,"qid":"movie"}]})"#;
        let cands = parse_imdb_suggest_candidates(jsonp, "Aliens");
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].poster_url, None); // empty imageUrl filtered out

        assert!(parse_imdb_suggest_entries("not json at all").is_none());
        assert!(parse_imdb_suggest_entries("}invalid{").is_none());
        assert!(parse_imdb_suggest_candidates("garbage", "x").is_empty());

        // Candidate ranking tiers across match types and media types
        let mut ranked = vec![
            SearchCandidate {
                title: "Unrelated".to_string(),
                year: None,
                imdb_id: "tt1".to_string(),
                type_field: "game".to_string(),
                poster_url: None,
            },
            SearchCandidate {
                title: "The Matrix Reloaded".to_string(),
                year: Some(2003),
                imdb_id: "tt2".to_string(),
                type_field: "movie".to_string(),
                poster_url: None,
            },
            SearchCandidate {
                title: "Matrix".to_string(),
                year: Some(1999),
                imdb_id: "tt3".to_string(),
                type_field: "episode".to_string(),
                poster_url: None,
            },
            SearchCandidate {
                title: "Matrix".to_string(),
                year: Some(1999),
                imdb_id: "tt4".to_string(),
                type_field: "movie".to_string(),
                poster_url: None,
            },
            SearchCandidate {
                title: "Matrix".to_string(),
                year: Some(1999),
                imdb_id: "tt5".to_string(),
                type_field: "video".to_string(),
                poster_url: None,
            },
        ];
        rank_search_candidates(&mut ranked, "matrix");
        assert_eq!(ranked[0].imdb_id, "tt4"); // exact + movie
        assert_eq!(ranked[1].imdb_id, "tt3"); // exact + episode
        assert_eq!(ranked[2].imdb_id, "tt5"); // exact + video
        assert_eq!(ranked[3].imdb_id, "tt2"); // contains + movie
        assert_eq!(ranked[4].imdb_id, "tt1"); // none + game

        // HTML stripping entities
        assert_eq!(
            strip_basic_html_tags("<b>A &quot;B&quot; &#39;C&#39; &apos;D&apos; &lt;1&gt;</b>"),
            "A \"B\" 'C' 'D' <1>"
        );

        // Numeric & normalization boundary cases
        assert_eq!(parse_runtime_minutes("0 min"), None);
        assert_eq!(parse_runtime_minutes("-10 min"), None);
        assert_eq!(parse_year_from_str("1887"), None);
        assert_eq!(parse_year_from_str("1888"), Some(1888));
        assert_eq!(parse_year_from_str("2100"), Some(2100));
        assert_eq!(parse_year_from_str("2101"), None);
        assert_eq!(parse_year_from_str("99"), None);
        assert_eq!(parse_iso_duration("PT0S"), None);
        assert_eq!(parse_iso_duration("PT45S"), Some(45.0));
        assert_eq!(
            normalize_search_title("dr. strangelove vol2 vol3 vol4"),
            "doctor strangelove vol 2 vol 3 vol 4"
        );
        assert_eq!(normalize_imdb_id("tt12345"), None);
        assert_eq!(normalize_imdb_id("tt123456a"), None);
        assert!(!is_safe_tmdb_poster_path("/abc.jpg?x=1"));
        assert!(!is_safe_tmdb_poster_path("/abc.jpg#frag"));

        // Empty cleaned query returns Err immediately without network I/O
        assert!(lookup_film_details_with_key("___---   ", None).is_err());
    }
}
