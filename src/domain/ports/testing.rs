//! Reusable, thread-safe in-memory test doubles for domain ports.
//!
//! Designed for deterministic unit and integration testing without filesystem I/O,
//! network sockets, or external FFmpeg subprocesses.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow};

use crate::domain::entities::disc::{
    Chapter, DiscCopyProtectionReport, DvdTitleInfo, TitleStreamDetails,
};
use crate::domain::entities::error::DvdError;
use crate::domain::entities::job::{JobItem, RipRecord};
use crate::domain::entities::media::{FilmMetadata, SearchCandidate, TvEpisodeMetadata};
use crate::domain::ports::iso_archiver::IsoArchiver;
use crate::domain::ports::media_probe::StreamProber;
use crate::domain::ports::metadata::{MetadataProvider, TvSeriesMetadataProvider};
use crate::domain::ports::optical_drive::{
    DriveIdentity, OpticalDrive, ProtectionInspector, TitleProber, TrayController, TrayOperator,
};
use crate::domain::ports::transcoder::{TranscodeJob, Transcoder};
use crate::domain::ports::{
    DiskSpaceGuard, HistoryRepository, NotificationEvent, Notifier, ProgressObserver,
};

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
        self.records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl HistoryRepository for InMemoryHistoryRepository {
    fn load_history(&self, _custom_path: Option<&Path>) -> Vec<RipRecord> {
        self.records()
    }

    fn append_record(&self, record: &RipRecord, _custom_path: Option<&Path>) -> Result<()> {
        self.records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(0, record.clone());
        Ok(())
    }

    fn clear_history(&self, _custom_path: Option<&Path>) -> Result<()> {
        self.records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        Ok(())
    }
}

/// Owned representation of a recorded [`NotificationEvent`] for assertions in tests.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedNotification {
    pub kind: String,
    pub title: String,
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
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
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
        };
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(recorded);
        Ok(())
    }
}

/// Configurable [`DiskSpaceGuard`] test double that simulates a fixed amount of available free space in GB.
#[derive(Debug, Clone, Copy)]
pub struct FixedDiskSpaceGuard {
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
        self.progress_updates
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Returns all log lines recorded so far.
    pub fn logs(&self) -> Vec<String> {
        self.logs.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl ProgressObserver for RecordingProgressObserver {
    fn on_progress(&self, percent: f64, fps: &str, speed: &str) {
        self.progress_updates
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((percent, fps.to_string(), speed.to_string()));
    }

    fn on_log(&self, line: &str) {
        self.logs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(line.to_string());
    }
}

/// Thread-safe, in-memory [`crate::domain::ports::JobQueueRepository`] test double for isolated concurrent testing.
#[derive(Debug, Default)]
pub struct InMemoryJobQueueRepository {
    jobs: Mutex<Vec<JobItem>>,
}

impl InMemoryJobQueueRepository {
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
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        let id = format!("job_{}", jobs.len() + 1);
        jobs.push(JobItem {
            id: id.clone(),
            title: title.to_string(),
            media_type: media_type.to_string(),
            drive: drive.to_string(),
            status: "Queued".to_string(),
            timestamp: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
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
        self.jobs.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn remove_job(&self, id: &str) -> bool {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = jobs.iter().position(|j| j.id == id) {
            jobs.remove(pos);
            true
        } else {
            false
        }
    }

    fn next_ready_job(&self) -> Option<JobItem> {
        let jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.iter()
            .find(|j| j.status != "Done" && j.status != "Failed")
            .cloned()
    }

    fn update_job_status(&self, id: &str, status: &str, progress: f64) -> bool {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
            job.status = status.to_string();
            job.progress = progress;
            true
        } else {
            false
        }
    }

    fn move_job_up(&self, id: &str) -> bool {
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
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
        let mut jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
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
        self.jobs.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

/// Fully programmable in-memory [`OpticalDrive`] test double.
///
/// Simulates optical discs, title listings, copy protection profiles, and tray operations
/// without requiring physical hardware or subprocesses.
#[derive(Debug, Clone)]
pub struct VirtualOpticalDrive {
    pub path: PathBuf,
    pub titles: Vec<DvdTitleInfo>,
    pub volume_label: Option<String>,
    pub fingerprint: String,
    pub protection: DiscCopyProtectionReport,
    pub eject_count: Arc<AtomicUsize>,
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
        self.ejected_drives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Returns all drive paths passed to [`TrayController::close_tray`].
    pub fn closed_drives(&self) -> Vec<PathBuf> {
        self.closed_drives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Returns all drive paths passed to [`TrayController::spindown`].
    pub fn spindown_drives(&self) -> Vec<PathBuf> {
        self.spindown_drives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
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
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(drive_path.to_path_buf());
        Ok(())
    }

    fn close_tray(&self, drive_path: &Path) -> Result<()> {
        self.closed_drives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(drive_path.to_path_buf());
        Ok(())
    }

    fn spindown(&self, drive_path: &Path) -> Result<()> {
        self.spindown_drives
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(drive_path.to_path_buf());
        Ok(())
    }
}

/// Thread-safe, configurable [`Transcoder`] test double with cooperative cancellation support.
#[derive(Debug, Default)]
pub struct MockTranscoder {
    calls: Mutex<Vec<String>>,
    pub should_fail: bool,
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

    /// Returns the recorded `display_title` of each transcode invocation.
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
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
            .lock()
            .unwrap_or_else(|e| e.into_inner())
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
            Err(anyhow!("Mock transcode simulated failure"))
        } else {
            Ok(())
        }
    }
}

/// Configurable [`MetadataProvider`] test double.
#[derive(Debug, Default, Clone)]
pub struct MockMetadataProvider {
    pub candidates: Vec<SearchCandidate>,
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

/// Thread-safe [`IsoArchiver`] test double recording archival calls.
#[derive(Debug)]
pub struct MockIsoArchiver {
    calls: Mutex<Vec<(PathBuf, PathBuf, Option<String>)>>,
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
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl IsoArchiver for MockIsoArchiver {
    fn dump_disc_to_iso(
        &self,
        source_dvd: &Path,
        output_path: &Path,
        volume_label: Option<&str>,
        observer: Option<&dyn ProgressObserver>,
        _cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<u64> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).push((
            source_dvd.to_path_buf(),
            output_path.to_path_buf(),
            volume_label.map(str::to_string),
        ));
        if let Some(obs) = observer {
            obs.on_progress(100.0, "0", "10.0 MB/s");
        }
        Ok(self.reported_bytes)
    }
}

/// Configurable [`StreamProber`] test double.
#[derive(Debug, Default, Clone)]
pub struct MockStreamProber {
    pub titles: Vec<DvdTitleInfo>,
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
