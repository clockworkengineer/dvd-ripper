//! Thread-safe file-persistent priority job queue repository.

use crate::domain::entities::JobItem;
use crate::domain::ports::queue::JobQueueRepository;
use crate::domain::sync::MutexExt;
use crate::infrastructure::storage::fs_util::{get_app_file_path, load_json_file, save_json_file};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Maximum number of queued/historical jobs retained in the persistent job queue.
pub const MAX_QUEUE_JOBS: usize = 500;

static JOB_QUEUE: OnceLock<Arc<Mutex<Vec<JobItem>>>> = OnceLock::new();

/// Formats a human-readable job queue status summary.
pub fn format_queue_summary(active_count: usize, total_queued: usize) -> String {
    if total_queued == 0 && active_count == 0 {
        "Job queue is empty".to_string()
    } else {
        format!(
            "Queue status: {} total queued ({} active)",
            total_queued, active_count
        )
    }
}

/// Returns a reference to the process-default thread-safe job queue handle.
pub fn get_job_queue_handle() -> &'static Arc<Mutex<Vec<JobItem>>> {
    JOB_QUEUE.get_or_init(|| Arc::new(Mutex::new(load_job_queue())))
}

fn resolve_queue_path() -> PathBuf {
    get_app_file_path("job_queue.json")
}

/// Loads persistent queued ripping job items from `job_queue.json`.
pub fn load_job_queue() -> Vec<JobItem> {
    load_json_file(&resolve_queue_path()).unwrap_or_default()
}

/// Saves queued ripping job items atomically to `job_queue.json`.
pub fn save_job_queue(jobs: &[JobItem]) -> anyhow::Result<()> {
    save_json_file(&resolve_queue_path(), &jobs)
}

/// Returns the number of jobs currently in the queue without cloning the job list.
pub fn job_count() -> usize {
    get_job_queue_handle().lock_recovered().len()
}

fn persist_queue(jobs: &[JobItem], custom_path: Option<&Path>) {
    let res = match custom_path {
        Some(p) => save_json_file(p, &jobs),
        None => save_job_queue(jobs),
    };
    if let Err(e) = res {
        eprintln!("[JobQueue Warning] Failed to persist job queue: {}", e);
    }
}

fn push_job_in(
    queue: &mut Vec<JobItem>,
    title: &str,
    media_type: &str,
    drive: &str,
    title_number: Option<u32>,
    season: Option<u32>,
    episode: Option<u32>,
) -> String {
    let id = format!("job_{}", uuid_v4_short());
    let item = JobItem {
        id: id.clone(),
        title: title.to_string(),
        media_type: media_type.to_string(),
        drive: drive.to_string(),
        status: "Queued".to_string(),
        timestamp: crate::domain::naming::now_timestamp_str(),
        spool_path: None,
        output_path: None,
        progress: 0.0,
        priority: 0,
        title_number,
        season,
        episode,
    };
    while queue.len() >= MAX_QUEUE_JOBS {
        if let Some(done_idx) = queue.iter().position(|j| {
            let s = j.status.to_ascii_lowercase();
            s.contains("complete")
                || s.contains("cancel")
                || s.contains("fail")
                || s.contains("error")
        }) {
            queue.remove(done_idx);
        } else {
            queue.remove(0);
        }
    }
    queue.push(item);
    id
}

fn update_status_in(queue: &mut [JobItem], id: &str, status: &str, progress: f64) -> bool {
    if let Some(job) = queue.iter_mut().find(|j| j.id == id) {
        job.status = status.to_string();
        job.progress = progress;
        true
    } else {
        false
    }
}

fn move_up_in(queue: &mut [JobItem], id: &str) -> bool {
    if let Some(idx) = queue.iter().position(|j| j.id == id)
        && idx > 0
    {
        queue.swap(idx, idx - 1);
        return true;
    }
    false
}

fn move_down_in(queue: &mut [JobItem], id: &str) -> bool {
    if let Some(idx) = queue.iter().position(|j| j.id == id)
        && idx + 1 < queue.len()
    {
        queue.swap(idx, idx + 1);
        return true;
    }
    false
}

fn next_ready_in(queue: &[JobItem]) -> Option<JobItem> {
    queue
        .iter()
        .find(|j| j.status == "Spooled (Ready to Encode)")
        .or_else(|| queue.iter().find(|j| j.status == "Queued"))
        .cloned()
}

/// Concrete file-persistent [`JobQueueRepository`] supporting isolated per-instance storage paths.
#[derive(Debug, Default, Clone)]
pub struct FileJobQueueRepository {
    custom_path: Option<PathBuf>,
    local_state: Option<Arc<Mutex<Vec<JobItem>>>>,
}

impl FileJobQueueRepository {
    /// Creates a repository backed by the default `~/.dvd-ripper/job_queue.json` path.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an isolated repository backed by a dedicated JSON file path (no global state).
    pub fn with_path(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let initial = load_json_file(&path).unwrap_or_default();
        Self {
            custom_path: Some(path),
            local_state: Some(Arc::new(Mutex::new(initial))),
        }
    }

    fn with_queue<R>(&self, f: impl FnOnce(&mut Vec<JobItem>, Option<&Path>) -> R) -> R {
        if let Some(ref state) = self.local_state {
            let mut q = state.lock_recovered();
            f(&mut q, self.custom_path.as_deref())
        } else {
            let mut q = get_job_queue_handle().lock_recovered();
            f(&mut q, None)
        }
    }
}

impl JobQueueRepository for FileJobQueueRepository {
    fn name(&self) -> &str {
        "File-Persistent Job Queue Repository"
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
        self.with_queue(|q, p| {
            let id = push_job_in(q, title, media_type, drive, title_number, season, episode);
            persist_queue(q, p);
            id
        })
    }

    fn list_jobs(&self) -> Vec<JobItem> {
        self.with_queue(|q, _| q.clone())
    }

    fn remove_job(&self, id: &str) -> bool {
        self.with_queue(|q, p| {
            let initial = q.len();
            q.retain(|j| j.id != id);
            let removed = q.len() < initial;
            if removed {
                persist_queue(q, p);
            }
            removed
        })
    }

    fn next_ready_job(&self) -> Option<JobItem> {
        self.with_queue(|q, _| next_ready_in(q))
    }

    fn update_job_status(&self, id: &str, status: &str, progress: f64) -> bool {
        self.with_queue(|q, p| {
            let updated = update_status_in(q, id, status, progress);
            if updated {
                persist_queue(q, p);
            }
            updated
        })
    }

    fn move_job_up(&self, id: &str) -> bool {
        self.with_queue(|q, p| {
            let moved = move_up_in(q, id);
            if moved {
                persist_queue(q, p);
            }
            moved
        })
    }

    fn move_job_down(&self, id: &str) -> bool {
        self.with_queue(|q, p| {
            let moved = move_down_in(q, id);
            if moved {
                persist_queue(q, p);
            }
            moved
        })
    }

    fn clear_queue(&self) {
        self.with_queue(|q, p| {
            q.clear();
            persist_queue(q, p);
        })
    }
}

/// Enqueues a new ripping job item.
pub fn add_job(title: &str, media_type: &str, drive: &str) -> String {
    FileJobQueueRepository::new().add_job(title, media_type, drive)
}

/// Enqueues a new ripping job item with optional title number and TV episode coordinates.
pub fn add_job_with_details(
    title: &str,
    media_type: &str,
    drive: &str,
    title_number: Option<u32>,
    season: Option<u32>,
    episode: Option<u32>,
) -> String {
    FileJobQueueRepository::new().add_job_with_details(
        title,
        media_type,
        drive,
        title_number,
        season,
        episode,
    )
}

/// Updates the status text and completion fraction (`0.0..=1.0`) of an existing job item.
pub fn update_job_status(id: &str, status: &str, progress: f64) -> bool {
    FileJobQueueRepository::new().update_job_status(id, status, progress)
}

/// Moves a queued job one slot higher in priority order.
pub fn move_job_up(id: &str) -> bool {
    FileJobQueueRepository::new().move_job_up(id)
}

/// Moves a queued job one slot lower in priority order.
pub fn move_job_down(id: &str) -> bool {
    FileJobQueueRepository::new().move_job_down(id)
}

/// Spools a disc into `<spool_root>/.spool/<job_id>/spooled_disc.iso`.
pub fn spool_disc_for_job(
    job_id: &str,
    source_drive: &str,
    spool_root: &Path,
) -> anyhow::Result<PathBuf> {
    if !crate::infrastructure::storage::is_safe_filename(job_id) {
        return Err(anyhow::anyhow!(
            "Invalid job_id '{}' rejected by filename safety guard.",
            job_id
        ));
    }
    let spool_dir = crate::infrastructure::storage::ensure_path_contained(
        &spool_root.join(".spool"),
        Path::new(job_id),
    )?;
    std::fs::create_dir_all(&spool_dir)?;
    let spool_iso = spool_dir.join("spooled_disc.iso");

    update_job_status(job_id, "Spooling Optical Disc...", 0.05);
    let _ = crate::infrastructure::optical::iso_archiver::dump_disc_to_iso(
        source_drive,
        &spool_iso,
        Some(job_id),
        None,
        None,
    )?;

    let mut queue = get_job_queue_handle().lock_recovered();
    if let Some(job) = queue.iter_mut().find(|j| j.id == job_id) {
        job.spool_path = Some(spool_iso.to_string_lossy().to_string());
        job.status = "Spooled (Ready to Encode)".to_string();
        job.progress = 0.5;
        persist_queue(&queue, None);
    }

    Ok(spool_iso)
}

/// Returns a clone of all current job items in the queue.
pub fn list_jobs() -> Vec<JobItem> {
    FileJobQueueRepository::new().list_jobs()
}

/// Removes a job item from the queue by ID.
pub fn remove_job(id: &str) -> bool {
    FileJobQueueRepository::new().remove_job(id)
}

/// Clears all job items from the queue.
pub fn clear_queue() {
    FileJobQueueRepository::new().clear_queue()
}

/// Selects the next job ready for background encoding, prioritizing spooled jobs over queued jobs.
pub fn next_ready_job() -> Option<JobItem> {
    FileJobQueueRepository::new().next_ready_job()
}

/// Cleans up temporary `.spool/<job_id>` files once background encoding completes.
pub fn cleanup_job_spool(job_id: &str, spool_root: &Path) -> bool {
    if !crate::infrastructure::storage::is_safe_filename(job_id) {
        return false;
    }
    let Ok(spool_dir) = crate::infrastructure::storage::ensure_path_contained(
        &spool_root.join(".spool"),
        Path::new(job_id),
    ) else {
        return false;
    };
    let removed_fs = spool_dir.exists() && std::fs::remove_dir_all(&spool_dir).is_ok();
    let mut queue = get_job_queue_handle().lock_recovered();
    if let Some(job) = queue.iter_mut().find(|j| j.id == job_id) {
        job.spool_path = None;
        persist_queue(&queue, None);
    }
    removed_fs
}

fn uuid_v4_short() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static SEQ: AtomicU32 = AtomicU32::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(123456);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{:08x}", nanos ^ seq.wrapping_mul(0x9e3779b9))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ports::testing::TestTempDir;

    #[test]
    fn test_job_queue_lifecycle() {
        assert_eq!(format_queue_summary(0, 0), "Job queue is empty");
        assert_eq!(
            format_queue_summary(1, 3),
            "Queue status: 3 total queued (1 active)"
        );

        let dir = TestTempDir::new("job_queue_isolated");
        let repo = FileJobQueueRepository::with_path(dir.file("job_queue.json"));
        let id1 = repo.add_job("First Disc", "Movie", "D:\\");
        let id2 = repo.add_job("Second Disc", "TV Series", "E:\\");
        assert!(id1.starts_with("job_"));
        assert!(repo.update_job_status(&id2, "Spooled (Ready to Encode)", 0.5));
        assert!(repo.move_job_up(&id2));
        assert_eq!(repo.list_jobs()[0].id, id2);
        assert!(repo.move_job_down(&id2));
        assert_eq!(repo.list_jobs()[0].id, id1);
        assert_eq!(repo.next_ready_job().unwrap().id, id2);

        // Verify spool traversal rejection and legitimate cleanup
        assert!(!cleanup_job_spool("../escape", dir.path()));
        let job_spool_dir = dir.path().join(".spool").join(&id2);
        std::fs::create_dir_all(&job_spool_dir).unwrap();
        assert!(cleanup_job_spool(&id2, dir.path()));
        assert!(!job_spool_dir.exists());

        assert!(repo.remove_job(&id1));
        repo.clear_queue();
        assert!(repo.list_jobs().is_empty());
    }

    #[test]
    fn test_job_queue_details_boundaries_eviction_and_spool_guard() {
        let dir = TestTempDir::new("job_queue_edge_cases");
        let path = dir.file("job_queue.json");
        let repo = FileJobQueueRepository::with_path(&path);
        assert_eq!(repo.name(), "File-Persistent Job Queue Repository");

        // Empty queue boundary checks
        assert!(repo.next_ready_job().is_none());
        assert!(!repo.update_job_status("missing", "Running", 0.1));
        assert!(!repo.move_job_up("missing"));
        assert!(!repo.move_job_down("missing"));
        assert!(!repo.remove_job("missing"));

        let id1 = repo.add_job_with_details("Show", "TV", "D:\\", Some(2), Some(1), Some(3));
        let id2 = repo.add_job("Movie", "Movie", "E:\\");

        // Boundary moves (first up / last down) return false without mutating order
        assert!(!repo.move_job_up(&id1));
        assert!(!repo.move_job_down(&id2));

        // next_ready_job falls back to "Queued" when no spooled job exists
        let next = repo.next_ready_job().unwrap();
        assert_eq!(next.id, id1);
        assert_eq!(next.title_number, Some(2));
        assert_eq!(next.season, Some(1));
        assert_eq!(next.episode, Some(3));

        // Persistence across fresh repository instance
        let reloaded = FileJobQueueRepository::with_path(&path);
        assert_eq!(reloaded.list_jobs().len(), 2);

        // spool_disc_for_job rejects path-traversal job_id immediately
        assert!(spool_disc_for_job("../escape", "D:\\", dir.path()).is_err());

        // MAX_QUEUE_JOBS eviction prefers completed/failed/cancelled jobs before FIFO
        let mut queue = Vec::new();
        for i in 0..MAX_QUEUE_JOBS {
            push_job_in(
                &mut queue,
                &format!("J{}", i),
                "Movie",
                "D:\\",
                None,
                None,
                None,
            );
        }
        assert_eq!(queue.len(), MAX_QUEUE_JOBS);
        let done_id = queue[10].id.clone();
        update_status_in(&mut queue, &done_id, "Completed", 1.0);

        push_job_in(&mut queue, "Overflow1", "Movie", "D:\\", None, None, None);
        assert_eq!(queue.len(), MAX_QUEUE_JOBS);
        assert!(!queue.iter().any(|j| j.id == done_id));
        assert_eq!(queue[0].title, "J0"); // oldest active job preserved!

        // When all jobs are active, FIFO evicts index 0
        let first_id = queue[0].id.clone();
        push_job_in(&mut queue, "Overflow2", "Movie", "D:\\", None, None, None);
        assert_eq!(queue.len(), MAX_QUEUE_JOBS);
        assert!(!queue.iter().any(|j| j.id == first_id));
    }
}
