//! Segregated domain ports for batch job queue persistence and multi-disc TV box-set tracking (ISP/DIP).

pub use crate::domain::entities::{BoxSetRecord, JobItem};

/// Interface Segregation & Dependency Inversion (ISP/DIP): Port for batch job queue persistence.
pub trait JobQueueRepository: Send + Sync {
    /// Returns a human-readable identifier for this queue storage backend.
    fn name(&self) -> &str;
    /// Enqueues a new ripping job and returns its generated job identifier.
    fn add_job(&self, title: &str, media_type: &str, drive: &str) -> String;
    /// Enqueues a new ripping job with optional title, season, and episode metadata, returning its identifier.
    fn add_job_with_details(
        &self,
        title: &str,
        media_type: &str,
        drive: &str,
        title_number: Option<u32>,
        season: Option<u32>,
        episode: Option<u32>,
    ) -> String {
        let _ = (title_number, season, episode);
        self.add_job(title, media_type, drive)
    }
    /// Returns all currently stored jobs in queue order.
    fn list_jobs(&self) -> Vec<JobItem>;
    /// Removes the job with the given `id`, returning `true` if a matching job was deleted.
    fn remove_job(&self, id: &str) -> bool;
    /// Returns the next pending job eligible for execution, if any.
    fn next_ready_job(&self) -> Option<JobItem>;
    /// Updates the status label and progress percentage for the job with `id`, returning `true` if found.
    fn update_job_status(&self, id: &str, status: &str, progress: f64) -> bool;
    /// Moves the job with `id` one position earlier in queue order, returning `true` if moved.
    fn move_job_up(&self, id: &str) -> bool;
    /// Moves the job with `id` one position later in queue order, returning `true` if moved.
    fn move_job_down(&self, id: &str) -> bool;
    /// Removes all jobs from the queue.
    fn clear_queue(&self);
}

/// Interface Segregation & Dependency Inversion (ISP/DIP): Port for multi-disc TV box-set episode tracking.
pub trait BoxSetRepository: Send + Sync {
    /// Returns the next 1-based episode number expected for `show_name` and `season`.
    fn get_next_episode(&self, show_name: &str, season: u32) -> u32;
    /// Advances the tracked episode counter by `count` episodes and returns the new last-ripped episode number.
    fn record_episodes_ripped(&self, show_name: &str, season: u32, count: u32) -> u32;
    /// Resets tracking state for `show_name` and `season`, returning `true` if a record existed.
    fn reset_tracker(&self, show_name: &str, season: u32) -> bool;
    /// Lists all tracked TV series season box-set records.
    fn list_boxsets(&self) -> Vec<BoxSetRecord>;
}
