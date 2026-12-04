//! Headless multi-drive auto-rip daemon watcher loop for embedded appliances and home media servers.

use anyhow::Result;
use std::thread;
use std::time::Duration;

use crate::cli::Args;
use crate::domain::entities::disc::OpticalDiscFormat;
use crate::infrastructure::optical::{detect_dvd_drives, get_volume_label, normalize_dvd_path};

/// Single Responsibility (SRP/SOLID): Encapsulates optical drive state change polling.
pub struct DaemonDriveWatcher {
    /// Optical drive path or mount point string monitored by this watcher.
    pub drive_path_str: String,
    /// Volume label of the most recently processed disc, used to deduplicate poll cycles.
    pub last_processed_label: String,
}

impl DaemonDriveWatcher {
    /// Creates a new [`DaemonDriveWatcher`] targeting `drive_path_str`.
    pub fn new(drive_path_str: String) -> Self {
        Self {
            drive_path_str,
            last_processed_label: String::new(),
        }
    }

    /// Polls the optical drive using system volume-label detection and returns a newly inserted disc label, if any.
    pub fn poll_drive_state(&mut self) -> Option<String> {
        self.poll_drive_state_with_inspector(None)
    }

    /// Polls the optical drive with an optional injected [`DiscInspector`](crate::domain::ports::optical_drive::DiscInspector)
    /// and returns a newly inserted disc volume label when the media changes.
    pub fn poll_drive_state_with_inspector(
        &mut self,
        inspector: Option<&dyn crate::domain::ports::optical_drive::DiscInspector>,
    ) -> Option<String> {
        let dvd_path = normalize_dvd_path(&self.drive_path_str);
        if dvd_path.exists() {
            let label_opt = if let Some(ins) = inspector {
                ins.read_volume_label(&dvd_path)
            } else {
                get_volume_label(&dvd_path.to_string_lossy())
            };
            if let Some(label) = label_opt
                && !label.is_empty()
                && label != self.last_processed_label
            {
                self.last_processed_label = label.clone();
                return Some(label);
            }
        } else if !self.last_processed_label.is_empty() {
            self.last_processed_label.clear();
        }
        None
    }
}

/// Spawns a watcher loop for a single specified optical drive.
fn spawn_drive_watcher(
    drive_path_str: String,
    args: Args,
    poll_interval_secs: u64,
    container: std::sync::Arc<crate::AppContainer>,
) {
    thread::spawn(move || {
        let mut watcher = DaemonDriveWatcher::new(drive_path_str.clone());
        loop {
            if let Some(label) =
                watcher.poll_drive_state_with_inspector(Some(container.disc_inspector.as_ref()))
            {
                process_detected_disc(&drive_path_str, &label, &args, &container);
            }

            thread::sleep(Duration::from_secs(poll_interval_secs));
        }
    });
}

/// Processes a detected disc event for the specified optical drive.
pub fn process_detected_disc(
    drive_path_str: &str,
    label: &str,
    args: &Args,
    container: &crate::AppContainer,
) {
    let disc_path = normalize_dvd_path(drive_path_str);
    let disc_format = crate::infrastructure::optical::detect_optical_disc_format(&disc_path);
    println!(
        "[Daemon Drive '{}'] New {:?} Disc Detected: {}",
        drive_path_str, disc_format, label
    );
    crate::api::set_drive_disc_detected(drive_path_str, label);

    match disc_format {
        OpticalDiscFormat::BluRay => {
            let playlists = crate::infrastructure::optical::probe_bluray_playlists(&disc_path);
            if let Some(main_pl) = playlists.first() {
                println!(
                    "[Daemon Drive '{}'] Blu-ray Main Playlist {} ({:.1} MB, {:.0}s)",
                    drive_path_str,
                    main_pl.filename,
                    main_pl.total_stream_bytes as f64 / 1_048_576.0,
                    main_pl.estimated_duration_secs
                );
            }
        }
        OpticalDiscFormat::AudioCd => {
            let tracks = crate::infrastructure::optical::probe_audio_cd_tracks(
                &disc_path,
                "Unknown Artist",
                label,
            );
            println!(
                "[Daemon Drive '{}'] Audio CD detected with {} RedBook tracks.",
                drive_path_str,
                tracks.len()
            );
        }
        _ => {}
    }

    let _ = container.notifier.send(
        &crate::domain::ports::notification::NotificationEvent::DiscDetected {
            label,
            drive: drive_path_str,
        },
    );

    if args.auto_rip {
        println!(
            "[Daemon Drive '{}'] ⚡ Auto-Rip enabled. Identifying metadata for '{}'...",
            drive_path_str, label
        );
        let physical_drive =
            crate::infrastructure::optical::PhysicalOpticalDrive::new(drive_path_str, &args.ffmpeg);
        let probe_uc = container.probe_disc_use_case();
        let probe_res = probe_uc.execute(&physical_drive);

        let (matched_title, is_series, matched_year) = if let Ok(ref res) = probe_res
            && let Some(ref meta) = res.metadata
        {
            (Some(meta.title.clone()), meta.is_series, meta.year)
        } else {
            let cleaned = crate::infrastructure::optical::clean_volume_label(label);
            let query = crate::domain::naming::normalize_volume_label_title(&cleaned);
            let candidates = container
                .metadata_provider
                .search(&query)
                .unwrap_or_default();
            if let Some(cand) = candidates.first() {
                (
                    Some(cand.title.clone()),
                    cand.type_field.to_lowercase() == "series",
                    cand.year,
                )
            } else {
                (None, false, None)
            }
        };

        if let Some(title) = matched_title {
            println!(
                "[Daemon Drive '{}'] Auto-matched: '{}' ({:?}, Series: {})",
                drive_path_str, title, matched_year, is_series
            );
            crate::api::set_drive_selected_metadata(
                drive_path_str,
                &title,
                is_series,
                matched_year,
            );
            if let Err(e) = crate::api::execute_rip_for_drive(drive_path_str, Some(args.clone())) {
                eprintln!(
                    "[Daemon Drive '{}'] Auto-rip failed to start: {}",
                    drive_path_str, e
                );
            } else {
                println!(
                    "[Daemon Drive '{}'] ▶ Auto-rip started for '{}'",
                    drive_path_str, title
                );
            }
        } else {
            println!(
                "[Daemon Drive '{}'] No high-confidence match found for '{}'. Awaiting manual selection.",
                drive_path_str, label
            );
        }
    } else {
        println!(
            "[Daemon Drive '{}'] Disc inserted: '{}'. Awaiting movie search & selection to enable ripping.",
            drive_path_str, label
        );
    }
}

/// Launches the headless multi-drive appliance daemon loop polling optical drives for inserted DVDs.
pub fn run_daemon(args: Args, poll_interval_secs: u64) -> Result<()> {
    let container = std::sync::Arc::new(crate::AppContainer::build_from_args(&args));
    run_daemon_with_container(args, poll_interval_secs, container)
}

/// Resolves the optical drives to monitor based on CLI arguments and hardware detection.
pub fn resolve_daemon_drives(args: &Args) -> Vec<String> {
    let detected = detect_dvd_drives();
    if let Some(ref pool) = args.drive_pool {
        crate::infrastructure::optical::resolve_drive_pool_handles(Some(pool))
    } else if args.input == "auto" && !detected.is_empty() {
        detected
    } else {
        vec![args.input.clone()]
    }
}

/// Launches the daemon loop using the provided AppContainer.
pub fn run_daemon_with_container(
    args: Args,
    poll_interval_secs: u64,
    container: std::sync::Arc<crate::AppContainer>,
) -> Result<()> {
    println!("=== DVD Ripper Embedded Multi-Drive Appliance Daemon Mode ===");

    let drives_to_monitor = resolve_daemon_drives(&args);

    println!(
        "Initializing optical drive pool with {} drive(s): [{}]",
        drives_to_monitor.len(),
        drives_to_monitor.join(", ")
    );
    crate::api::init_drive_pool(&drives_to_monitor);

    let default_drive = drives_to_monitor
        .first()
        .cloned()
        .unwrap_or_else(|| "auto".to_string());

    let effective_api_key = args
        .api_key
        .clone()
        .or_else(|| std::env::var("DVD_RIPPER_API_KEY").ok())
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty());

    let bind_addr = args.api_bind.trim();
    let is_loopback = bind_addr.starts_with("127.0.0.1:")
        || bind_addr.starts_with("[::1]:")
        || bind_addr.starts_with("localhost:");

    if let Some(ref key) = effective_api_key {
        crate::api::set_api_key(key.clone());
    } else if !is_loopback && !args.allow_unauthenticated_lan {
        return Err(anyhow::anyhow!(
            "Refusing to bind REST API on non-loopback address '{}' without --api-key / DVD_RIPPER_API_KEY. \
             Set an API key or explicitly pass --allow-unauthenticated-lan.",
            bind_addr
        ));
    }

    crate::api::start_embedded_api_server_on(bind_addr, default_drive)?;

    println!(
        "Monitoring {} optical drive(s) [{}] every {} seconds...",
        drives_to_monitor.len(),
        drives_to_monitor.join(", "),
        poll_interval_secs
    );
    if args.auto_rip {
        println!(
            "🚀 Unattended Auto-Rip Mode: ACTIVE (automatic title identification, background ripping & tray auto-eject)"
        );
    } else {
        println!(
            "🔒 Controlled Selection Workflow: ACTIVE (disc insertion paused until movie selection via Web UI or CLI)"
        );
    }
    println!("Press Ctrl+C to stop.\n");

    for drive in drives_to_monitor {
        spawn_drive_watcher(drive, args.clone(), poll_interval_secs, container.clone());
    }

    // Keep main thread alive
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::MockDiscInspector;

    #[test]
    fn test_daemon_drive_watcher_nonexistent_drive() {
        let mut watcher = DaemonDriveWatcher::new("Z:\\NonExistent_Drive_12345".to_string());
        assert_eq!(watcher.drive_path_str, "Z:\\NonExistent_Drive_12345");
        assert_eq!(watcher.last_processed_label, "");

        let res = watcher.poll_drive_state();
        assert_eq!(res, None);
    }

    #[test]
    fn test_daemon_drive_watcher_with_inspector_and_deduplication() {
        let temp_dir = std::env::temp_dir();
        let path_str = temp_dir.to_string_lossy().to_string();
        let mut watcher = DaemonDriveWatcher::new(path_str);

        let inspector = MockDiscInspector::with_label("ALIENS_DISC");

        // First poll: detects new disc
        let res1 = watcher.poll_drive_state_with_inspector(Some(&inspector));
        assert_eq!(res1, Some("ALIENS_DISC".to_string()));
        assert_eq!(watcher.last_processed_label, "ALIENS_DISC");

        // Second poll with same disc: deduplicates and returns None
        let res2 = watcher.poll_drive_state_with_inspector(Some(&inspector));
        assert_eq!(res2, None);

        // Third poll with empty label: returns None
        let empty_inspector = MockDiscInspector::with_label("");
        let res3 = watcher.poll_drive_state_with_inspector(Some(&empty_inspector));
        assert_eq!(res3, None);

        // Fourth poll with new disc label: returns Some("MATRIX_DISC")
        let new_inspector = MockDiscInspector::with_label("MATRIX_DISC");
        let res4 = watcher.poll_drive_state_with_inspector(Some(&new_inspector));
        assert_eq!(res4, Some("MATRIX_DISC".to_string()));
        assert_eq!(watcher.last_processed_label, "MATRIX_DISC");

        // Nonexistent path clears last_processed_label
        let mut dead_watcher = DaemonDriveWatcher::new("Z:\\NonExistentDrive".to_string());
        dead_watcher.last_processed_label = "OLD_LABEL".to_string();
        let res5 = dead_watcher.poll_drive_state_with_inspector(Some(&inspector));
        assert_eq!(res5, None);
        assert_eq!(dead_watcher.last_processed_label, "");
    }

    #[test]
    fn test_daemon_resolve_drives() {
        let mut args1 = Args::default();
        args1.drive_pool = Some("D:,E:,F:".to_string());
        let drives1 = resolve_daemon_drives(&args1);
        assert_eq!(drives1, vec!["D:", "E:", "F:"]);

        let mut args2 = Args::default();
        args2.input = "X:".to_string();
        let drives2 = resolve_daemon_drives(&args2);
        assert_eq!(drives2, vec!["X:"]);
    }

    #[test]
    fn test_daemon_process_detected_disc_manual_and_auto() {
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
        use std::sync::Arc;

        let tmp = TestTempDir::new("daemon_detected_disc");
        let notifier = Arc::new(RecordingNotifier::new());
        let history = Arc::new(InMemoryHistoryRepository::new());
        let transcoder = Arc::new(MockTranscoder::new());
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
                    runtime_secs: Some(8220.0),
                    ..Default::default()
                }),
        );

        let container = Arc::new(
            crate::AppContainer::builder("ffmpeg")
                .with_transcoder(transcoder.clone())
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
                .with_iso_archiver(Arc::new(MockIsoArchiver::new()))
                .with_notifier(notifier.clone())
                .with_post_processor(Arc::new(RecordingPostProcessor::new()))
                .with_history_repo(history.clone())
                .with_job_queue_repo(Arc::new(InMemoryJobQueueRepository::new()))
                .with_boxset_repo(Arc::new(InMemoryBoxSetRepository::new()))
                .with_disk_guard(Arc::new(FixedDiskSpaceGuard::new(500)))
                .with_dialog_service(Arc::new(MockFileDialogService::new()))
                .with_rosetta_registry(Arc::new(InMemoryRosettaRegistry::new()))
                .build(),
        );

        // 1. Manual mode (no network / no rip triggered, records DiscDetected notification)
        let mut args_manual = Args::default();
        args_manual.out_dir = tmp.path().to_string_lossy().to_string();
        args_manual.auto_rip = false;
        process_detected_disc(
            "Z:\\fake_daemon_disc",
            "TEST_DISC_MANUAL",
            &args_manual,
            &container,
        );
        assert!(transcoder.calls().is_empty());
        assert_eq!(notifier.events().len(), 1);
        assert_eq!(notifier.events()[0].kind, "DiscDetected");

        // 2. Auto rip mode with mocked metadata (completely offline; matches "Aliens" via injected MetadataProvider)
        let mut args_auto = Args::default();
        args_auto.out_dir = tmp.path().to_string_lossy().to_string();
        args_auto.ffmpeg = "nonexistent_ffmpeg_daemon_test_xyz".to_string();
        args_auto.auto_rip = true;
        args_auto.min_free_gb = 0;
        process_detected_disc("Z:\\fake_daemon_disc", "Aliens", &args_auto, &container);
        assert_eq!(notifier.events().len(), 2);
        let status = crate::api::get_drive_status("Z:\\fake_daemon_disc")
            .expect("drive status should be recorded");
        assert_eq!(status.current_title, "Aliens");
        assert_eq!(status.year, Some(1986));
        let _ = history.records();
    }
}
