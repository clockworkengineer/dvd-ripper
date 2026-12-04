//! External-consumer integration tests exercising the `dvd_ripper::prelude::*` public library API
//! strictly under `--no-default-features --features "core,test-utils"` (zero GUI, CLI, HTTP, or API deps).

use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;

use dvd_ripper::prelude::*;

#[test]
fn test_library_prelude_probe_with_rosetta_and_virtual_drive() {
    let entry = RosettaDiscEntry {
        fingerprint: "fp_matrix_1999".to_string(),
        canonical_title: "The Matrix".to_string(),
        release_year: Some(1999),
        imdb_id: Some("tt0133093".to_string()),
        tmdb_id: Some(603),
        is_tv_series: false,
        season: None,
        disc_number: None,
        main_feature_title: 2,
        episodes: vec![],
        forced_subtitle_tracks: vec![],
        notes: Some("Widescreen edition".to_string()),
    };

    let rosetta = Arc::new(InMemoryRosettaRegistry::new().with_entry(entry));
    let container = AppContainer::builder("ffmpeg")
        .with_fingerprint_repo(Arc::new(InMemoryFingerprintRepository::new()))
        .with_rosetta_registry(rosetta)
        .with_metadata_provider(Arc::new(MockMetadataProvider::new()))
        .build();

    let drive = VirtualOpticalDrive::new("D:\\")
        .with_label("THE_MATRIX")
        .with_fingerprint("fp_matrix_1999")
        .with_titles(vec![
            DvdTitleInfo {
                title_num: 1,
                duration_secs: 9000.0, // fake decoy longer than real feature
            },
            DvdTitleInfo {
                title_num: 2,
                duration_secs: 8160.0,
            },
        ]);

    let probe = container.probe_disc_use_case();
    let res = probe.execute(&drive).expect("probe should succeed");
    assert_eq!(res.primary_title_num, 2);
    assert_eq!(res.primary_duration_secs, Some(8160.0));
    assert_eq!(
        res.metadata.as_ref().map(|m| m.title.as_str()),
        Some("The Matrix")
    );
    assert_eq!(res.metadata.as_ref().and_then(|m| m.year), Some(1999));
}

#[test]
fn test_library_cancellation_token_and_fn_observer() {
    let tmp = TestTempDir::new("lib_api_single");
    let out_file = tmp.file("movie.mkv");

    let transcoder = Arc::new(MockTranscoder::with_sample_progress());
    let history = Arc::new(InMemoryHistoryRepository::new());
    let notifier = Arc::new(RecordingNotifier::new());
    let container = AppContainer::builder("ffmpeg")
        .with_transcoder(transcoder.clone())
        .with_history_repo(history.clone())
        .with_notifier(notifier.clone())
        .with_disk_guard(Arc::new(FixedDiskSpaceGuard::new(250)))
        .build();

    let request = RipSingleTitleRequest::builder("D:\\", 1, &out_file)
        .display_title("External Consumer Film")
        .min_free_gb(5)
        .build()
        .expect("valid request");

    let seen_progress = Arc::new(std::sync::Mutex::new(Vec::<f64>::new()));
    let seen_clone = Arc::clone(&seen_progress);
    let observer = FnProgressObserver::new(move |pct, _fps, _speed| {
        seen_clone.lock().unwrap().push(pct);
    });

    let token = CancellationToken::new();
    assert!(!token.is_cancelled());

    let uc = container.rip_single_title_use_case();
    uc.execute(&request, Some(&observer), Some(token.as_atomic().clone()))
        .expect("rip should succeed");
    assert!(!seen_progress.lock().unwrap().is_empty());
    assert_eq!(history.records().len(), 1);

    // Pre-cancelled token aborts immediately
    token.cancel();
    assert!(token.is_cancelled());
    let err = uc
        .execute(
            &request,
            Some(&NoopProgressObserver),
            Some(token.as_atomic().clone()),
        )
        .unwrap_err();
    assert!(DvdError::is_cancelled(&err, Some(token.as_atomic())));
}

#[test]
fn test_library_typed_domain_enums_and_dvd_source_parsing() {
    assert_eq!(VideoCodec::from_str("h265").unwrap(), VideoCodec::Hevc);
    assert_eq!(VideoCodec::Av1.to_string(), "av1");
    assert_eq!(
        RipEngine::from_str("makemkv-ffmpeg").unwrap(),
        RipEngine::MakeMkvFfmpeg
    );
    assert_eq!(HwAccel::from_str("nvenc").unwrap(), HwAccel::Nvenc);
    assert_eq!(
        AudioDownmix::from_str("dolbyprologic").unwrap(),
        AudioDownmix::DolbyProLogic
    );

    let iso = DvdSource::from_str("C:\\Archive\\MOVIE.ISO").unwrap();
    assert!(matches!(iso, DvdSource::IsoImage(_)));

    let dir = DvdSource::from_str("/mnt/dvd").unwrap();
    assert!(matches!(dir, DvdSource::Directory(_)));
}

#[test]
fn test_library_pipeline_error_policies() {
    struct FailStage;
    impl PostProcessor for FailStage {
        fn process(&self, _ctx: &PostProcessContext) -> anyhow::Result<()> {
            Err(anyhow::anyhow!("boom"))
        }
    }

    let ctx = PostProcessContext::new(
        Some(PathBuf::from("out.mkv")),
        "Film",
        PathBuf::from("D:\\"),
    );

    let mut fail_fast =
        PostProcessingPipeline::empty().with_error_policy(PipelineErrorPolicy::FailFast);
    fail_fast.add_processor(Box::new(FailStage));
    assert_eq!(fail_fast.stage_count(), 1);
    assert!(fail_fast.process(&ctx).is_err());

    let mut collect =
        PostProcessingPipeline::empty().with_error_policy(PipelineErrorPolicy::CollectErrors);
    collect.add_processor(Box::new(FailStage));
    collect.insert_before(0, Box::new(FailStage));
    let err = collect.process(&ctx).unwrap_err();
    assert!(err.to_string().contains("2 error(s)"));
}
