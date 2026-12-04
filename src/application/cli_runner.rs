//! Single Responsibility (SRP/SOLID): Application CLI execution runner and interactive candidate resolver.

use crate::AppContainer;
use crate::application::execute_rip_plan::{ExecuteRipPlanUseCase, RipPlanRequest};
use crate::cli::Args;
use crate::domain::entities::media::FilmMetadata;
use anyhow::{Result, anyhow};
use std::sync::Arc;

type ResolvedMetadataTuple = (Option<String>, Option<u32>, Option<f64>, Option<Vec<u8>>);

/// Interactive and automated CLI metadata resolution coordinator.
pub struct CliMetadataResolver<'a> {
    container: &'a AppContainer,
}

impl<'a> CliMetadataResolver<'a> {
    /// Creates a new [`CliMetadataResolver`] backed by the given [`AppContainer`].
    pub fn new(container: &'a AppContainer) -> Self {
        Self { container }
    }

    fn accept_metadata(
        &self,
        args: &mut Args,
        meta: FilmMetadata,
        save_fp_hash: Option<&str>,
        log_prefix: &str,
    ) -> ResolvedMetadataTuple {
        let clean_name = crate::domain::value_objects::sanitize_filename(&meta.title);
        let runtime_desc = meta
            .runtime_secs
            .map(|r| format!(", {:.0} mins", r / 60.0))
            .unwrap_or_default();
        println!(
            "{}: {} ({:?}{})",
            log_prefix, clean_name, meta.year, runtime_desc
        );
        if meta.is_series {
            println!("Media identified as TV Series.");
            args.tv = true;
        }
        if let Some(fp_hash) = save_fp_hash {
            let _ = self
                .container
                .fingerprint_repo
                .save_fingerprint(fp_hash, &meta);
        }
        (
            Some(clean_name),
            meta.year,
            meta.runtime_secs,
            meta.poster_bytes,
        )
    }

    /// Resolves film metadata, release year, running time, and cover poster bytes for CLI mode execution.
    pub fn resolve_metadata(
        &self,
        args: &mut Args,
        volume_label: Option<&str>,
    ) -> ResolvedMetadataTuple {
        let dvd_path = std::path::Path::new(&args.input);
        let fp_hash = self.container.disc_inspector.compute_fingerprint(dvd_path);

        // 1. Direct explicit IMDb ID selection takes highest precedence
        if let Some(ref imdb_id) = args.imdb_id {
            println!("Looking up exact IMDb ID: {}", imdb_id);
            if let Ok(Some(meta)) = self.container.metadata_provider.get_details_by_id(imdb_id) {
                return self.accept_metadata(args, meta, None, "IMDb ID Match");
            } else {
                println!(
                    "Warning: Could not fetch details for IMDb ID '{}'.",
                    imdb_id
                );
            }
        }

        // 2. Disc Fingerprint Cache Auto-Match
        if let Some(cached_meta) = self.container.fingerprint_repo.lookup_fingerprint(&fp_hash) {
            return self.accept_metadata(
                args,
                cached_meta,
                None,
                &format!(
                    "[Fingerprint Auto-Match] Found cached disc ID '{}'",
                    fp_hash
                ),
            );
        }

        if let Some(vl) = volume_label
            && args.season == 1
            && let Some(s) = crate::domain::naming::extract_season_from_string(vl)
        {
            args.season = s;
        }

        // 3. Search query or volume label detection
        let search_term = if let Some(ref q) = args.search {
            Some(q.clone())
        } else {
            volume_label.map(crate::domain::naming::normalize_volume_label_title)
        };

        if let Some(query) = search_term {
            if args.search.is_some() {
                println!("Searching IMDb candidates for query: '{}'", query);
            } else {
                println!("Detected DVD Volume Label: {}", query);
            }

            let candidates = self
                .container
                .metadata_provider
                .search(&query)
                .unwrap_or_default();
            let mut selected_candidate_id: Option<String> = None;

            if !candidates.is_empty() {
                if let Some(idx) = args.select_index {
                    if idx >= 1 && idx <= candidates.len() {
                        let cand = &candidates[idx - 1];
                        println!(
                            "Selected candidate #{}/{} from CLI argument: {} ({:?}) [{}]",
                            idx,
                            candidates.len(),
                            cand.title,
                            cand.year,
                            cand.imdb_id
                        );
                        selected_candidate_id = Some(cand.imdb_id.clone());
                    } else {
                        println!(
                            "Warning: Invalid --select-index {}, available range is 1-{}",
                            idx,
                            candidates.len()
                        );
                    }
                } else if args.search.is_some() || candidates.len() > 1 {
                    println!("\n--- IMDb Search Candidates for '{}' ---", query);
                    for (i, cand) in candidates.iter().enumerate() {
                        let yr_str = cand.year.map(|y| format!(" ({})", y)).unwrap_or_default();
                        println!(
                            "  [{}] {} {} - [{}] ({})",
                            i + 1,
                            cand.title,
                            yr_str,
                            cand.imdb_id,
                            cand.type_field
                        );
                    }
                    println!("  [0] Skip candidate selection / use auto-detection");

                    use std::io::{self, Write};
                    print!(
                        "Select entry [1-{}, default 1, 0 to skip]: ",
                        candidates.len()
                    );
                    let _ = io::stdout().flush();
                    let mut input = String::new();
                    if io::stdin().read_line(&mut input).is_ok() {
                        let trimmed = input.trim();
                        if trimmed.is_empty() {
                            selected_candidate_id = Some(candidates[0].imdb_id.clone());
                        } else if let Ok(num) = trimmed.parse::<usize>() {
                            if num >= 1 && num <= candidates.len() {
                                selected_candidate_id = Some(candidates[num - 1].imdb_id.clone());
                            } else if num == 0 {
                                println!("Skipped candidate selection.");
                            }
                        }
                    }
                }
            }

            if let Some(imdb_id) = selected_candidate_id
                && let Ok(Some(meta)) = self.container.metadata_provider.get_details_by_id(&imdb_id)
            {
                return self.accept_metadata(args, meta, Some(&fp_hash), "Selected Metadata");
            }

            // Fallback to get_details_by_title_and_year if no candidate selected or search returned empty
            match self
                .container
                .metadata_provider
                .get_details_by_title_and_year(&query, None)
            {
                Ok(Some(meta)) => {
                    return self.accept_metadata(args, meta, Some(&fp_hash), "Metadata Result");
                }
                Ok(None) => {
                    println!("Warning: No metadata details found for '{}'.", query);
                }
                Err(e) => {
                    println!(
                        "Warning: Failed to look up metadata details for '{}': {}",
                        query, e
                    );
                }
            }
        } else {
            println!("Warning: Could not detect DVD volume label and no search query provided.");
        }

        (None, None, None, None)
    }
}

/// Orchestrates command-line application execution modes (Single Title, TV Series, ISO dump, Diagnostics).
pub struct CliApplicationRunner {
    container: Arc<AppContainer>,
}

impl CliApplicationRunner {
    /// Creates a new [`CliApplicationRunner`] backed by the shared [`AppContainer`].
    pub fn new(container: Arc<AppContainer>) -> Self {
        Self { container }
    }

    /// Executes the CLI workflow based on parsed arguments.
    pub fn run(&self, mut args: Args) -> Result<()> {
        let dvd_path = crate::infrastructure::optical::normalize_dvd_path(&args.input);
        if !dvd_path.exists() {
            return Err(anyhow!(
                "DVD drive or path does not exist: {}",
                dvd_path.display()
            ));
        }
        println!("Target DVD path: {}", dvd_path.display());

        if args.check_protection {
            println!("\n--- [Disc Copy Protection Diagnostic Report] ---");
            let report = self.container.disc_inspector.inspect_protection(&dvd_path);
            for note in &report.diagnostic_notes {
                println!("  • {}", note);
            }
            println!("------------------------------------------------\n");
        }

        if args.benchmark {
            println!("\n--- [Optical Drive Throughput Benchmark Diagnostic] ---");
            println!(
                "Running 10-second optical sector read speed test on '{}'...",
                dvd_path.display()
            );
            match self.container.drive_benchmark.benchmark(&dvd_path, 10) {
                Ok(report) => {
                    println!("  • Drive Path     : {}", report.drive_path);
                    println!("  • Test Duration  : {} seconds", report.test_duration_secs);
                    println!("  • Read Throughput: {:.2} MB/s", report.read_speed_mbps);
                    println!(
                        "  • Demux Rate     : {:.2} MB/s ({} FPS)",
                        report.demux_speed_mbps, report.fps
                    );
                    println!("  • Performance    : {}", report.rating_summary);
                }
                Err(e) => {
                    println!("  • Benchmark Error: {}", e);
                }
            }
            println!("--------------------------------------------------------\n");
            return Ok(());
        }

        let volume_label = self.container.disc_inspector.read_volume_label(&dvd_path);
        let resolver = CliMetadataResolver::new(&self.container);
        let (title_name, title_year, film_runtime, poster_bytes) =
            resolver.resolve_metadata(&mut args, volume_label.as_deref());

        if title_name.is_none() {
            return Err(anyhow!(
                "Ripping disabled: No movie searched and selected. Please specify --search <QUERY> or --imdb-id <ID> to select a movie."
            ));
        }

        let plan = RipPlanRequest {
            args,
            dvd_path,
            title_name,
            title_year,
            volume_label,
            expected_runtime_secs: film_runtime,
            poster_bytes,
            detected_episodes: Vec::new(),
            tv_batch_extension_override: None,
            run_post_processor: true,
            run_ocr_sidecar: true,
        };

        ExecuteRipPlanUseCase::new(self.container.clone()).execute(&plan, None, None)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_runner_nonexistent_drive() {
        let container = Arc::new(AppContainer::build_production("ffmpeg"));
        let runner = CliApplicationRunner::new(container);

        let mut args = Args::default();
        args.input = "Z:\\DefinitelyNonExistentDrive_987".to_string();

        let res = runner.run(args);
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("does not exist"));
    }

    #[test]
    fn test_cli_runner_benchmark_flag() {
        let container = Arc::new(AppContainer::build_production("ffmpeg"));
        let runner = CliApplicationRunner::new(container);

        let temp = std::env::temp_dir();
        let mut args = Args::default();
        args.input = temp.to_string_lossy().to_string();
        args.benchmark = true;

        let res = runner.run(args);
        assert!(res.is_ok());
    }

    #[test]
    fn test_cli_runner_check_protection_flag_no_selection() {
        let container = Arc::new(AppContainer::build_production("ffmpeg"));
        let runner = CliApplicationRunner::new(container);

        let temp = std::env::temp_dir().join(format!(
            "test_unsearchable_xyz_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&temp);
        let mut args = Args::default();
        args.input = temp.to_string_lossy().to_string();
        args.check_protection = true;

        // Will print protection notes, then fail because no movie was selected
        let res = runner.run(args);
        assert!(res.is_err());
        assert!(
            res.unwrap_err()
                .to_string()
                .contains("No movie searched and selected")
        );
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn test_cli_metadata_resolver_select_index() {
        let container = AppContainer::build_production("ffmpeg");
        let resolver = CliMetadataResolver::new(&container);

        let mut args = Args::default();
        args.input = "Z:\\Disc_Unique_Path_1".to_string();
        args.search = Some("Aliens".to_string());
        args.select_index = Some(1);

        let (title, year, _runtime, _bytes) = resolver.resolve_metadata(&mut args, None);
        if let Some(t) = title {
            assert!(!t.is_empty());
            assert!(year.is_some());
        }

        // Invalid select index falls back to lookup_film_details
        let mut args2 = Args::default();
        args2.input = "Z:\\Disc_Unique_Path_2".to_string();
        args2.search = Some("Aliens".to_string());
        args2.select_index = Some(999);
        let (title2, _, _, _) = resolver.resolve_metadata(&mut args2, None);
        if let Some(t2) = title2 {
            assert!(!t2.is_empty());
        }

        // Completely unmatched search query returns None
        let mut args3 = Args::default();
        args3.input = "Z:\\Disc_Unique_Path_3".to_string();
        args3.search = Some("xyznonexistentmoviequery999888".to_string());
        let (title3, _, _, _) = resolver.resolve_metadata(&mut args3, None);
        assert!(title3.is_none());
    }

    #[test]
    fn test_cli_metadata_resolver_exact_imdb_id() {
        let container = AppContainer::build_production("ffmpeg");
        let resolver = CliMetadataResolver::new(&container);

        let mut args = Args::default();
        args.input = format!(
            "Z:\\Unique_Test_Imdb_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        args.imdb_id = Some("tt0090605".to_string()); // Aliens (1986)

        let (title, year, _runtime, _bytes) = resolver.resolve_metadata(&mut args, None);
        if let Some(t) = title {
            assert!(!t.is_empty());
            assert_eq!(year, Some(1986));
        }

        // Nonexistent IMDb ID
        let mut args2 = Args::default();
        args2.input = format!(
            "Z:\\Unique_Test_Imdb_Nonexistent_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        args2.imdb_id = Some("tt00000000000".to_string());
        let (title2, _, _, _) = resolver.resolve_metadata(&mut args2, None);
        assert!(title2.is_none());
    }

    #[test]
    fn test_cli_runner_iso_execution() {
        use crate::domain::entities::media::{FilmMetadata, SearchCandidate};
        use crate::domain::ports::testing::{
            FixedDiskSpaceGuard, InMemoryBoxSetRepository, InMemoryFingerprintRepository,
            InMemoryHistoryRepository, InMemoryJobQueueRepository, InMemoryRosettaRegistry,
            MockAcousticSupervisor, MockDiscInspector, MockDriveBenchmarkService,
            MockDriveDetector, MockFileDialogService, MockIsoArchiver, MockMetadataProvider,
            MockStreamProber, MockThumbnailExtractor, MockTranscoder, MockTrayController,
            MockTvMetadataProvider, MockVideoAnalyzer, RecordingNotifier, RecordingPostProcessor,
            TestTempDir,
        };

        let tmp = TestTempDir::new("cli_iso");
        let temp_dvd = tmp.path().join("dvd");
        let temp_out = tmp.path().join("out");
        let video_ts = temp_dvd.join("VIDEO_TS");
        std::fs::create_dir_all(&video_ts).unwrap();
        std::fs::create_dir_all(&temp_out).unwrap();
        std::fs::write(video_ts.join("VIDEO_TS.IFO"), b"DUMMY_IFO").unwrap();

        let iso_archiver = Arc::new(MockIsoArchiver::new());
        let meta = Arc::new(
            MockMetadataProvider::new()
                .with_candidates(vec![SearchCandidate {
                    title: "Aliens".to_string(),
                    year: Some(1986),
                    imdb_id: "tt0090605".to_string(),
                    type_field: "movie".to_string(),
                    poster_url: None,
                }])
                .with_details(FilmMetadata {
                    title: "Aliens".to_string(),
                    year: Some(1986),
                    ..Default::default()
                }),
        );

        let container = Arc::new(
            AppContainer::builder("ffmpeg")
                .with_transcoder(Arc::new(MockTranscoder::new()))
                .with_metadata_provider(meta)
                .with_tv_metadata_provider(Arc::new(MockTvMetadataProvider::default()))
                .with_fingerprint_repo(Arc::new(InMemoryFingerprintRepository::new()))
                .with_drive_detector(Arc::new(MockDriveDetector::default()))
                .with_disc_inspector(Arc::new(MockDiscInspector::with_label("ALIENS")))
                .with_tray_controller(Arc::new(MockTrayController::new()))
                .with_acoustic_supervisor(Arc::new(MockAcousticSupervisor::new()))
                .with_drive_benchmark(Arc::new(MockDriveBenchmarkService::new()))
                .with_thumbnail_extractor(Arc::new(MockThumbnailExtractor::new()))
                .with_stream_prober(Arc::new(MockStreamProber::new()))
                .with_video_analyzer(Arc::new(MockVideoAnalyzer::new()))
                .with_iso_archiver(iso_archiver.clone())
                .with_notifier(Arc::new(RecordingNotifier::new()))
                .with_post_processor(Arc::new(RecordingPostProcessor::new()))
                .with_history_repo(Arc::new(InMemoryHistoryRepository::new()))
                .with_job_queue_repo(Arc::new(InMemoryJobQueueRepository::new()))
                .with_boxset_repo(Arc::new(InMemoryBoxSetRepository::new()))
                .with_disk_guard(Arc::new(FixedDiskSpaceGuard::new(500)))
                .with_dialog_service(Arc::new(MockFileDialogService::new()))
                .with_rosetta_registry(Arc::new(InMemoryRosettaRegistry::new()))
                .build(),
        );
        let runner = CliApplicationRunner::new(container);

        let mut args = Args::default();
        args.input = temp_dvd.to_string_lossy().to_string();
        args.out_dir = temp_out.to_string_lossy().to_string();
        args.search = Some("Aliens".to_string());
        args.select_index = Some(1);
        args.iso = true;
        args.min_free_gb = 0;

        runner.run(args).unwrap();
        assert_eq!(iso_archiver.calls().len(), 1);
    }

    #[test]
    fn test_cli_runner_tv_execution() {
        use crate::domain::entities::media::{FilmMetadata, SearchCandidate};
        use crate::domain::ports::testing::{
            FixedDiskSpaceGuard, InMemoryBoxSetRepository, InMemoryFingerprintRepository,
            InMemoryHistoryRepository, InMemoryJobQueueRepository, InMemoryRosettaRegistry,
            MockAcousticSupervisor, MockDiscInspector, MockDriveBenchmarkService,
            MockDriveDetector, MockFileDialogService, MockIsoArchiver, MockMetadataProvider,
            MockStreamProber, MockThumbnailExtractor, MockTranscoder, MockTrayController,
            MockTvMetadataProvider, MockVideoAnalyzer, RecordingNotifier, RecordingPostProcessor,
            TestTempDir,
        };

        let tmp = TestTempDir::new("cli_tv");
        let temp_dvd = tmp.path().join("dvd");
        let temp_out = tmp.path().join("out");
        std::fs::create_dir_all(&temp_dvd).unwrap();
        std::fs::create_dir_all(&temp_out).unwrap();

        let transcoder = Arc::new(MockTranscoder::new());
        let meta = Arc::new(
            MockMetadataProvider::new()
                .with_candidates(vec![SearchCandidate {
                    title: "Firefly".to_string(),
                    year: Some(2002),
                    imdb_id: "tt0303461".to_string(),
                    type_field: "series".to_string(),
                    poster_url: None,
                }])
                .with_details(FilmMetadata {
                    title: "Firefly".to_string(),
                    year: Some(2002),
                    is_series: true,
                    ..Default::default()
                }),
        );

        let container = Arc::new(
            AppContainer::builder("ffmpeg")
                .with_transcoder(transcoder.clone())
                .with_metadata_provider(meta)
                .with_tv_metadata_provider(Arc::new(MockTvMetadataProvider::default()))
                .with_fingerprint_repo(Arc::new(InMemoryFingerprintRepository::new()))
                .with_drive_detector(Arc::new(MockDriveDetector::default()))
                .with_disc_inspector(Arc::new(MockDiscInspector::with_label("FIREFLY_S1")))
                .with_tray_controller(Arc::new(MockTrayController::new()))
                .with_acoustic_supervisor(Arc::new(MockAcousticSupervisor::new()))
                .with_drive_benchmark(Arc::new(MockDriveBenchmarkService::new()))
                .with_thumbnail_extractor(Arc::new(MockThumbnailExtractor::new()))
                .with_stream_prober(Arc::new(MockStreamProber::new()))
                .with_video_analyzer(Arc::new(MockVideoAnalyzer::new()))
                .with_iso_archiver(Arc::new(MockIsoArchiver::new()))
                .with_notifier(Arc::new(RecordingNotifier::new()))
                .with_post_processor(Arc::new(RecordingPostProcessor::new()))
                .with_history_repo(Arc::new(InMemoryHistoryRepository::new()))
                .with_job_queue_repo(Arc::new(InMemoryJobQueueRepository::new()))
                .with_boxset_repo(Arc::new(InMemoryBoxSetRepository::new()))
                .with_disk_guard(Arc::new(FixedDiskSpaceGuard::new(500)))
                .with_dialog_service(Arc::new(MockFileDialogService::new()))
                .with_rosetta_registry(Arc::new(InMemoryRosettaRegistry::new()))
                .build(),
        );
        let runner = CliApplicationRunner::new(container);

        let mut args = Args::default();
        args.input = temp_dvd.to_string_lossy().to_string();
        args.out_dir = temp_out.to_string_lossy().to_string();
        args.search = Some("Firefly".to_string());
        args.select_index = Some(1);
        args.tv = true;
        args.season = 1;
        args.start_episode = 1;
        args.all_episodes = false;
        args.min_free_gb = 0;
        args.auto_boxset = true;

        runner.run(args).unwrap();
        assert_eq!(transcoder.calls().len(), 1);
    }
}
