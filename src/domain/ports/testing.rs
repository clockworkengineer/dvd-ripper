//! Reusable, thread-safe in-memory test doubles for domain ports.
//!
//! Designed for deterministic unit and integration testing without filesystem I/O,
//! network sockets, or external FFmpeg subprocesses.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow};

use crate::domain::entities::disc::{
    Chapter, DiscCopyProtectionReport, DriveBenchmarkReport, DvdTitleInfo, TitleStreamDetails,
};
use crate::domain::entities::error::DvdError;
use crate::domain::entities::job::{BoxSetRecord, JobItem, RipRecord};
use crate::domain::entities::media::{FilmMetadata, SearchCandidate, TvEpisodeMetadata};
use crate::domain::ports::acoustic_supervisor::{AcousticSupervisor, DriveAcousticProfile};
use crate::domain::ports::benchmark::DriveBenchmarkService;
use crate::domain::ports::dialogs::FileDialogService;
use crate::domain::ports::iso_archiver::IsoArchiver;
use crate::domain::ports::media_probe::{StreamProber, ThumbnailExtractor, VideoAnalyzer};
use crate::domain::ports::metadata::{
    DiscFingerprintRepository, MetadataProvider, TvSeriesMetadataProvider,
};
use crate::domain::ports::optical_drive::{
    DiscInspector, DriveDetector, DriveIdentity, OpticalDrive, ProtectionInspector, TitleProber,
    TrayController, TrayOperator,
};
use crate::domain::ports::post_processor::{PostProcessContext, PostProcessor};
use crate::domain::ports::queue::BoxSetRepository;
use crate::domain::ports::rosetta::{RosettaDiscEntry, RosettaStoneRegistry};
use crate::domain::ports::transcoder::{TranscodeJob, Transcoder, VideoCodecResolver};
use crate::domain::ports::{
    DiskSpaceGuard, HistoryRepository, NotificationEvent, Notifier, ProgressObserver,
};
use crate::domain::sync::MutexExt;

/// Thread-safe, in-memory [`HistoryRepository`] test double.
///
/// # Examples
///
/// ```
/// use dvd_ripper::domain::entities::job::RipRecord;
/// use dvd_ripper::domain::ports::HistoryRepository;
/// use dvd_ripper::domain::ports::testing::InMemoryHistoryRepository;
///
/// let repo = InMemoryHistoryRepository::new();
/// repo.append_record(
///     &RipRecord::new("The Matrix", "Movie", "/out/The Matrix.mkv", "Success"),
///     None,
/// ).unwrap();
/// assert_eq!(repo.records().len(), 1);
/// ```
#[derive(Debug, Default)]
pub struct InMemoryHistoryRepository {
    records: Mutex<Vec<RipRecord>>,
}

impl InMemoryHistoryRepository {
    /// Creates an empty [`InMemoryHistoryRepository`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a snapshot of all recorded [`RipRecord`] entries.
    pub fn records(&self) -> Vec<RipRecord> {
        self.records.lock_recovered().clone()
    }
}

impl HistoryRepository for InMemoryHistoryRepository {
    fn load_history(&self, _custom_path: Option<&Path>) -> Vec<RipRecord> {
        self.records()
    }

    fn append_record(&self, record: &RipRecord, _custom_path: Option<&Path>) -> Result<()> {
        self.records.lock_recovered().insert(0, record.clone());
        Ok(())
    }

    fn clear_history(&self, _custom_path: Option<&Path>) -> Result<()> {
        self.records.lock_recovered().clear();
        Ok(())
    }
}

/// Owned representation of a recorded [`NotificationEvent`] for assertions in tests.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedNotification {
    /// Variant name of the dispatched notification event (for example, `"RipStarted"`).
    pub kind: String,
    /// Title or disc label carried by the recorded event.
    pub title: String,
    /// Secondary detail payload such as drive path, progress value, output path, or error message.
    pub detail: String,
}

/// Thread-safe [`Notifier`] test double that records all dispatched notification events in memory.
#[derive(Debug, Default)]
pub struct RecordingNotifier {
    events: Mutex<Vec<RecordedNotification>>,
}

impl RecordingNotifier {
    /// Creates a new [`RecordingNotifier`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a snapshot of all recorded notifications.
    pub fn events(&self) -> Vec<RecordedNotification> {
        self.events.lock_recovered().clone()
    }
}

impl Notifier for RecordingNotifier {
    fn send(&self, event: &NotificationEvent) -> Result<()> {
        let recorded = match event {
            NotificationEvent::RipStarted { title, drive } => RecordedNotification {
                kind: "RipStarted".to_string(),
                title: (*title).to_string(),
                detail: (*drive).to_string(),
            },
            NotificationEvent::RipProgress { title, percent } => RecordedNotification {
                kind: "RipProgress".to_string(),
                title: (*title).to_string(),
                detail: format!("{:.1}", percent),
            },
            NotificationEvent::RipSuccess {
                title, output_file, ..
            } => RecordedNotification {
                kind: "RipSuccess".to_string(),
                title: (*title).to_string(),
                detail: (*output_file).to_string(),
            },
            NotificationEvent::RipFailed {
                title,
                error_message,
            } => RecordedNotification {
                kind: "RipFailed".to_string(),
                title: (*title).to_string(),
                detail: (*error_message).to_string(),
            },
            NotificationEvent::RipCancelled { title } => RecordedNotification {
                kind: "RipCancelled".to_string(),
                title: (*title).to_string(),
                detail: String::new(),
            },
            NotificationEvent::DiscDetected { label, drive } => RecordedNotification {
                kind: "DiscDetected".to_string(),
                title: (*label).to_string(),
                detail: (*drive).to_string(),
            },
        };
        self.events.lock_recovered().push(recorded);
        Ok(())
    }
}

/// Configurable [`DiskSpaceGuard`] test double that simulates a fixed amount of available free space in GB.
#[derive(Debug, Clone, Copy)]
pub struct FixedDiskSpaceGuard {
    /// Simulated free storage capacity in gigabytes.
    pub available_gb: u64,
}

impl FixedDiskSpaceGuard {
    /// Creates a [`FixedDiskSpaceGuard`] reporting `available_gb` of free disk capacity.
    pub fn new(available_gb: u64) -> Self {
        Self { available_gb }
    }
}

impl Default for FixedDiskSpaceGuard {
    fn default() -> Self {
        Self { available_gb: 500 }
    }
}

impl DiskSpaceGuard for FixedDiskSpaceGuard {
    fn check_free_space(&self, path: &Path, min_free_gb: u64) -> Result<()> {
        if self.available_gb < min_free_gb {
            return Err(DvdError::InsufficientDiskSpace {
                available_gb: self.available_gb as f64,
                required_gb: min_free_gb,
                path: path.to_string_lossy().to_string(),
            }
            .into());
        }
        Ok(())
    }
}

/// Thread-safe [`ProgressObserver`] test double that records progress percentages and log lines.
#[derive(Debug, Default)]
pub struct RecordingProgressObserver {
    progress_updates: Mutex<Vec<(f64, String, String)>>,
    logs: Mutex<Vec<String>>,
}

impl RecordingProgressObserver {
    /// Creates an empty [`RecordingProgressObserver`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns all `(percent, fps, speed)` progress snapshots recorded so far.
    pub fn progress_updates(&self) -> Vec<(f64, String, String)> {
        self.progress_updates.lock_recovered().clone()
    }

    /// Returns all log lines recorded so far.
    pub fn logs(&self) -> Vec<String> {
        self.logs.lock_recovered().clone()
    }
}

impl ProgressObserver for RecordingProgressObserver {
    fn on_progress(&self, percent: f64, fps: &str, speed: &str) {
        self.progress_updates
            .lock_recovered()
            .push((percent, fps.to_string(), speed.to_string()));
    }

    fn on_log(&self, line: &str) {
        self.logs.lock_recovered().push(line.to_string());
    }
}

/// Thread-safe, in-memory [`crate::domain::ports::JobQueueRepository`] test double for isolated concurrent testing.
#[derive(Debug, Default)]
pub struct InMemoryJobQueueRepository {
    jobs: Mutex<Vec<JobItem>>,
}

impl InMemoryJobQueueRepository {
    /// Creates an empty [`InMemoryJobQueueRepository`].
    pub fn new() -> Self {
        Self::default()
    }
}

impl crate::domain::ports::JobQueueRepository for InMemoryJobQueueRepository {
    fn name(&self) -> &str {
        "InMemoryJobQueueRepository"
    }

    fn add_job(&self, title: &str, media_type: &str, drive: &str) -> String {
        self.add_job_with_details(title, media_type, drive, None, None, None)
    }

    fn add_job_with_details(
        &self,
        title: &str,
        media_type: &str,
        drive: &str,
        title_number: Option<u32>,
        season: Option<u32>,
        episode: Option<u32>,
    ) -> String {
        let mut jobs = self.jobs.lock_recovered();
        let id = format!("job_{}", jobs.len() + 1);
        jobs.push(JobItem {
            id: id.clone(),
            title: title.to_string(),
            media_type: media_type.to_string(),
            drive: drive.to_string(),
            status: "Queued".to_string(),
            timestamp: crate::domain::time::now_utc_timestamp_str(),
            spool_path: None,
            output_path: None,
            progress: 0.0,
            priority: 1,
            title_number,
            season,
            episode,
        });
        id
    }

    fn list_jobs(&self) -> Vec<JobItem> {
        self.jobs.lock_recovered().clone()
    }

    fn remove_job(&self, id: &str) -> bool {
        let mut jobs = self.jobs.lock_recovered();
        if let Some(pos) = jobs.iter().position(|j| j.id == id) {
            jobs.remove(pos);
            true
        } else {
            false
        }
    }

    fn next_ready_job(&self) -> Option<JobItem> {
        let jobs = self.jobs.lock_recovered();
        jobs.iter()
            .find(|j| j.status != "Done" && j.status != "Failed")
            .cloned()
    }

    fn update_job_status(&self, id: &str, status: &str, progress: f64) -> bool {
        let mut jobs = self.jobs.lock_recovered();
        if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
            job.status = status.to_string();
            job.progress = progress;
            true
        } else {
            false
        }
    }

    fn move_job_up(&self, id: &str) -> bool {
        let mut jobs = self.jobs.lock_recovered();
        if let Some(idx) = jobs.iter().position(|j| j.id == id)
            && idx > 0
        {
            jobs.swap(idx, idx - 1);
            true
        } else {
            false
        }
    }

    fn move_job_down(&self, id: &str) -> bool {
        let mut jobs = self.jobs.lock_recovered();
        if let Some(idx) = jobs.iter().position(|j| j.id == id)
            && idx + 1 < jobs.len()
        {
            jobs.swap(idx, idx + 1);
            true
        } else {
            false
        }
    }

    fn clear_queue(&self) {
        self.jobs.lock_recovered().clear();
    }
}

/// Fully programmable in-memory [`OpticalDrive`] test double.
///
/// Simulates optical discs, title listings, copy protection profiles, and tray operations
/// without requiring physical hardware or subprocesses.
#[derive(Debug, Clone)]
pub struct VirtualOpticalDrive {
    /// Simulated optical drive device or mount path.
    pub path: PathBuf,
    /// Simulated DVD titles returned by [`TitleProber::probe_titles`].
    pub titles: Vec<DvdTitleInfo>,
    /// Optional simulated disc volume label.
    pub volume_label: Option<String>,
    /// Simulated structural disc fingerprint string.
    pub fingerprint: String,
    /// Simulated copy-protection diagnostic report.
    pub protection: DiscCopyProtectionReport,
    /// Shared counter tracking how many times [`TrayOperator::eject`] was invoked.
    pub eject_count: Arc<AtomicUsize>,
    /// Shared counter tracking how many times [`TitleProber::probe_titles`] was invoked.
    pub probe_count: Arc<AtomicUsize>,
}

impl Default for VirtualOpticalDrive {
    fn default() -> Self {
        Self::new("D:\\")
    }
}

impl VirtualOpticalDrive {
    /// Creates a new [`VirtualOpticalDrive`] at the specified path.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            titles: Vec::new(),
            volume_label: None,
            fingerprint: "virt_disc_fp_001".to_string(),
            protection: DiscCopyProtectionReport::default(),
            eject_count: Arc::new(AtomicUsize::new(0)),
            probe_count: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Sets the simulated DVD titles.
    pub fn with_titles(mut self, titles: Vec<DvdTitleInfo>) -> Self {
        self.titles = titles;
        self
    }

    /// Sets the volume label.
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.volume_label = Some(label.into());
        self
    }

    /// Sets the disc fingerprint.
    pub fn with_fingerprint(mut self, fp: impl Into<String>) -> Self {
        self.fingerprint = fp.into();
        self
    }

    /// Sets the copy protection report.
    pub fn with_protection(mut self, report: DiscCopyProtectionReport) -> Self {
        self.protection = report;
        self
    }

    /// Returns the number of times `eject()` was invoked.
    pub fn eject_count(&self) -> usize {
        self.eject_count.load(Ordering::SeqCst)
    }

    /// Returns the number of times `probe_titles()` was invoked.
    pub fn probe_count(&self) -> usize {
        self.probe_count.load(Ordering::SeqCst)
    }
}

impl DriveIdentity for VirtualOpticalDrive {
    fn get_path(&self) -> &Path {
        &self.path
    }

    fn read_volume_label(&self) -> Option<String> {
        self.volume_label.clone()
    }

    fn compute_fingerprint(&self) -> String {
        self.fingerprint.clone()
    }
}

impl TitleProber for VirtualOpticalDrive {
    fn probe_titles(&self) -> Vec<DvdTitleInfo> {
        self.probe_count.fetch_add(1, Ordering::SeqCst);
        self.titles.clone()
    }
}

impl ProtectionInspector for VirtualOpticalDrive {
    fn inspect_protection(&self) -> DiscCopyProtectionReport {
        self.protection.clone()
    }
}

impl TrayOperator for VirtualOpticalDrive {
    fn eject(&self) -> Result<()> {
        self.eject_count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

impl OpticalDrive for VirtualOpticalDrive {}

static TEMP_DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// RAII temporary directory helper that automatically cleans up on drop.
///
/// Uses both the process ID and an atomic sequence counter to avoid collisions
/// when tests execute concurrently.
#[derive(Debug)]
pub struct TestTempDir(pub PathBuf);

impl TestTempDir {
    /// Creates a fresh temporary directory under [`std::env::temp_dir()`].
    pub fn new(prefix: &str) -> Self {
        let seq = TEMP_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "dvd_ripper_test_{}_{}_{}",
            prefix,
            std::process::id(),
            seq
        ));
        let _ = fs::remove_dir_all(&path);
        let _ = fs::create_dir_all(&path);
        Self(path)
    }

    /// Returns the filesystem path of the temporary directory.
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Returns a path to a child file or subdirectory inside this temporary directory.
    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl AsRef<Path> for TestTempDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Thread-safe [`TrayController`] test double recording eject, close, and spindown calls.
#[derive(Debug, Default)]
pub struct MockTrayController {
    ejected_drives: Mutex<Vec<PathBuf>>,
    closed_drives: Mutex<Vec<PathBuf>>,
    spindown_drives: Mutex<Vec<PathBuf>>,
}

impl MockTrayController {
    /// Creates an empty [`MockTrayController`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns all drive paths passed to [`TrayController::eject_tray`].
    pub fn ejected_drives(&self) -> Vec<PathBuf> {
        self.ejected_drives.lock_recovered().clone()
    }

    /// Returns all drive paths passed to [`TrayController::close_tray`].
    pub fn closed_drives(&self) -> Vec<PathBuf> {
        self.closed_drives.lock_recovered().clone()
    }

    /// Returns all drive paths passed to [`TrayController::spindown`].
    pub fn spindown_drives(&self) -> Vec<PathBuf> {
        self.spindown_drives.lock_recovered().clone()
    }

    /// Returns `true` if `eject_tray` was invoked at least once.
    pub fn was_ejected(&self) -> bool {
        !self.ejected_drives().is_empty()
    }

    /// Returns `true` if `close_tray` was invoked at least once.
    pub fn was_closed(&self) -> bool {
        !self.closed_drives().is_empty()
    }

    /// Returns `true` if `spindown` was invoked at least once.
    pub fn was_spundown(&self) -> bool {
        !self.spindown_drives().is_empty()
    }
}

impl TrayController for MockTrayController {
    fn eject_tray(&self, drive_path: &Path) -> Result<()> {
        self.ejected_drives
            .lock_recovered()
            .push(drive_path.to_path_buf());
        Ok(())
    }

    fn close_tray(&self, drive_path: &Path) -> Result<()> {
        self.closed_drives
            .lock_recovered()
            .push(drive_path.to_path_buf());
        Ok(())
    }

    fn spindown(&self, drive_path: &Path) -> Result<()> {
        self.spindown_drives
            .lock_recovered()
            .push(drive_path.to_path_buf());
        Ok(())
    }
}

/// Thread-safe, configurable [`Transcoder`] test double with cooperative cancellation support.
#[derive(Debug, Default)]
pub struct MockTranscoder {
    calls: Mutex<Vec<String>>,
    /// When `true`, every [`Transcoder::transcode`] invocation returns an error.
    pub should_fail: bool,
    /// Optional custom error message returned when `should_fail` is `true`.
    pub custom_error: Option<String>,
    /// When `true`, emits synthetic progress and log callbacks to the observer during transcoding.
    pub emit_sample_progress: bool,
}

impl MockTranscoder {
    /// Creates a succeeding [`MockTranscoder`] that honors `cancel_flag`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a [`MockTranscoder`] configured to emit synthetic progress/log updates.
    pub fn with_sample_progress() -> Self {
        Self {
            emit_sample_progress: true,
            ..Self::default()
        }
    }

    /// Creates a [`MockTranscoder`] configured to fail on every transcode call.
    pub fn failing() -> Self {
        Self {
            should_fail: true,
            ..Self::default()
        }
    }

    /// Creates a [`MockTranscoder`] configured to fail with a custom error message.
    pub fn failing_with(msg: impl Into<String>) -> Self {
        Self {
            should_fail: true,
            custom_error: Some(msg.into()),
            ..Self::default()
        }
    }

    /// Creates a [`MockTranscoder`] simulating a user cancellation error.
    pub fn cancelled() -> Self {
        Self::failing_with("operation cancelled by user")
    }

    /// Returns the recorded `display_title` of each transcode invocation.
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock_recovered().clone()
    }
}

impl Transcoder for MockTranscoder {
    fn transcode(
        &self,
        job: &TranscodeJob,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        self.calls
            .lock_recovered()
            .push(job.display_title.to_string());
        if self.emit_sample_progress
            && let Some(obs) = observer
        {
            obs.on_progress(50.0, "60", "2.0x");
            obs.on_log("Mock transcode step");
            obs.on_progress(100.0, "60", "2.0x");
        }
        if let Some(flag) = cancel_flag
            && flag.load(Ordering::SeqCst)
        {
            return Err(anyhow!("Operation cancelled"));
        }
        if self.should_fail {
            let msg = self
                .custom_error
                .as_deref()
                .unwrap_or("Mock transcode simulated failure");
            Err(anyhow!("{}", msg))
        } else {
            Ok(())
        }
    }
}

/// Configurable [`MetadataProvider`] test double.
#[derive(Debug, Default, Clone)]
pub struct MockMetadataProvider {
    /// Canned search candidates returned by [`MetadataProvider::search`].
    pub candidates: Vec<SearchCandidate>,
    /// Canned detailed metadata returned by detail lookup methods.
    pub details: Option<FilmMetadata>,
}

impl MockMetadataProvider {
    /// Creates an empty [`MockMetadataProvider`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the search candidates returned by `search()`.
    pub fn with_candidates(mut self, candidates: Vec<SearchCandidate>) -> Self {
        self.candidates = candidates;
        self
    }

    /// Sets the film metadata returned by `get_details_by_id()` and `get_details_by_title_and_year()`.
    pub fn with_details(mut self, details: FilmMetadata) -> Self {
        self.details = Some(details);
        self
    }
}

impl MetadataProvider for MockMetadataProvider {
    fn search(&self, _query: &str) -> Result<Vec<SearchCandidate>> {
        Ok(self.candidates.clone())
    }

    fn get_details_by_id(&self, _id: &str) -> Result<Option<FilmMetadata>> {
        Ok(self.details.clone())
    }

    fn get_details_by_title_and_year(
        &self,
        _title: &str,
        _year: Option<u32>,
    ) -> Result<Option<FilmMetadata>> {
        Ok(self.details.clone())
    }
}

/// Configurable [`TvSeriesMetadataProvider`] test double.
#[derive(Debug, Default, Clone)]
pub struct MockTvSeriesMetadataProvider {
    /// Canned episode metadata list returned by [`TvSeriesMetadataProvider::fetch_episodes`].
    pub episodes: Vec<TvEpisodeMetadata>,
}

impl MockTvSeriesMetadataProvider {
    /// Creates a [`MockTvSeriesMetadataProvider`] populated with the given episode catalog.
    pub fn new(episodes: Vec<TvEpisodeMetadata>) -> Self {
        Self { episodes }
    }
}

impl TvSeriesMetadataProvider for MockTvSeriesMetadataProvider {
    fn fetch_episodes(&self, _series_name: &str) -> Result<Vec<TvEpisodeMetadata>> {
        Ok(self.episodes.clone())
    }
}

/// Convenience alias for [`MockTvSeriesMetadataProvider`].
pub type MockTvMetadataProvider = MockTvSeriesMetadataProvider;

/// Thread-safe [`IsoArchiver`] test double recording archival calls.
#[derive(Debug)]
pub struct MockIsoArchiver {
    calls: Mutex<Vec<(PathBuf, PathBuf, Option<String>)>>,
    /// Simulated byte count returned by [`IsoArchiver::dump_disc_to_iso`].
    pub reported_bytes: u64,
}

impl Default for MockIsoArchiver {
    fn default() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
            reported_bytes: 4_700_000_000,
        }
    }
}

impl MockIsoArchiver {
    /// Creates a [`MockIsoArchiver`] reporting a standard 4.7 GB DVD-5 image size.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns all `(source_dvd, output_path, volume_label)` tuples recorded so far.
    pub fn calls(&self) -> Vec<(PathBuf, PathBuf, Option<String>)> {
        self.calls.lock_recovered().clone()
    }
}

impl IsoArchiver for MockIsoArchiver {
    fn dump_disc_to_iso(
        &self,
        source_dvd: &Path,
        output_path: &Path,
        volume_label: Option<&str>,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<u64> {
        self.calls.lock_recovered().push((
            source_dvd.to_path_buf(),
            output_path.to_path_buf(),
            volume_label.map(str::to_string),
        ));
        if let Some(flag) = cancel_flag
            && flag.load(Ordering::SeqCst)
        {
            return Err(DvdError::Cancelled.into());
        }
        if let Some(obs) = observer {
            obs.on_progress(100.0, "0", "10.0 MB/s");
        }
        Ok(self.reported_bytes)
    }
}

/// Configurable [`StreamProber`] test double.
#[derive(Debug, Default, Clone)]
pub struct MockStreamProber {
    /// Canned DVD titles returned by [`StreamProber::probe_titles`].
    pub titles: Vec<DvdTitleInfo>,
    /// Canned chapters returned by [`StreamProber::probe_stream_details`].
    pub chapters: Vec<Chapter>,
}

impl MockStreamProber {
    /// Creates an empty [`MockStreamProber`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the titles returned by `probe_titles()`.
    pub fn with_titles(mut self, titles: Vec<DvdTitleInfo>) -> Self {
        self.titles = titles;
        self
    }

    /// Sets the chapter list returned by `probe_stream_details()`.
    pub fn with_chapters(mut self, chapters: Vec<Chapter>) -> Self {
        self.chapters = chapters;
        self
    }
}

impl StreamProber for MockStreamProber {
    fn probe_titles(&self, _dvd_path: &Path) -> Vec<DvdTitleInfo> {
        self.titles.clone()
    }

    fn probe_stream_details(&self, _dvd_path: &Path, title_num: u32) -> TitleStreamDetails {
        TitleStreamDetails {
            title_num,
            duration_secs: self.chapters.iter().map(|c| c.duration_secs()).sum(),
            chapters: self.chapters.clone(),
            ..Default::default()
        }
    }
}

/// Mock [`OcrProcessor`](crate::domain::ports::ocr::OcrProcessor) for offline unit tests.
#[derive(Debug, Clone, Default)]
pub struct MockOcrProcessor {
    /// Canned UTF-8 text returned by `recognize_text`.
    pub simulated_text: String,
}

impl MockOcrProcessor {
    /// Creates a [`MockOcrProcessor`] that returns `text` for every OCR request.
    pub fn new(text: &str) -> Self {
        Self {
            simulated_text: text.to_string(),
        }
    }
}

impl crate::domain::ports::ocr::OcrProcessor for MockOcrProcessor {
    fn is_available(&self) -> bool {
        true
    }

    fn recognize_text(&self, _image_path: &Path, _lang: &str) -> Result<String> {
        Ok(self.simulated_text.clone())
    }
}

/// Thread-safe, in-memory [`DiscFingerprintRepository`] test double.
#[derive(Debug, Default)]
pub struct InMemoryFingerprintRepository {
    entries: Mutex<HashMap<String, FilmMetadata>>,
}

impl InMemoryFingerprintRepository {
    /// Creates an empty [`InMemoryFingerprintRepository`].
    pub fn new() -> Self {
        Self::default()
    }
}

impl DiscFingerprintRepository for InMemoryFingerprintRepository {
    fn lookup_fingerprint(&self, hash: &str) -> Option<FilmMetadata> {
        self.entries.lock_recovered().get(hash).cloned()
    }

    fn save_fingerprint(&self, hash: &str, metadata: &FilmMetadata) -> Result<()> {
        self.entries
            .lock_recovered()
            .insert(hash.to_string(), metadata.clone());
        Ok(())
    }
}

/// Thread-safe, in-memory [`BoxSetRepository`] test double.
#[derive(Debug, Default)]
pub struct InMemoryBoxSetRepository {
    episodes: Mutex<HashMap<(String, u32), u32>>,
}

impl InMemoryBoxSetRepository {
    /// Creates an empty [`InMemoryBoxSetRepository`].
    pub fn new() -> Self {
        Self::default()
    }
}

impl BoxSetRepository for InMemoryBoxSetRepository {
    fn get_next_episode(&self, show_name: &str, season: u32) -> u32 {
        *self
            .episodes
            .lock_recovered()
            .get(&(show_name.to_lowercase(), season))
            .unwrap_or(&0)
            + 1
    }

    fn record_episodes_ripped(&self, show_name: &str, season: u32, count: u32) -> u32 {
        let mut guard = self.episodes.lock_recovered();
        let entry = guard.entry((show_name.to_lowercase(), season)).or_insert(0);
        *entry += count;
        *entry
    }

    fn reset_tracker(&self, show_name: &str, season: u32) -> bool {
        self.episodes
            .lock_recovered()
            .remove(&(show_name.to_lowercase(), season))
            .is_some()
    }

    fn list_boxsets(&self) -> Vec<BoxSetRecord> {
        self.episodes
            .lock_recovered()
            .iter()
            .map(|((show_name, season), &last_episode)| BoxSetRecord {
                show_name: show_name.clone(),
                season: *season,
                last_episode,
                total_discs_ripped: 1,
                updated_at: String::new(),
            })
            .collect()
    }
}

/// Thread-safe [`PostProcessor`] test double that records invoked titles.
#[derive(Debug, Default)]
pub struct RecordingPostProcessor {
    titles: Mutex<Vec<String>>,
}

impl RecordingPostProcessor {
    /// Creates a new [`RecordingPostProcessor`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` if [`PostProcessor::process`] was invoked at least once.
    pub fn was_called(&self) -> bool {
        !self.titles.lock_recovered().is_empty()
    }

    /// Returns a snapshot of all titles passed to [`PostProcessor::process`].
    pub fn recorded_titles(&self) -> Vec<String> {
        self.titles.lock_recovered().clone()
    }
}

impl PostProcessor for RecordingPostProcessor {
    fn process(&self, ctx: &PostProcessContext) -> Result<()> {
        self.titles.lock_recovered().push(ctx.title.clone());
        Ok(())
    }
}

/// Configurable [`DiscInspector`] test double for offline daemon and drive inspection tests.
#[derive(Debug, Clone, Default)]
pub struct MockDiscInspector {
    /// Optional simulated disc volume label returned by [`DiscInspector::read_volume_label`].
    pub label: Option<String>,
    /// Simulated structural fingerprint returned by [`DiscInspector::compute_fingerprint`].
    pub fingerprint: String,
    /// Simulated copy-protection report returned by [`DiscInspector::inspect_protection`].
    pub protection: DiscCopyProtectionReport,
}

impl MockDiscInspector {
    /// Creates a [`MockDiscInspector`] pre-configured with the specified volume label and default fingerprint.
    pub fn with_label(label: impl Into<String>) -> Self {
        Self {
            label: Some(label.into()),
            fingerprint: "mock_fp".to_string(),
            protection: DiscCopyProtectionReport::default(),
        }
    }
}

impl DiscInspector for MockDiscInspector {
    fn read_volume_label(&self, _drive_path: &Path) -> Option<String> {
        self.label.clone()
    }

    fn compute_fingerprint(&self, _drive_path: &Path) -> String {
        self.fingerprint.clone()
    }

    fn inspect_protection(&self, _drive_path: &Path) -> DiscCopyProtectionReport {
        self.protection.clone()
    }
}

/// Configurable [`DriveDetector`] test double returning a deterministic list of drive paths.
#[derive(Debug, Clone, Default)]
pub struct MockDriveDetector {
    /// Simulated optical drive paths returned by `detect_available_drives`.
    pub drives: Vec<PathBuf>,
}

impl MockDriveDetector {
    /// Creates a [`MockDriveDetector`] reporting the given optical drive paths.
    #[must_use]
    pub fn new(drives: Vec<PathBuf>) -> Self {
        Self { drives }
    }
}

impl DriveDetector for MockDriveDetector {
    fn detect_available_drives(&self) -> Vec<PathBuf> {
        self.drives.clone()
    }

    fn auto_detect_primary(&self) -> Option<PathBuf> {
        self.drives.first().cloned()
    }
}

/// Thread-safe [`AcousticSupervisor`] test double recording applied profiles and thermal pauses.
#[derive(Debug, Default)]
pub struct MockAcousticSupervisor {
    applied: Mutex<Vec<(PathBuf, DriveAcousticProfile)>>,
    pause_ms: u64,
}

impl MockAcousticSupervisor {
    /// Creates a new [`MockAcousticSupervisor`] with zero simulated thermal sleep.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Configures the simulated millisecond value returned by `handle_read_error_thermal_rest`.
    #[must_use]
    pub fn with_pause_ms(mut self, pause_ms: u64) -> Self {
        self.pause_ms = pause_ms;
        self
    }

    /// Returns all `(drive_path, profile)` calls recorded so far.
    #[must_use]
    pub fn applied_profiles(&self) -> Vec<(PathBuf, DriveAcousticProfile)> {
        self.applied.lock_recovered().clone()
    }
}

impl AcousticSupervisor for MockAcousticSupervisor {
    fn apply_profile(&self, drive_path: &Path, profile: DriveAcousticProfile) -> Result<()> {
        self.applied
            .lock_recovered()
            .push((drive_path.to_path_buf(), profile));
        Ok(())
    }

    fn handle_read_error_thermal_rest(&self, consecutive_errors: u32) -> u64 {
        if consecutive_errors >= 20 {
            self.pause_ms
        } else {
            0
        }
    }
}

/// Configurable [`DriveBenchmarkService`] test double returning a canned [`DriveBenchmarkReport`].
#[derive(Debug, Clone)]
pub struct MockDriveBenchmarkService {
    /// Report returned by [`DriveBenchmarkService::benchmark`].
    pub report: DriveBenchmarkReport,
    /// Optional error message to return instead of `report`.
    pub error_message: Option<String>,
}

impl Default for MockDriveBenchmarkService {
    fn default() -> Self {
        Self {
            report: DriveBenchmarkReport {
                drive_path: "D:\\".to_string(),
                test_duration_secs: 10,
                read_bytes: 52_428_800,
                read_speed_mbps: 5.24,
                demux_speed_mbps: 5.50,
                fps: "250.0".to_string(),
                rating_summary: "Mock High Speed (4x-8x)".to_string(),
            },
            error_message: None,
        }
    }
}

impl MockDriveBenchmarkService {
    /// Creates a [`MockDriveBenchmarkService`] with a default high-speed report.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Overrides the returned [`DriveBenchmarkReport`].
    #[must_use]
    pub fn with_report(mut self, report: DriveBenchmarkReport) -> Self {
        self.report = report;
        self
    }

    /// Configures the mock to fail with `message`.
    #[must_use]
    pub fn failing_with(message: impl Into<String>) -> Self {
        Self {
            error_message: Some(message.into()),
            ..Self::default()
        }
    }
}

impl DriveBenchmarkService for MockDriveBenchmarkService {
    fn benchmark(&self, _drive_path: &Path, _duration_secs: u64) -> Result<DriveBenchmarkReport> {
        if let Some(ref err) = self.error_message {
            return Err(anyhow!("{}", err));
        }
        Ok(self.report.clone())
    }
}

/// Thread-safe [`ThumbnailExtractor`] test double recording extraction calls without spawning FFmpeg.
#[derive(Debug, Default)]
pub struct MockThumbnailExtractor {
    calls: Mutex<Vec<(PathBuf, u32, PathBuf)>>,
    payload: Option<Vec<u8>>,
}

impl MockThumbnailExtractor {
    /// Creates a new [`MockThumbnailExtractor`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Optional synthetic bytes to write to `output_path` when `extract_thumbnail` is called.
    #[must_use]
    pub fn with_payload(mut self, bytes: Vec<u8>) -> Self {
        self.payload = Some(bytes);
        self
    }

    /// Returns all recorded `(dvd_path, title_num, output_path)` invocations.
    #[must_use]
    pub fn calls(&self) -> Vec<(PathBuf, u32, PathBuf)> {
        self.calls.lock_recovered().clone()
    }
}

impl ThumbnailExtractor for MockThumbnailExtractor {
    fn extract_thumbnail(
        &self,
        dvd_path: &Path,
        title_num: u32,
        _timestamp_secs: f64,
        output_path: &Path,
    ) -> Result<PathBuf> {
        self.calls.lock_recovered().push((
            dvd_path.to_path_buf(),
            title_num,
            output_path.to_path_buf(),
        ));
        if let Some(ref bytes) = self.payload {
            fs::write(output_path, bytes)?;
        }
        Ok(output_path.to_path_buf())
    }
}

/// Configurable [`VideoAnalyzer`] test double returning deterministic CRF, crop, and subtitle results.
#[derive(Debug, Clone)]
pub struct MockVideoAnalyzer {
    /// `(crf, mean_ssim)` tuple returned by `predict_optimal_crf`.
    pub crf_result: (u8, f64),
    /// Crop string returned by `detect_auto_crop`.
    pub crop_result: Option<String>,
    /// Forced subtitle stream index returned by `detect_forced_subtitle`.
    pub forced_subtitle: Option<u32>,
}

impl Default for MockVideoAnalyzer {
    fn default() -> Self {
        Self {
            crf_result: (20, 0.985),
            crop_result: None,
            forced_subtitle: None,
        }
    }
}

impl MockVideoAnalyzer {
    /// Creates a new [`MockVideoAnalyzer`] with sensible defaults.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Configures the crop dimensions returned by `detect_auto_crop`.
    #[must_use]
    pub fn with_crop(mut self, crop: impl Into<String>) -> Self {
        self.crop_result = Some(crop.into());
        self
    }
}

impl VideoAnalyzer for MockVideoAnalyzer {
    fn predict_optimal_crf(
        &self,
        _dvd_path: &Path,
        _title_num: u32,
        _codec: &str,
        _target_ssim: f64,
    ) -> (u8, f64) {
        self.crf_result
    }

    fn detect_auto_crop(&self, _dvd_path: &Path, _title_num: u32) -> Option<String> {
        self.crop_result.clone()
    }

    fn detect_forced_subtitle(
        &self,
        _dvd_path: &Path,
        _title_num: u32,
        _preferred_lang: &str,
    ) -> Option<u32> {
        self.forced_subtitle
    }
}

/// Headless [`FileDialogService`] test double recording opened paths and returning preset selections.
#[derive(Debug, Default)]
pub struct MockFileDialogService {
    /// Folder path returned by `pick_folder`.
    pub selected_folder: Option<PathBuf>,
    /// File path returned by `pick_file`.
    pub selected_file: Option<PathBuf>,
    opened_paths: Mutex<Vec<PathBuf>>,
}

impl MockFileDialogService {
    /// Creates an empty [`MockFileDialogService`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns all directory/file paths passed to `open_in_explorer` or `open_file`.
    #[must_use]
    pub fn opened_paths(&self) -> Vec<PathBuf> {
        self.opened_paths.lock_recovered().clone()
    }
}

impl FileDialogService for MockFileDialogService {
    fn pick_folder(&self, _starting_dir: Option<&Path>, _title: &str) -> Option<PathBuf> {
        self.selected_folder.clone()
    }

    fn pick_file(
        &self,
        _starting_dir: Option<&Path>,
        _title: &str,
        _filter_name: Option<&str>,
        _extensions: Option<&[&str]>,
    ) -> Option<PathBuf> {
        self.selected_file.clone()
    }

    fn open_in_explorer(&self, directory: &Path) {
        self.opened_paths
            .lock_recovered()
            .push(directory.to_path_buf());
    }

    fn open_file(&self, path: &Path) {
        self.opened_paths.lock_recovered().push(path.to_path_buf());
    }
}

/// Thread-safe, in-memory [`RosettaStoneRegistry`] test double with zero filesystem I/O.
#[derive(Debug, Default)]
pub struct InMemoryRosettaRegistry {
    entries: Mutex<HashMap<String, RosettaDiscEntry>>,
}

impl InMemoryRosettaRegistry {
    /// Creates an empty [`InMemoryRosettaRegistry`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Pre-populates the registry with a [`RosettaDiscEntry`] in builder style.
    #[must_use]
    pub fn with_entry(self, entry: RosettaDiscEntry) -> Self {
        let _ = self.register(entry);
        self
    }
}

impl RosettaStoneRegistry for InMemoryRosettaRegistry {
    fn lookup(&self, fingerprint: &str) -> Option<RosettaDiscEntry> {
        self.entries.lock_recovered().get(fingerprint).cloned()
    }

    fn register(&self, entry: RosettaDiscEntry) -> Result<()> {
        self.entries
            .lock_recovered()
            .insert(entry.fingerprint.clone(), entry);
        Ok(())
    }

    fn entry_count(&self) -> usize {
        self.entries.lock_recovered().len()
    }
}

/// Configurable [`VideoCodecResolver`] test double returning a fixed FFmpeg encoder name.
#[derive(Debug, Clone, Copy)]
pub struct MockVideoCodecResolver {
    /// Encoder identifier returned by [`VideoCodecResolver::resolve`].
    pub encoder: &'static str,
}

impl MockVideoCodecResolver {
    /// Creates a [`MockVideoCodecResolver`] always resolving to `encoder`.
    #[must_use]
    pub fn new(encoder: &'static str) -> Self {
        Self { encoder }
    }
}

impl Default for MockVideoCodecResolver {
    fn default() -> Self {
        Self { encoder: "libx264" }
    }
}

impl VideoCodecResolver for MockVideoCodecResolver {
    fn resolve(&self, _codec: &str) -> &'static str {
        self.encoder
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_in_memory_history_repository() {
        let repo = InMemoryHistoryRepository::new();
        assert!(repo.records().is_empty());
        assert!(repo.load_history(None).is_empty());

        let record = RipRecord::new("Test Movie", "Movie", "C:\\out\\movie.mkv", "Success");
        repo.append_record(&record, None).unwrap();

        let loaded = repo.load_history(None);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].title, "Test Movie");

        repo.clear_history(None).unwrap();
        assert!(repo.records().is_empty());
    }

    #[test]
    fn test_recording_notifier_all_events() {
        let notifier = RecordingNotifier::new();

        notifier
            .send(&NotificationEvent::RipStarted {
                title: "Movie A",
                drive: "D:\\",
            })
            .unwrap();

        notifier
            .send(&NotificationEvent::RipProgress {
                title: "Movie A",
                percent: 45.5,
            })
            .unwrap();

        notifier
            .send(&NotificationEvent::RipSuccess {
                title: "Movie A",
                output_file: "movie_a.mkv",
                duration_secs: 7200.0,
            })
            .unwrap();

        notifier
            .send(&NotificationEvent::RipFailed {
                title: "Movie A",
                error_message: "Disk error",
            })
            .unwrap();

        notifier
            .send(&NotificationEvent::RipCancelled { title: "Movie A" })
            .unwrap();

        let events = notifier.events();
        assert_eq!(events.len(), 5);
        assert_eq!(events[0].kind, "RipStarted");
        assert_eq!(events[0].detail, "D:\\");
        assert_eq!(events[1].kind, "RipProgress");
        assert_eq!(events[1].detail, "45.5");
        assert_eq!(events[2].kind, "RipSuccess");
        assert_eq!(events[2].detail, "movie_a.mkv");
        assert_eq!(events[3].kind, "RipFailed");
        assert_eq!(events[3].detail, "Disk error");
        assert_eq!(events[4].kind, "RipCancelled");
        assert_eq!(events[4].detail, "");
    }

    #[test]
    fn test_fixed_disk_space_guard() {
        let guard_default = FixedDiskSpaceGuard::default();
        assert_eq!(guard_default.available_gb, 500);

        let guard = FixedDiskSpaceGuard::new(20);
        let path = Path::new("C:\\");
        assert!(guard.check_free_space(path, 15).is_ok());
        let err = guard.check_free_space(path, 25).unwrap_err();
        assert!(matches!(
            err.downcast_ref::<DvdError>(),
            Some(DvdError::InsufficientDiskSpace { .. })
        ));
        assert!(err.to_string().contains("Disk Space Safeguard"));
    }

    #[test]
    fn test_recording_progress_observer() {
        let observer = RecordingProgressObserver::new();
        assert!(observer.progress_updates().is_empty());
        assert!(observer.logs().is_empty());

        observer.on_progress(50.0, "30.0", "1.5x");
        observer.on_log("Processing sector 1234...");

        let updates = observer.progress_updates();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0], (50.0, "30.0".to_string(), "1.5x".to_string()));

        let logs = observer.logs();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0], "Processing sector 1234...");
    }

    #[test]
    fn test_virtual_optical_drive_simulation() {
        let drive = VirtualOpticalDrive::new("D:\\")
            .with_label("INCEPTION")
            .with_fingerprint("fp_inception_999")
            .with_titles(vec![
                DvdTitleInfo {
                    title_num: 1,
                    duration_secs: 8880.0,
                },
                DvdTitleInfo {
                    title_num: 2,
                    duration_secs: 300.0,
                },
            ]);

        assert_eq!(drive.get_path(), Path::new("D:\\"));
        assert_eq!(drive.read_volume_label(), Some("INCEPTION".to_string()));
        assert_eq!(drive.compute_fingerprint(), "fp_inception_999");
        assert_eq!(drive.probe_count(), 0);
        assert_eq!(drive.probe_titles().len(), 2);
        assert_eq!(drive.probe_count(), 1);
        assert_eq!(drive.eject_count(), 0);

        drive.eject().unwrap();
        assert_eq!(drive.eject_count(), 1);
    }

    #[test]
    fn test_in_memory_history_newest_first_order() {
        let repo = InMemoryHistoryRepository::new();
        repo.append_record(&RipRecord::new("First", "Movie", "/a.mkv", "Ok"), None)
            .unwrap();
        repo.append_record(&RipRecord::new("Second", "Movie", "/b.mkv", "Ok"), None)
            .unwrap();
        let records = repo.load_history(None);
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].title, "Second");
        assert_eq!(records[1].title, "First");
    }

    #[test]
    fn test_temp_dir_raii_and_uniqueness() {
        let dir1 = TestTempDir::new("unit_check");
        let dir2 = TestTempDir::new("unit_check");
        assert_ne!(dir1.path(), dir2.path());
        assert!(dir1.path().exists());
        assert!(dir2.path().exists());
        let saved_path = dir1.path().to_path_buf();
        drop(dir1);
        assert!(!saved_path.exists());
    }

    #[test]
    fn test_mock_tray_transcoder_metadata_and_prober() {
        let tray = MockTrayController::new();
        assert!(!tray.was_ejected());
        assert!(!tray.was_closed());
        assert!(!tray.was_spundown());
        tray.eject_tray(Path::new("D:\\")).unwrap();
        tray.close_tray(Path::new("D:\\")).unwrap();
        tray.spindown(Path::new("E:\\")).unwrap();
        assert!(tray.was_ejected());
        assert!(tray.was_closed());
        assert!(tray.was_spundown());
        assert_eq!(tray.spindown_drives(), vec![PathBuf::from("E:\\")]);

        let transcoder = MockTranscoder::with_sample_progress();
        let observer = RecordingProgressObserver::new();
        let job = TranscodeJob {
            source_dvd: Path::new("D:\\"),
            title_number: 1,
            output_path: Path::new("out.mkv"),
            display_title: "Sample",
            expected_duration_secs: Some(60.0),
        };
        transcoder.transcode(&job, Some(&observer), None).unwrap();
        assert_eq!(transcoder.calls(), vec!["Sample".to_string()]);
        assert_eq!(observer.progress_updates().len(), 2);
        assert_eq!(observer.logs(), vec!["Mock transcode step".to_string()]);

        let cancel = Arc::new(AtomicBool::new(true));
        assert!(transcoder.transcode(&job, None, Some(cancel)).is_err());
        assert!(
            MockTranscoder::failing()
                .transcode(&job, None, None)
                .is_err()
        );

        let meta = MockMetadataProvider::new()
            .with_candidates(vec![SearchCandidate {
                title: "Dune".to_string(),
                year: Some(2021),
                imdb_id: "tt1160419".to_string(),
                type_field: "movie".to_string(),
                poster_url: None,
            }])
            .with_details(FilmMetadata {
                title: "Dune".to_string(),
                year: Some(2021),
                ..Default::default()
            });
        assert_eq!(meta.search("Dune").unwrap().len(), 1);
        assert_eq!(
            meta.get_details_by_title_and_year("Dune", Some(2021))
                .unwrap()
                .unwrap()
                .title,
            "Dune"
        );

        let archiver = MockIsoArchiver::new();
        let obs = RecordingProgressObserver::new();
        let bytes = archiver
            .dump_disc_to_iso(
                Path::new("D:\\"),
                Path::new("disc.iso"),
                Some("D"),
                Some(&obs),
                None,
            )
            .unwrap();
        assert_eq!(bytes, 4_700_000_000);
        assert_eq!(archiver.calls().len(), 1);
        assert_eq!(obs.progress_updates().len(), 1);

        let prober = MockStreamProber::new().with_chapters(vec![
            Chapter {
                index: 1,
                start_secs: 0.0,
                end_secs: 300.0,
                title: "Intro".to_string(),
            },
            Chapter {
                index: 2,
                start_secs: 300.0,
                end_secs: 900.0,
                title: "Main".to_string(),
            },
        ]);
        let details = prober.probe_stream_details(Path::new("D:\\"), 1);
        assert_eq!(details.duration_secs, 900.0);
        assert_eq!(details.chapters.len(), 2);
    }

    #[test]
    fn test_in_memory_job_queue_repository_operations() {
        use crate::domain::ports::JobQueueRepository;

        let queue = InMemoryJobQueueRepository::new();
        assert_eq!(queue.name(), "InMemoryJobQueueRepository");
        let id1 = queue.add_job("Movie 1", "Movie", "D:\\");
        let id2 = queue.add_job_with_details("Show", "TV", "E:\\", Some(2), Some(1), Some(3));
        assert_eq!(queue.list_jobs().len(), 2);

        assert!(!queue.move_job_up(&id1));
        assert!(queue.move_job_up(&id2));
        assert_eq!(queue.list_jobs()[0].id, id2);
        assert!(queue.move_job_down(&id2));
        assert_eq!(queue.list_jobs()[0].id, id1);

        assert!(queue.update_job_status(&id1, "Done", 100.0));
        assert_eq!(queue.next_ready_job().unwrap().id, id2);
        assert!(queue.remove_job(&id1));
        assert!(!queue.remove_job("nonexistent"));
        queue.clear_queue();
        assert!(queue.list_jobs().is_empty());
    }
}
