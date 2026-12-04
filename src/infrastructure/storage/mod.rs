//! Local storage adapters for disk space checks, hashing, rip history, NFO generation, and output paths.

pub mod boxset;
pub mod disk_guard;
pub mod fs_util;
pub mod hash;
pub mod job_queue;
pub mod json_history;
pub mod nfo_writer;
pub mod output_paths;
pub mod temp;

pub use boxset::FileBoxSetEpisodeTracker;
pub use disk_guard::SystemDiskSpaceGuard;
pub use fs_util::{
    append_file_content, append_to_log_file, atomic_write_file, ensure_parent_dir,
    ensure_path_contained, get_app_data_dir, get_app_file_path, get_default_log_file_path,
    get_default_rip_output_dir, get_home_dir, has_extension_ci, is_safe_filename, load_json_file,
    save_json_file,
};
pub use job_queue::FileJobQueueRepository;
pub use json_history::{
    JsonHistoryRepository, clear_history, load_history, purge_expired_rip_records,
    record_rip_event, save_history,
};
pub use nfo_writer::{generate_nfo_file, generate_nfo_file_detailed, resolve_nfo_path};
pub use output_paths::{
    resolve_output_path, resolve_tv_output_path, resolve_tv_output_path_with_title,
};
pub use temp::TempResource;
