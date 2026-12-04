//! Archival 1:1 optical disc ISO dumping engine and [`IsoArchiver`] adapter.

use crate::domain::entities::ProgressEvent;
use crate::domain::ports::iso_archiver::IsoArchiver;
use crate::domain::ports::transcoder::ProgressObserver;
use crate::infrastructure::optical::disc_analysis::normalize_dvd_path;
use crate::infrastructure::storage::fs_util::{ensure_parent_dir, load_json_file, save_json_file};
use anyhow::{Result, anyhow};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Instant;

/// Standard optical DVD sector size in bytes (ISO-9660 / UDF).
pub const OPTICAL_SECTOR_SIZE: usize = 2048;

/// Minimum aligned DMA transfer buffer size (64 KB = 32 sectors).
pub const MIN_DMA_BUFFER_SIZE: usize = 32 * OPTICAL_SECTOR_SIZE;

/// Maximum aligned DMA transfer buffer size (2 MB = 1024 sectors).
pub const MAX_DMA_BUFFER_SIZE: usize = 1024 * OPTICAL_SECTOR_SIZE;

/// Shared 250ms-throttled progress and throughput tracker for optical sector copy/rescue loops.
struct SectorProgressTracker {
    start_time: Instant,
    last_report: Instant,
    total_bytes_hint: Option<u64>,
}

impl SectorProgressTracker {
    fn new(total_bytes_hint: Option<u64>) -> Self {
        let now = Instant::now();
        Self {
            start_time: now,
            last_report: now,
            total_bytes_hint,
        }
    }

    fn maybe_report(&mut self, bytes_processed: u64, progress_cb: &mut impl FnMut(f64, f64, u64)) {
        if self.last_report.elapsed().as_millis() >= 250 {
            let elapsed = self.start_time.elapsed().as_secs_f64().max(0.001);
            let mbps = (bytes_processed as f64 / (1024.0 * 1024.0)) / elapsed;
            let pct = self
                .total_bytes_hint
                .filter(|&h| h > 0)
                .map(|h| ((bytes_processed as f64 / h as f64) * 100.0).min(99.9))
                .unwrap_or(0.0);
            progress_cb(pct, mbps, bytes_processed);
            self.last_report = Instant::now();
        }
    }
}

fn check_cancelled(cancel_flag: Option<&Arc<AtomicBool>>, context: &str) -> Result<()> {
    if cancel_flag.is_some_and(|f| f.load(Ordering::SeqCst)) {
        return Err(anyhow!("{} cancelled by user", context));
    }
    Ok(())
}

/// Probes Sector 16 (offset 32768) Primary Volume Descriptor to extract exact ISO-9660 payload byte size.
pub fn probe_iso_disc_size<R: Read + Seek>(reader: &mut R) -> Option<u64> {
    reader.seek(SeekFrom::Start(32768)).ok()?;
    let mut pvd = [0u8; 2048];
    reader.read_exact(&mut pvd).ok()?;
    if &pvd[1..6] != b"CD001" {
        return None;
    }
    let blocks = u32::from_le_bytes([pvd[80], pvd[81], pvd[82], pvd[83]]) as u64;
    let block_size = u16::from_le_bytes([pvd[128], pvd[129]]) as u64;
    let actual_block_size = if block_size == 0 { 2048 } else { block_size };
    (blocks > 0).then_some(blocks * actual_block_size)
}

/// Copies raw optical sectors with dynamic DMA buffer scaling and throttled progress reporting.
pub fn copy_sectors_with_progress<R: Read, W: Write, F: FnMut(f64, f64, u64)>(
    mut reader: R,
    mut writer: W,
    total_bytes_hint: Option<u64>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    mut progress_cb: F,
) -> Result<u64> {
    let mut current_buf_size = MIN_DMA_BUFFER_SIZE;
    let mut buffer = vec![0u8; current_buf_size];
    let mut total_copied = 0u64;
    let mut consecutive_full_reads = 0;
    let mut tracker = SectorProgressTracker::new(total_bytes_hint);

    loop {
        check_cancelled(cancel_flag, "ISO dump process")?;

        let bytes_read = reader.read(&mut buffer)?;
        if bytes_read == 0 {
            break;
        }

        writer.write_all(&buffer[..bytes_read])?;
        total_copied += bytes_read as u64;

        if bytes_read == current_buf_size {
            consecutive_full_reads += 1;
            if consecutive_full_reads >= 4 && current_buf_size < MAX_DMA_BUFFER_SIZE {
                current_buf_size = (current_buf_size * 2).min(MAX_DMA_BUFFER_SIZE);
                buffer.resize(current_buf_size, 0);
                consecutive_full_reads = 0;
            }
        } else {
            consecutive_full_reads = 0;
        }

        tracker.maybe_report(total_copied, &mut progress_cb);

        if let Some(hint) = total_bytes_hint
            && total_copied >= hint
        {
            break;
        }
    }

    writer.flush()?;
    Ok(total_copied)
}

/// Persistent sector recovery telemetry and bad-sector map (`ddrescue`-style).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RescueMap {
    /// Total byte length of the optical source volume being imaged.
    pub total_bytes: u64,
    /// Cumulative number of bytes successfully read from the disc.
    pub recovered_bytes: u64,
    /// Unreadable sector spans stored as `(start_sector_lba, sector_count)` pairs.
    pub bad_sector_ranges: Vec<(u64, u64)>,
    /// Total number of sector read retries attempted during recovery.
    pub retries_performed: u32,
}

impl RescueMap {
    /// Percentage of total bytes successfully read from the optical disc (`0.0..=100.0`).
    pub fn recovery_rate_percent(&self) -> f64 {
        if self.total_bytes == 0 {
            100.0
        } else {
            ((self.recovered_bytes as f64 / self.total_bytes as f64) * 100.0).clamp(0.0, 100.0)
        }
    }

    /// Total number of unreadable 2048-byte optical sectors that were zero-filled.
    pub fn bad_sector_count(&self) -> u64 {
        self.bad_sector_ranges.iter().map(|(_, count)| *count).sum()
    }

    /// Saves the rescue map to a JSON `.map` sidecar file.
    pub fn save_mapfile(&self, path: &Path) -> Result<()> {
        save_json_file(path, self)
    }

    /// Loads an existing rescue map from disk.
    pub fn load_mapfile(path: &Path) -> Option<Self> {
        load_json_file(path)
    }
}

/// `ddrescue`-style 2-pass optical sector recovery engine.
///
/// Pass 1 reads sequentially in large multi-sector chunks (256 KiB) without unnecessary seeks,
/// automatically stepping down to single 2048-byte sector reads only when an I/O error occurs.
/// Pass 2 retries each bad sector up to `max_retries` times and patches salvaged sectors in-place.
pub fn rescue_sectors_with_progress<R: Read + Seek, W: Write + Seek, F: FnMut(f64, f64, u64)>(
    mut reader: R,
    mut writer: W,
    total_bytes_hint: Option<u64>,
    max_retries: u32,
    cancel_flag: Option<&Arc<AtomicBool>>,
    mut progress_cb: F,
) -> Result<RescueMap> {
    const CHUNK_SECTORS: usize = 128; // 256 KiB sequential reads
    const CHUNK_BYTES: usize = OPTICAL_SECTOR_SIZE * CHUNK_SECTORS;

    let mut chunk_buf = vec![0u8; CHUNK_BYTES];
    let mut sector_buf = [0u8; OPTICAL_SECTOR_SIZE];
    let zero_sector = [0u8; OPTICAL_SECTOR_SIZE];
    let mut current_offset = 0u64;
    let mut recovered_bytes = 0u64;
    let mut bad_sectors: Vec<u64> = Vec::new();
    let mut tracker = SectorProgressTracker::new(total_bytes_hint);

    // Ensure reader starts at offset 0 once; avoid per-sector seeks on the healthy fast path.
    let _ = reader.seek(SeekFrom::Start(0));

    loop {
        check_cancelled(cancel_flag, "ISO rescue process")?;

        let remaining = total_bytes_hint.map(|limit| limit.saturating_sub(current_offset));
        if remaining == Some(0) {
            break;
        }
        let to_read = remaining
            .map(|r| (r as usize).min(CHUNK_BYTES))
            .unwrap_or(CHUNK_BYTES);
        if to_read == 0 {
            break;
        }

        match reader.read(&mut chunk_buf[..to_read]) {
            Ok(0) => break,
            Ok(n) => {
                writer.write_all(&chunk_buf[..n])?;
                current_offset += n as u64;
                recovered_bytes += n as u64;
            }
            Err(_) => {
                // Step down to single-sector recovery across the failing window so one bad
                // sector does not discard the surrounding healthy sectors.
                let window_end = match total_bytes_hint {
                    Some(limit) => (current_offset + to_read as u64).min(limit),
                    None => current_offset + to_read as u64,
                };
                while current_offset < window_end {
                    check_cancelled(cancel_flag, "ISO rescue process")?;
                    let step = ((window_end - current_offset) as usize).min(OPTICAL_SECTOR_SIZE);
                    if reader.seek(SeekFrom::Start(current_offset)).is_err() {
                        bad_sectors.push(current_offset / (OPTICAL_SECTOR_SIZE as u64));
                        writer.write_all(&zero_sector[..step])?;
                        current_offset += step as u64;
                        continue;
                    }
                    match reader.read(&mut sector_buf[..step]) {
                        Ok(0) => break,
                        Ok(n) => {
                            writer.write_all(&sector_buf[..n])?;
                            current_offset += n as u64;
                            recovered_bytes += n as u64;
                        }
                        Err(_) => {
                            bad_sectors.push(current_offset / (OPTICAL_SECTOR_SIZE as u64));
                            writer.write_all(&zero_sector[..step])?;
                            current_offset += step as u64;
                        }
                    }
                }
                // Re-align reader to current_offset for the next fast-path chunk.
                let _ = reader.seek(SeekFrom::Start(current_offset));
            }
        }

        tracker.maybe_report(current_offset, &mut progress_cb);
    }

    let mut retries_performed = 0u32;
    let mut remaining_bad_sectors = Vec::new();

    for sector_idx in bad_sectors {
        let byte_off = sector_idx * (OPTICAL_SECTOR_SIZE as u64);
        let mut salvaged = false;

        for _ in 0..max_retries {
            check_cancelled(cancel_flag, "ISO rescue process")?;
            retries_performed += 1;
            if reader.seek(SeekFrom::Start(byte_off)).is_ok()
                && let Ok(n) = reader.read(&mut sector_buf)
                && n == OPTICAL_SECTOR_SIZE
                && writer.seek(SeekFrom::Start(byte_off)).is_ok()
                && writer.write_all(&sector_buf).is_ok()
            {
                recovered_bytes += OPTICAL_SECTOR_SIZE as u64;
                salvaged = true;
                break;
            }
        }

        if !salvaged {
            remaining_bad_sectors.push(sector_idx);
        }
    }

    writer.flush()?;

    let mut bad_sector_ranges: Vec<(u64, u64)> = Vec::new();
    for sec in remaining_bad_sectors {
        if let Some(last) = bad_sector_ranges.last_mut()
            && last.0 + last.1 == sec
        {
            last.1 += 1;
        } else {
            bad_sector_ranges.push((sec, 1));
        }
    }

    Ok(RescueMap {
        total_bytes: current_offset,
        recovered_bytes,
        bad_sector_ranges,
        retries_performed,
    })
}

/// Resolves the raw device path or filesystem directory for the optical drive.
pub fn resolve_raw_optical_source(input: &str) -> (PathBuf, bool) {
    let trimmed = input.trim();

    #[cfg(target_os = "windows")]
    {
        let is_drive_root = (trimmed.len() <= 3 && trimmed.chars().nth(1) == Some(':'))
            || trimmed.starts_with(r"\\.\");

        if !is_drive_root {
            let path = PathBuf::from(trimmed);
            let is_dir = path.is_dir();
            return (path, is_dir);
        }

        let device_path =
            PathBuf::from(crate::infrastructure::system::win32::format_raw_device_path(trimmed));
        (device_path, false)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let path = PathBuf::from(trimmed);
        let is_dir = path.is_dir();
        (path, is_dir)
    }
}

/// Packages a directory tree containing `VIDEO_TS` into an ISO using platform-native utilities.
pub fn dump_directory_to_iso(
    dir_path: &Path,
    output_iso_path: &Path,
    volume_label: Option<&str>,
) -> Result<u64> {
    let clean_label: String = volume_label
        .unwrap_or("DVD_DISC")
        .chars()
        .filter(|c| !c.is_control() && *c != '\0')
        .take(32)
        .collect();
    let label = if clean_label.trim().is_empty() || clean_label.starts_with('-') {
        "DVD_DISC"
    } else {
        clean_label.as_str()
    };

    #[cfg(target_os = "windows")]
    {
        let ps_script = "\
            $fsi = New-Object -ComObject IMAPI2FS.MsftFileSystemImage; \
            $fsi.FileSystemsToCreate = 3; \
            $fsi.VolumeName = $env:DVD_RIPPER_VOL; \
            $fsi.Root.AddTree($env:DVD_RIPPER_DIR, $false); \
            $iso = $fsi.CreateResultImage(); \
            $stream = $iso.ImageStream; \
            $out = [System.IO.File]::Create($env:DVD_RIPPER_OUT); \
            try { \
                $buf = New-Object byte[] 65536; \
                while (($read = $stream.Read($buf, 0, $buf.Length)) -gt 0) { $out.Write($buf, 0, $read) } \
            } finally { $out.Dispose() }";

        let ps_exe = crate::infrastructure::system::win32::resolve_system32_tool("powershell.exe");
        let mut cmd = std::process::Command::new(ps_exe);
        crate::infrastructure::system::configure_silent_command(&mut cmd);
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", ps_script])
            .env("DVD_RIPPER_VOL", label)
            .env("DVD_RIPPER_DIR", dir_path)
            .env("DVD_RIPPER_OUT", output_iso_path);
        let output = crate::infrastructure::system::run_command_with_timeout(
            cmd,
            std::time::Duration::from_secs(3600),
            256 * 1024,
        )?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow!("IMAPI2 ISO creation failed: {}", stderr));
        }
    }

    #[cfg(target_os = "macos")]
    {
        let safe_dir =
            crate::infrastructure::system::sanitize_cli_path_arg(&dir_path.to_string_lossy());
        let safe_out = crate::infrastructure::system::sanitize_cli_path_arg(
            &output_iso_path.to_string_lossy(),
        );
        let mut cmd = std::process::Command::new("hdiutil");
        cmd.args([
            "makehybrid",
            "-iso",
            "-joliet",
            "-default-volume-name",
            label,
            "-o",
        ])
        .arg(&safe_out)
        .arg(&safe_dir);
        let out = crate::infrastructure::system::run_command_with_timeout(
            cmd,
            std::time::Duration::from_secs(3600),
            256 * 1024,
        )?;
        if !out.status.success() {
            return Err(anyhow!(
                "hdiutil ISO creation failed with status {:?}",
                out.status
            ));
        }
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let program = ["genisoimage", "mkisofs", "xorriso"]
            .into_iter()
            .find(|bin| crate::infrastructure::system::command_exists(bin))
            .ok_or_else(|| {
                anyhow!(
                    "No ISO generation utility found (install genisoimage, mkisofs, or xorriso)."
                )
            })?;

        let safe_dir =
            crate::infrastructure::system::sanitize_cli_path_arg(&dir_path.to_string_lossy());
        let safe_out = crate::infrastructure::system::sanitize_cli_path_arg(
            &output_iso_path.to_string_lossy(),
        );
        let run_mkisofs = |mode_args: &[&str]| -> Result<std::process::ExitStatus> {
            let mut cmd = std::process::Command::new(program);
            if program == "xorriso" {
                cmd.args(["-as", "mkisofs"]);
            }
            cmd.args(mode_args)
                .args(["-V", label, "-o"])
                .arg(&safe_out)
                .arg(&safe_dir);
            Ok(crate::infrastructure::system::run_command_with_timeout(
                cmd,
                std::time::Duration::from_secs(3600),
                256 * 1024,
            )?
            .status)
        };

        let status = run_mkisofs(&["-dvd-video"])?;
        if !status.success() {
            let fb_status = run_mkisofs(&["-r", "-J"])?;
            if !fb_status.success() {
                return Err(anyhow!(
                    "{} ISO creation failed with exit code {:?}",
                    program,
                    fb_status
                ));
            }
        }
    }

    Ok(std::fs::metadata(output_iso_path)
        .map(|m| m.len())
        .unwrap_or(0))
}

fn run_directory_iso_fallback(
    fallback_dir: &Path,
    output_iso_path: &Path,
    volume_label: Option<&str>,
    log_msg: String,
    progress_tx: Option<&Sender<ProgressEvent>>,
) -> Result<u64> {
    if let Some(tx) = progress_tx {
        let _ = tx.send(ProgressEvent::Log(log_msg));
    }
    let total = dump_directory_to_iso(fallback_dir, output_iso_path, volume_label)?;
    if let Some(tx) = progress_tx {
        let _ = tx.send(ProgressEvent::Success(output_iso_path.to_path_buf()));
    }
    Ok(total)
}

/// Dumps a 1:1 bit-for-bit ISO image from the target optical drive to `output_iso_path`.
pub fn dump_disc_to_iso(
    input_drive: &str,
    output_iso_path: &Path,
    volume_label: Option<&str>,
    cancel_flag: Option<&Arc<AtomicBool>>,
    progress_tx: Option<&Sender<ProgressEvent>>,
) -> Result<u64> {
    ensure_parent_dir(output_iso_path)?;
    let (raw_dev, is_dir_fallback) = resolve_raw_optical_source(input_drive);

    if let Some(tx) = progress_tx {
        let _ = tx.send(ProgressEvent::Log(format!(
            "Starting 1:1 Archival ISO Dump from '{}' to '{}'...",
            input_drive,
            output_iso_path.display()
        )));
    }

    if is_dir_fallback || raw_dev.is_dir() {
        let fallback_dir = normalize_dvd_path(input_drive);
        return run_directory_iso_fallback(
            &fallback_dir,
            output_iso_path,
            volume_label,
            format!(
                "Optical source is a directory tree ('{}'); using filesystem image builder...",
                fallback_dir.display()
            ),
            progress_tx,
        );
    }

    let open_result = {
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
                .open(&raw_dev)
        }
        #[cfg(not(target_os = "windows"))]
        {
            File::open(&raw_dev)
        }
    };

    match open_result {
        Ok(mut dev_file) => {
            let total_size_hint = probe_iso_disc_size(&mut dev_file);
            let _ = dev_file.seek(SeekFrom::Start(0));

            let reader = BufReader::with_capacity(1024 * 1024, dev_file);
            let writer = BufWriter::with_capacity(1024 * 1024, File::create(output_iso_path)?);
            let mapfile_path = output_iso_path.with_extension("iso.map");

            let rescue_map = rescue_sectors_with_progress(
                reader,
                writer,
                total_size_hint,
                2,
                cancel_flag,
                |pct, mbps, bytes| {
                    if let Some(tx) = progress_tx {
                        let _ = tx.send(ProgressEvent::Progress {
                            percent: pct,
                            fps: format!("{:.1} MB/s", mbps),
                            speed: format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0)),
                        });
                    }
                },
            )?;

            if !rescue_map.bad_sector_ranges.is_empty() {
                let save_note = match rescue_map.save_mapfile(&mapfile_path) {
                    Ok(()) => format!("rescue map saved to '{}'", mapfile_path.display()),
                    Err(e) => format!(
                        "failed to save rescue map '{}': {}",
                        mapfile_path.display(),
                        e
                    ),
                };
                if let Some(tx) = progress_tx {
                    let _ = tx.send(ProgressEvent::Log(format!(
                        "ddrescue Sector Recovery: {:.2}% clean ({} bad sector ranges zero-filled; {}).",
                        rescue_map.recovery_rate_percent(),
                        rescue_map.bad_sector_ranges.len(),
                        save_note
                    )));
                }
            }

            if let Some(tx) = progress_tx {
                let _ = tx.send(ProgressEvent::Success(output_iso_path.to_path_buf()));
            }
            Ok(rescue_map.total_bytes)
        }
        Err(raw_err) => {
            let fallback_dir = normalize_dvd_path(input_drive);
            if is_dir_fallback || fallback_dir.is_dir() {
                run_directory_iso_fallback(
                    &fallback_dir,
                    output_iso_path,
                    volume_label,
                    format!(
                        "Direct raw sector access unavailable ({}); using filesystem image builder fallback...",
                        raw_err
                    ),
                    progress_tx,
                )
            } else {
                Err(anyhow!(
                    "Failed to open optical drive '{}' for sector reading: {}",
                    raw_dev.display(),
                    raw_err
                ))
            }
        }
    }
}

/// Production optical sector-by-sector ISO archiver with multi-pass `ddrescue` bad-sector recovery.
#[derive(Debug, Default, Clone)]
pub struct SystemIsoArchiver;

impl SystemIsoArchiver {
    /// Creates a new `SystemIsoArchiver` instance.
    pub fn new() -> Self {
        Self
    }
}

impl IsoArchiver for SystemIsoArchiver {
    fn dump_disc_to_iso(
        &self,
        source_dvd: &Path,
        output_path: &Path,
        volume_label: Option<&str>,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<u64> {
        let src_str = source_dvd.to_string_lossy().to_string();
        let out_path = output_path.to_path_buf();
        let label = volume_label.map(|s| s.to_string());

        crate::infrastructure::pipeline::run_with_progress_bridge(observer, "ISO dump", move |tx| {
            dump_disc_to_iso(
                &src_str,
                &out_path,
                label.as_deref(),
                cancel_flag.as_ref(),
                tx.as_ref(),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn test_probe_iso_disc_size_and_copy_cancel() {
        let mut mock_data = vec![0u8; 32768 + 2048];
        mock_data[32768] = 1;
        mock_data[32769..32774].copy_from_slice(b"CD001");
        mock_data[32768 + 80..32768 + 84].copy_from_slice(&2_000_000u32.to_le_bytes());
        mock_data[32768 + 128..32768 + 130].copy_from_slice(&2048u16.to_le_bytes());

        let mut cursor = Cursor::new(mock_data);
        assert_eq!(probe_iso_disc_size(&mut cursor), Some(2_000_000 * 2048));

        let cancel = Arc::new(AtomicBool::new(true));
        let res = copy_sectors_with_progress(
            Cursor::new(vec![0xAAu8; 1024]),
            Cursor::new(Vec::new()),
            Some(1024),
            Some(&cancel),
            |_, _, _| {},
        );
        assert!(res.is_err());

        let clean = rescue_sectors_with_progress(
            Cursor::new(vec![0x55u8; OPTICAL_SECTOR_SIZE * 4]),
            Cursor::new(Vec::new()),
            Some((OPTICAL_SECTOR_SIZE * 4) as u64),
            2,
            None,
            |_, _, _| {},
        )
        .unwrap();
        assert_eq!(clean.bad_sector_count(), 0);
        assert!((clean.recovery_rate_percent() - 100.0).abs() < 0.01);
    }
}
