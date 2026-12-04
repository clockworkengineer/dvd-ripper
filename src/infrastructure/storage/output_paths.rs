//! Output path resolution with collision handling (`--no-overwrite`) and directory containment checks.

use crate::cli::Args;
use crate::domain::naming::{
    format_episode_name_with_title, format_title_folder_name, resolve_films_root_with_tv,
    resolve_tv_root_with_films,
};
use crate::domain::value_objects::sanitize_filename;
use crate::infrastructure::storage::fs_util::ensure_path_contained;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// Resolves the output container extension (`iso`, `mkv`, `mp4`, or `mpg`) from CLI `Args`.
pub fn resolve_output_extension(args: &Args, allow_iso: bool) -> &'static str {
    if allow_iso && args.iso {
        "iso"
    } else if args.mkv {
        "mkv"
    } else if crate::infrastructure::ffmpeg::builder::is_transcode_enabled(args) {
        "mp4"
    } else {
        "mpg"
    }
}

/// Ensures parent directories exist and returns an absolute path, incrementing `_1`, `_2`, ... when `no_overwrite` is set.
pub fn ensure_absolute_parent_dir(path: PathBuf, no_overwrite: bool) -> Result<PathBuf> {
    let mut absolute_output = if path.is_absolute() {
        path
    } else {
        std::env::current_dir()?.join(path)
    };

    if no_overwrite && absolute_output.exists() {
        let parent = absolute_output
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .to_path_buf();
        let stem = absolute_output
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let ext = absolute_output
            .extension()
            .map(|e| e.to_string_lossy().to_string())
            .unwrap_or_default();

        let mut counter = 1u32;
        loop {
            let candidate_name = if ext.is_empty() {
                format!("{}_{}", stem, counter)
            } else {
                format!("{}_{}.{}", stem, counter, ext)
            };
            let candidate_path = parent.join(candidate_name);
            if !candidate_path.exists() {
                absolute_output = candidate_path;
                break;
            }
            counter += 1;
        }
    }

    if let Some(parent) = absolute_output.parent() {
        std::fs::create_dir_all(parent).context("Failed to create output parent directory")?;
    }

    Ok(absolute_output)
}

fn effective_folder<'a>(raw: &'a str, default: &'a str) -> &'a str {
    let trimmed = raw.trim();
    if trimmed.is_empty() { default } else { trimmed }
}

/// Resolves the absolute output file path for a film/movie rip with path-traversal containment.
pub fn resolve_output_path(
    args: &Args,
    film_name: Option<&str>,
    film_year: Option<u32>,
) -> Result<PathBuf> {
    let extension = resolve_output_extension(args, true);
    let films_dir = effective_folder(&args.films_dir, "Films");
    let tv_dir = effective_folder(&args.tv_dir, "TV");
    let films_root = resolve_films_root_with_tv(&args.out_dir, films_dir, tv_dir);

    let target_candidate = if let Some(name) = film_name.map(str::trim).filter(|s| !s.is_empty()) {
        let clean_name = sanitize_filename(name);
        let clean = if clean_name.is_empty() {
            "DVD_Rip".to_string()
        } else {
            clean_name
        };
        let segment = format_title_folder_name(&clean, film_year);
        films_root
            .join(&segment)
            .join(format!("{}.{}", segment, extension))
    } else if let Some(ref out) = args.output {
        let out_path = PathBuf::from(out);
        if out_path.is_absolute() {
            out_path
        } else {
            films_root.join(out_path)
        }
    } else {
        films_root.join(format!("output.{}", extension))
    };

    // Validate containment BEFORE creating any directories on disk.
    let contained = ensure_path_contained(&films_root, &target_candidate)?;
    let target_path = ensure_absolute_parent_dir(contained, args.no_overwrite)?;
    ensure_path_contained(&films_root, &target_path)
}

/// Resolves the absolute output file path for a TV series episode with optional episode title.
pub fn resolve_tv_output_path_with_title(
    args: &Args,
    show_name: Option<&str>,
    show_year: Option<u32>,
    season: u32,
    episode_num: u32,
    episode_title: Option<&str>,
) -> Result<PathBuf> {
    let extension = resolve_output_extension(args, false);
    let name = show_name.unwrap_or("Unknown Show");
    let clean_show = sanitize_filename(name);
    let show_folder = format_title_folder_name(&clean_show, show_year);
    let season_folder = format!("Season {:02}", season);
    let base_name = format_episode_name_with_title(&clean_show, season, episode_num, episode_title);
    let filename = format!("{}.{}", base_name, extension);

    let tv_dir = effective_folder(&args.tv_dir, "TV");
    let films_dir = effective_folder(&args.films_dir, "Films");
    let tv_root = resolve_tv_root_with_films(&args.out_dir, tv_dir, films_dir);

    let target_candidate = tv_root.join(show_folder).join(season_folder).join(filename);
    // Validate containment BEFORE creating any directories on disk.
    let contained = ensure_path_contained(&tv_root, &target_candidate)?;
    let target_path = ensure_absolute_parent_dir(contained, args.no_overwrite)?;
    ensure_path_contained(&tv_root, &target_path)
}

/// Resolves the absolute output file path for a TV episode without an episode title.
pub fn resolve_tv_output_path(
    args: &Args,
    show_name: Option<&str>,
    show_year: Option<u32>,
    season: u32,
    episode_num: u32,
) -> Result<PathBuf> {
    resolve_tv_output_path_with_title(args, show_name, show_year, season, episode_num, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::TestTempDir;

    #[test]
    fn test_resolve_movie_and_tv_output_paths_and_no_overwrite() {
        let dir = TestTempDir::new("out_paths");
        let mut args = Args::default();
        args.out_dir = dir.path().to_string_lossy().to_string();
        args.mkv = true;

        let movie = resolve_output_path(&args, Some("Aliens"), Some(1986)).unwrap();
        assert!(movie.to_string_lossy().ends_with("Aliens (1986).mkv"));

        std::fs::write(&movie, b"existing").unwrap();
        args.no_overwrite = true;
        let movie2 = resolve_output_path(&args, Some("Aliens"), Some(1986)).unwrap();
        assert!(movie2.to_string_lossy().ends_with("Aliens (1986)_1.mkv"));

        let ep = resolve_tv_output_path_with_title(
            &args,
            Some("The Office"),
            Some(2005),
            1,
            2,
            Some("Diversity Day"),
        )
        .unwrap();
        assert!(
            ep.to_string_lossy()
                .ends_with("The Office - S01E02 - Diversity Day.mkv")
        );

        args.iso = true;
        let iso = resolve_output_path(&args, Some("Matrix"), Some(1999)).unwrap();
        assert!(iso.to_string_lossy().ends_with("Matrix (1999).iso"));
    }
}
