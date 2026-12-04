//! Online metadata providers (OMDb, TVMaze) and local disc fingerprint caches.

pub mod cache;
pub mod omdb;
pub mod rosetta_registry;
pub mod tvmaze;

pub use cache::{CachedDiscEntry, DiskFingerprintCache};
pub use omdb::{
    OmdbMetadataProvider, fetch_search_candidates, lookup_film_details, lookup_omdb_by_id,
};
pub use rosetta_registry::{LocalRosettaRegistry, compute_optical_rosetta_hash};
pub use tvmaze::{
    TvMazeEpisode, TvmazeMetadataProvider, fetch_tvmaze_episodes, find_episode_title,
    parse_tvmaze_response,
};
