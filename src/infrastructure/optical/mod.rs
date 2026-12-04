//! Optical drive detection, disc format and IFO parsing, ISO archiving, and SCSI/tray control.

pub mod benchmark;
pub mod disc_analysis;
pub mod ifo_parser;
pub mod iso_archiver;
pub mod platform;
pub mod scsi_controller;
pub mod windows;

pub use benchmark::{FfmpegDriveBenchmarkService, format_drive_speed_rating, run_drive_benchmark};
pub use disc_analysis::{
    AudioCdTrackInfo, BluRayPlaylistInfo, auto_detect_dvd_drive, clean_volume_label,
    close_disc_tray, compute_disc_fingerprint, default_dvd_drive_path, detect_bluray_aacs,
    detect_disc_format_and_encryption, detect_dvd_drives, detect_optical_disc_format, eject_disc,
    get_volume_label, inspect_disc_copy_protection, normalize_dvd_path, probe_audio_cd_tracks,
    probe_bluray_playlists, resolve_drive_pool_handles, spindown_drive,
};
pub use ifo_parser::{
    probe_dvd_cell_topologies_ifo, probe_dvd_titles_ifo, probe_title_details_ifo,
    resolve_vts_ttn_to_pgcn,
};
pub use iso_archiver::{SystemIsoArchiver, dump_disc_to_iso};
pub use scsi_controller::ScsiSpeedController;
pub use windows::{
    PhysicalOpticalDrive, SystemDiscInspector, SystemDriveDetector, SystemTrayController,
};
