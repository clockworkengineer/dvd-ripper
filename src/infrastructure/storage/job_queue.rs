//! Thread-safe file-persistent priority job queue repository.

use crate::domain::entities::JobItem;
use crate::domain::ports::queue::JobQueueRepository;
use crate::infrastructure::storage::fs_util::{get_app_file_path, load_json_file, save_json_file};
use crate::infrastructure::system::sync::MutexExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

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

/// Returns a reference to the global thread-safe job queue handle.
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

/// Concrete file-persistent [`JobQueueRepository`] implementation.
#[derive(Debug, Default)]
pub struct FileJobQueueRepository;

impl JobQueueRepository for FileJobQueueRepository {
    fn name(&self) -> &str {
        "File-Persistent Job Queue Repository"
    }

    fn add_job(&self, title: &str, media_type: &str, drive: &str) -> String {
        add_job(title, media_type, drive)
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
        add_job_with_details(title, media_type, drive, title_number, season, episode)
    }

    fn list_jobs(&self) -> Vec<JobItem> {
        list_jobs()
    }

    fn remove_job(&self, id: &str) -> bool {
        remove_job(id)
    }

    fn next_ready_job(&self) -> Option<JobItem> {
        next_ready_job()
    }

    fn update_job_status(&self, id: &str, status: &str, progress: f64) -> bool {
        update_job_status(id, status, progress)
    }

    fn move_job_up(&self, id: &str) -> bool {
        move_job_up(id)
    }

    fn move_job_down(&self, id: &str) -> bool {
        move_job_down(id)
    }

    fn clear_queue(&self) {
        clear_queue();
    }
}

/// Enqueues a new ripping job item.
pub fn add_job(title: &str, media_type: &str, drive: &str) -> String {
    add_job_with_details(title, media_type, drive, None, None, None)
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
        priority: 1,
        title_number,
        season,
        episode,
    };
    let mut queue = get_job_queue_handle().lock_recovered();
    queue.push(item);
    let _ = save_job_queue(&queue);
    id
}

/// Updates the status and progress percentage (`0.0..=1.0`) of a queued job.
pub fn update_job_status(id: &str, status: &str, progress: f64) -> bool {
    let mut queue = get_job_queue_handle().lock_recovered();
    if let Some(job) = queue.iter_mut().find(|j| j.id == id) {
        job.status = status.to_string();
        job.progress = progress.clamp(0.0, 1.0);
        let _ = save_job_queue(&queue);
        return true;
    }
    false
}

/// Moves a queued job one slot higher in priority order.
pub fn move_job_up(id: &str) -> bool {
    let mut queue = get_job_queue_handle().lock_recovered();
    if let Some(idx) = queue.iter().position(|j| j.id == id)
        && idx > 0
    {
        queue.swap(idx, idx - 1);
        let _ = save_job_queue(&queue);
        return true;
    }
    false
}

/// Moves a queued job one slot lower in priority order.
pub fn move_job_down(id: &str) -> bool {
    let mut queue = get_job_queue_handle().lock_recovered();
    if let Some(idx) = queue.iter().position(|j| j.id == id)
        && idx + 1 < queue.len()
    {
        queue.swap(idx, idx + 1);
        let _ = save_job_queue(&queue);
        return true;
    }
    false
}

/// Spools a disc into `<spool_root>/.spool/<job_id>/spooled_disc.iso`.
pub fn spool_disc_for_job(
    job_id: &str,
    source_drive: &str,
    spool_root: &Path,
) -> anyhow::Result<PathBuf> {
    let spool_dir = spool_root.join(".spool").join(job_id);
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
        let _ = save_job_queue(&queue);
    }

    Ok(spool_iso)
}

/// Returns a clone of all current job items in the queue.
pub fn list_jobs() -> Vec<JobItem> {
    get_job_queue_handle().lock_recovered().clone()
}

/// Removes a job item from the queue by ID.
pub fn remove_job(id: &str) -> bool {
    let mut queue = get_job_queue_handle().lock_recovered();
    let initial_len = queue.len();
    queue.retain(|j| j.id != id);
    let removed = queue.len() < initial_len;
    if removed {
        let _ = save_job_queue(&queue);
    }
    removed
}

/// Clears all job items from the queue.
pub fn clear_queue() {
    let mut queue = get_job_queue_handle().lock_recovered();
    queue.clear();
    let _ = save_job_queue(&queue);
}

/// Selects the next job ready for background encoding, prioritizing spooled jobs over queued jobs.
pub fn next_ready_job() -> Option<JobItem> {
    let queue = get_job_queue_handle().lock_recovered();
    queue
        .iter()
        .find(|j| j.status == "Spooled (Ready to Encode)")
        .or_else(|| queue.iter().find(|j| j.status == "Queued"))
        .cloned()
}

/// Cleans up temporary `.spool/<job_id>` files once background encoding completes.
pub fn cleanup_job_spool(job_id: &str, spool_root: &Path) -> bool {
    let spool_dir = spool_root.join(".spool").join(job_id);
    let removed_fs = spool_dir.exists() && std::fs::remove_dir_all(&spool_dir).is_ok();
    let mut queue = get_job_queue_handle().lock_recovered();
    if let Some(job) = queue.iter_mut().find(|j| j.id == job_id) {
        job.spool_path = None;
        let _ = save_job_queue(&queue);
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

        clear_queue();
        let id1 = add_job("First Disc", "Movie", "D:\\");
        let id2 = add_job("Second Disc", "TV Series", "E:\\");
        assert!(id1.starts_with("job_"));
        assert!(update_job_status(&id2, "Spooled (Ready to Encode)", 0.5));
        assert!(move_job_up(&id2));
        assert_eq!(list_jobs()[0].id, id2);
        assert!(move_job_down(&id2));
        assert_eq!(list_jobs()[0].id, id1);
        assert_eq!(next_ready_job().unwrap().id, id2);

        let spool_root = TestTempDir::new("spool_cleanup");
        let job_spool_dir = spool_root.path().join(".spool").join(&id2);
        std::fs::create_dir_all(&job_spool_dir).unwrap();
        assert!(cleanup_job_spool(&id2, spool_root.path()));
        assert!(!job_spool_dir.exists());

        assert!(remove_job(&id1));
        clear_queue();
        assert!(list_jobs().is_empty());
    }
}
