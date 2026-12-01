//! MakeMKV CLI (`makemkvcon`) Transcoder adapter implementing the domain `Transcoder` port.
//!
//! Executes `makemkvcon` in robot mode (`-r --progress=-same`) for lossless `.mkv` remuxing
//! with hardware-level optical decryption (AACS, BD+, CSS, structural obfuscation).

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow};

use crate::domain::entities::disc::DvdTitleInfo;
use crate::domain::ports::transcoder::{ProgressObserver, TranscodeJob, Transcoder};
use crate::infrastructure::ffmpeg::ChildGuard;

/// Transcoder implementation powered by MakeMKV's `makemkvcon`.
pub struct MakeMkvTranscoder {
    makemkv_path: String,
}

impl MakeMkvTranscoder {
    /// Creates a new `MakeMkvTranscoder`, automatically resolving default paths if necessary.
    pub fn new(makemkv_path: impl Into<String>) -> Self {
        let raw = makemkv_path.into();
        let resolved = Self::resolve_path(&raw);
        Self {
            makemkv_path: resolved,
        }
    }

    /// Resolves the MakeMKV CLI executable path.
    ///
    /// If the configured path is explicitly set to an existing file, it is returned.
    /// If the default executable name ("makemkvcon" / "makemkv" or empty) is used,
    /// it checks whether it is available in system PATH; if not, it automatically searches
    /// well-known standard installation paths (e.g. `C:\Program Files (x86)\MakeMKV\makemkvcon64.exe`).
    pub fn resolve_path(configured_path: &str) -> String {
        let trimmed = configured_path.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("makemkvcon")
            || trimmed.eq_ignore_ascii_case("makemkv")
        {
            if Self::check_binary(trimmed) {
                return trimmed.to_string();
            }
            if let Some(found) = Self::find_installed_makemkv() {
                return found;
            }
            return trimmed.to_string();
        }

        let p = Path::new(trimmed);
        if p.is_file() || Self::check_binary(trimmed) {
            return trimmed.to_string();
        }

        trimmed.to_string()
    }

    /// Searches well-known operating system default installation directories for MakeMKV.
    pub fn find_installed_makemkv() -> Option<String> {
        let mut candidates = Vec::new();

        #[cfg(target_os = "windows")]
        {
            if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
                candidates.push(format!(r"{}\MakeMKV\makemkvcon64.exe", pf86));
                candidates.push(format!(r"{}\MakeMKV\makemkvcon.exe", pf86));
            }
            if let Ok(pf) = std::env::var("ProgramFiles") {
                candidates.push(format!(r"{}\MakeMKV\makemkvcon64.exe", pf));
                candidates.push(format!(r"{}\MakeMKV\makemkvcon.exe", pf));
            }
            candidates.push(r"C:\Program Files (x86)\MakeMKV\makemkvcon64.exe".to_string());
            candidates.push(r"C:\Program Files (x86)\MakeMKV\makemkvcon.exe".to_string());
            candidates.push(r"C:\Program Files\MakeMKV\makemkvcon64.exe".to_string());
            candidates.push(r"C:\Program Files\MakeMKV\makemkvcon.exe".to_string());
        }

        #[cfg(target_os = "macos")]
        {
            candidates.push("/Applications/MakeMKV.app/Contents/MacOS/makemkvcon".to_string());
            candidates.push("/usr/local/bin/makemkvcon".to_string());
            candidates.push("/opt/homebrew/bin/makemkvcon".to_string());
        }

        #[cfg(not(target_os = "windows"))]
        {
            candidates.push("/usr/bin/makemkvcon".to_string());
            candidates.push("/usr/local/bin/makemkvcon".to_string());
        }

        candidates
            .into_iter()
            .find(|candidate| Path::new(candidate).is_file())
    }

    /// Internal probe verifying whether a binary path can be executed and responds.
    fn check_binary(path: &str) -> bool {
        let mut cmd = Command::new(path);
        crate::utils::configure_silent_command(&mut cmd);
        cmd.arg("-r")
            .arg("info")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success() || s.code() == Some(1))
            .unwrap_or(false)
    }

    /// Checks whether `makemkvcon` is available in PATH or at the specified executable path.
    pub fn is_available(path: &str) -> bool {
        let resolved = Self::resolve_path(path);
        Self::check_binary(&resolved)
    }

    /// Parses MakeMKV robot progress line:
    /// `PRGV:current,total,max` e.g. `PRGV:32768,65536,65536` -> 50.0%
    /// MakeMKV reports current sub-task progress and overall batch total against a constant
    /// maximum scale (typically 65536). Dividing by `max` produces smooth linear progress,
    /// preventing erratic jumps across operation phases.
    pub fn parse_progress_line(line: &str) -> Option<f64> {
        if !line.starts_with("PRGV:") {
            return None;
        }
        let mut parts = line[5..].split(',');
        let first = parts.next()?.trim().parse::<f64>().ok()?;
        let second = parts.next()?.trim().parse::<f64>().ok()?;
        if let Some(third_str) = parts.next() {
            let max = third_str.trim().parse::<f64>().ok()?;
            if max > 0.0 {
                let val = if first > 0.0 { first } else { second };
                return Some(((val / max) * 100.0).clamp(0.0, 99.9));
            }
        } else if second > 0.0 {
            return Some(((first / second) * 100.0).clamp(0.0, 99.9));
        }
        None
    }

    /// Parses MakeMKV robot operation title lines:
    /// `PRGC:code,id,"name"` or `PRGT:code,id,"name"` e.g. `PRGC:5014,0,"Saving 1 titles"`
    pub fn parse_operation_title(line: &str) -> Option<String> {
        if line.starts_with("PRGC:") || line.starts_with("PRGT:") {
            let start = line.find('"')?;
            let end = line.rfind('"')?;
            if end > start {
                let text = &line[start + 1..end];
                if !text.is_empty() {
                    return Some(text.to_string());
                }
            }
        }
        None
    }

    /// Formats the source DVD/disc path for MakeMKV syntax:
    /// `iso:<path>`, `file:<path>`, `dev:<path>`, or `disc:0`.
    pub fn format_source_arg(source_dvd: &Path) -> String {
        let src_str = source_dvd.to_string_lossy();
        let trimmed_src = src_str.trim();
        if trimmed_src.ends_with(".iso") || trimmed_src.ends_with(".ISO") {
            format!("iso:{}", trimmed_src)
        } else if trimmed_src.contains("VIDEO_TS") || trimmed_src.contains("video_ts") {
            format!("file:{}", trimmed_src)
        } else {
            let clean = trimmed_src.trim_end_matches('\\').trim_end_matches('/');
            if (clean.len() == 2 && clean.ends_with(':')) || clean.starts_with("/dev/") {
                format!("dev:{}", clean)
            } else if clean.starts_with("disc:")
                || clean.starts_with("dev:")
                || clean.starts_with("file:")
                || clean.starts_with("iso:")
            {
                clean.to_string()
            } else if Path::new(clean).is_dir() {
                format!("file:{}", clean)
            } else {
                "disc:0".to_string()
            }
        }
    }

    /// Parses MakeMKV robot info lines (`TINFO:title_idx,attr_id,code,"val"`).
    ///
    /// If any titles have `.mpls` playlists (standard Blu-ray authoring), raw `.m2ts` stream
    /// duplicates are filtered out so each logical episode or feature appears once.
    /// Returns 1-based `DvdTitleInfo` matching dvd-ripper title indexing.
    pub fn parse_makemkv_info_lines(lines: &[String]) -> Vec<DvdTitleInfo> {
        #[derive(Default, Debug)]
        struct RawTitle {
            duration_secs: Option<f64>,
            source_filename: Option<String>,
        }

        let mut raw_titles: std::collections::BTreeMap<u32, RawTitle> =
            std::collections::BTreeMap::new();

        for line in lines {
            if !line.starts_with("TINFO:") {
                continue;
            }
            let rest = &line[6..];
            let mut parts = rest.splitn(4, ',');
            let title_idx_str = match parts.next() {
                Some(s) => s.trim(),
                None => continue,
            };
            let attr_id_str = match parts.next() {
                Some(s) => s.trim(),
                None => continue,
            };
            let _code_str = parts.next();
            let val_raw = match parts.next() {
                Some(s) => s.trim(),
                None => continue,
            };

            let title_idx: u32 = match title_idx_str.parse() {
                Ok(idx) => idx,
                Err(_) => continue,
            };
            let attr_id: u32 = match attr_id_str.parse() {
                Ok(id) => id,
                Err(_) => continue,
            };

            // val_raw is enclosed in quotes, e.g. "0:58:13" or "00800.mpls"
            let val = val_raw.trim_matches('"');

            let entry = raw_titles.entry(title_idx).or_default();
            match attr_id {
                9 => {
                    if let Some(secs) = crate::utils::parse_duration(val) {
                        entry.duration_secs = Some(secs);
                    }
                }
                16 => {
                    entry.source_filename = Some(val.to_string());
                }
                _ => {}
            }
        }

        // If any title comes from an MPLS playlist (standard Blu-ray authoring),
        // filter out raw M2TS stream files which are duplicates of the playlists.
        let has_mpls = raw_titles.values().any(|t| {
            t.source_filename
                .as_deref()
                .map(|f| f.to_lowercase().ends_with(".mpls"))
                .unwrap_or(false)
        });

        let mut result = Vec::new();
        for (idx, title) in raw_titles {
            if let Some(duration) = title.duration_secs {
                if has_mpls {
                    let is_mpls = title
                        .source_filename
                        .as_deref()
                        .map(|f| f.to_lowercase().ends_with(".mpls"))
                        .unwrap_or(false);
                    if !is_mpls {
                        continue;
                    }
                }
                // dvd-ripper titles are 1-based (idx 0 -> title_num 1)
                result.push(DvdTitleInfo {
                    title_num: idx + 1,
                    duration_secs: duration,
                });
            }
        }

        result
    }

    /// Probes disc titles by running `makemkvcon -r info <src>` and parsing the robot outputs.
    pub fn probe_disc_titles(
        makemkv_path: &str,
        source_dvd: &Path,
        cancel_flag: Option<&AtomicBool>,
    ) -> Result<Vec<DvdTitleInfo>> {
        let src_str = source_dvd.to_string_lossy();
        let trimmed = src_str.trim();
        let is_makemkv_uri = trimmed.starts_with("disc:")
            || trimmed.starts_with("dev:")
            || trimmed.starts_with("file:")
            || trimmed.starts_with("iso:");
        if !is_makemkv_uri && !source_dvd.exists() {
            return Err(anyhow!(
                "Optical source path does not exist: {}",
                source_dvd.display()
            ));
        }

        let resolved_path = Self::resolve_path(makemkv_path);
        let src_arg = Self::format_source_arg(source_dvd);

        let mut cmd = Command::new(&resolved_path);
        crate::utils::configure_silent_command(&mut cmd);
        cmd.arg("-r")
            .arg("--messages=-stdout")
            .arg("--progress=-stdout")
            .arg("info")
            .arg(&src_arg);

        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::null());

        let mut child = cmd
            .spawn()
            .with_context(|| format!("Failed to spawn makemkvcon at '{}'", resolved_path))?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("Failed to capture makemkvcon stdout"))?;
        let reader = BufReader::new(stdout);

        let mut output_lines = Vec::new();
        for line_res in reader.lines() {
            if let Some(flag) = cancel_flag
                && flag.load(Ordering::SeqCst)
            {
                let _ = child.kill();
                break;
            }
            if let Ok(line) = line_res {
                output_lines.push(line);
            }
        }
        let _ = child.wait();

        Ok(Self::parse_makemkv_info_lines(&output_lines))
    }
}

/// Convenience standalone function to probe titles using MakeMKV.
pub fn probe_disc_titles_with_makemkv(
    makemkv_path: &str,
    source_dvd: &Path,
    cancel_flag: Option<&AtomicBool>,
) -> Result<Vec<DvdTitleInfo>> {
    MakeMkvTranscoder::probe_disc_titles(makemkv_path, source_dvd, cancel_flag)
}

impl Transcoder for MakeMkvTranscoder {
    fn capabilities(&self) -> crate::domain::ports::EngineCapabilities {
        crate::domain::ports::EngineCapabilities::new("makemkv", false, false, false, true)
    }

    fn transcode(
        &self,
        job: &TranscodeJob,
        observer: Option<&dyn ProgressObserver>,
        cancel_flag: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        let out_dir = job.output_path.parent().unwrap_or(Path::new("."));
        if !out_dir.exists() {
            std::fs::create_dir_all(out_dir)?;
        }

        // Snapshot existing .mkv files in out_dir before running MakeMKV
        let existing_mkvs: std::collections::HashSet<std::path::PathBuf> =
            std::fs::read_dir(out_dir)
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("mkv"))
                            .unwrap_or(false)
                })
                .collect();

        // makemkvcon mkv disc:<id> or dev:<dev> or file:<path> <title_index> <dest_dir>
        let mut cmd = Command::new(&self.makemkv_path);
        crate::utils::configure_silent_command(&mut cmd);

        cmd.arg("-r")
            .arg("--messages=-stdout")
            .arg("--progress=-stdout")
            .arg("mkv");

        let rip_start_time = std::time::SystemTime::now();

        cmd.arg(Self::format_source_arg(job.source_dvd));

        // Title index in makemkv is 0-based for specific title or "all"
        let title_arg = if job.title_number > 0 {
            (job.title_number - 1).to_string()
        } else {
            "all".to_string()
        };
        cmd.arg(title_arg);
        cmd.arg(out_dir);

        if let Some(obs) = observer {
            obs.on_log(&format!(
                "[MakeMKV Engine] Ripping title to directory '{}'...",
                out_dir.display()
            ));
        }

        cmd.stdin(Stdio::null());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::null());

        let raw_child = cmd.spawn().with_context(|| {
            format!(
                "Failed to spawn makemkvcon ('{}'). Ensure MakeMKV is installed.",
                self.makemkv_path
            )
        })?;
        let mut child = ChildGuard::new(raw_child);

        let stdout = child
            .as_mut()
            .stdout
            .take()
            .ok_or_else(|| anyhow!("Failed to capture makemkvcon stdout"))?;
        let reader = BufReader::new(stdout);

        let mut current_phase = "Initializing MakeMKV...".to_string();
        let mut is_saving = false;
        let mut max_saving_pct: f64 = 0.0;

        if let Some(obs) = observer {
            obs.on_progress(0.0, "N/A", &current_phase);
        }

        for line_res in reader.lines() {
            if let Some(ref flag) = cancel_flag
                && flag.load(Ordering::SeqCst)
            {
                let _ = child.as_mut().kill();
                let _ = child.as_mut().wait();
                return Err(anyhow!("MakeMKV operation cancelled by user."));
            }

            if let Ok(line) = line_res {
                if let Some(phase) = Self::parse_operation_title(&line) {
                    if phase.to_lowercase().contains("saving") {
                        is_saving = true;
                    }
                    current_phase = phase;
                    if !is_saving && let Some(obs) = observer {
                        obs.on_progress(0.0, "N/A", &current_phase);
                    }
                } else if line.starts_with("MSG:3007") {
                    current_phase = "Scanning disc structure & decrypting CSS keys...".to_string();
                    if let Some(obs) = observer {
                        obs.on_progress(0.0, "N/A", &current_phase);
                    }
                } else if line.starts_with("MSG:3028") {
                    current_phase = "Analyzing DVD titles...".to_string();
                    if let Some(obs) = observer {
                        obs.on_progress(0.0, "N/A", &current_phase);
                    }
                } else if line.starts_with("MSG:5014") {
                    current_phase = "Saving title to MKV...".to_string();
                    is_saving = true;
                    if let Some(obs) = observer {
                        obs.on_progress(0.0, "N/A", &current_phase);
                    }
                }

                if let Some(pct) = Self::parse_progress_line(&line) {
                    if is_saving {
                        max_saving_pct = max_saving_pct.max(pct);
                        if let Some(obs) = observer {
                            obs.on_progress(max_saving_pct, "N/A", &current_phase);
                        }
                    }
                } else if line.starts_with("MSG:")
                    && let Some(obs) = observer
                {
                    obs.on_log(&format!("[MakeMKV] {}", line));
                }
            }
        }

        let status = child
            .as_mut()
            .wait()
            .context("Failed to wait on makemkvcon process")?;
        child.disarm();

        if !status.success() {
            return Err(anyhow!(
                "makemkvcon exited with non-zero code: {:?}",
                status.code()
            ));
        }

        // MakeMKV outputs title00.mkv, title_t00.mkv, or <DISCLABEL>_t00.mkv into out_dir.
        // Identify newly created .mkv and rename to match job.output_path if specified.
        let dest = if job
            .output_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("mkv"))
            .unwrap_or(false)
        {
            job.output_path.to_path_buf()
        } else {
            job.output_path.with_extension("mkv")
        };

        if let Ok(entries) = std::fs::read_dir(out_dir) {
            let mut candidates: Vec<std::path::PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("mkv"))
                            .unwrap_or(false)
                        && p != &dest
                        && p != job.output_path
                        && (!existing_mkvs.contains(p)
                            || p.metadata()
                                .and_then(|m| m.modified())
                                .map(|t| t >= rip_start_time)
                                .unwrap_or(false))
                })
                .collect();

            // Sort candidates by modification time descending to pick the freshest file
            candidates.sort_by_key(|p| p.metadata().and_then(|m| m.modified()).ok());

            let chosen = candidates.pop().or_else(|| {
                // Secondary fallback scan by typical MakeMKV title prefixes
                if let Ok(fallback_entries) = std::fs::read_dir(out_dir) {
                    for entry in fallback_entries.flatten() {
                        let path = entry.path();
                        if path.is_file()
                            && path
                                .extension()
                                .and_then(|e| e.to_str())
                                .map(|e| e.eq_ignore_ascii_case("mkv"))
                                .unwrap_or(false)
                            && path != dest
                            && path != job.output_path
                            && let Some(file_name) = path.file_name().and_then(|n| n.to_str())
                            && (file_name.starts_with("title")
                                || file_name.starts_with("t0")
                                || file_name.contains("_t"))
                        {
                            return Some(path);
                        }
                    }
                }
                None
            });

            if let Some(target) = chosen {
                // Remove pre-existing dest if present to avoid Windows ERROR_ALREADY_EXISTS
                if dest.exists() {
                    let _ = std::fs::remove_file(&dest);
                }
                // Clean up any stale partial mp4 / temporary file from previous failed attempts
                if job.output_path.exists() && job.output_path != dest {
                    let _ = std::fs::remove_file(job.output_path);
                }
                let tmp_vob = job.output_path.with_extension("native_cells.tmp.vob");
                if tmp_vob.exists() {
                    let _ = std::fs::remove_file(&tmp_vob);
                }

                if let Err(e) = std::fs::rename(&target, &dest) {
                    // Fallback to copy + remove for cross-filesystem moves
                    if let Err(copy_err) =
                        std::fs::copy(&target, &dest).and_then(|_| std::fs::remove_file(&target))
                    {
                        if let Some(obs) = observer {
                            obs.on_log(&format!(
                                "[MakeMKV] Warning: could not move '{}' to '{}': {} / {}",
                                target.display(),
                                dest.display(),
                                e,
                                copy_err
                            ));
                        }
                    } else if let Some(obs) = observer {
                        obs.on_log(&format!("[MakeMKV] Output saved as '{}'", dest.display()));
                    }
                } else if let Some(obs) = observer {
                    obs.on_log(&format!("[MakeMKV] Output saved as '{}'", dest.display()));
                }
            }
        }

        if let Some(obs) = observer {
            obs.on_progress(100.0, "N/A", "Done");
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_makemkv_progress() {
        let line = "PRGV:32768,65536,65536";
        let pct = MakeMkvTranscoder::parse_progress_line(line);
        assert!(pct.is_some());
        assert!((pct.unwrap() - 50.0).abs() < 0.1);

        // MakeMKV sub-step vs overall progress: dividing by max (65536) yields correct pct
        let sub_step = "PRGV:3744,313,65536";
        let pct_sub = MakeMkvTranscoder::parse_progress_line(sub_step);
        assert!(pct_sub.is_some());
        assert!((pct_sub.unwrap() - (3744.0 / 65536.0 * 100.0)).abs() < 0.01);

        let finished = "PRGV:65536,65536,65536";
        let pct_fin = MakeMkvTranscoder::parse_progress_line(finished);
        assert!(pct_fin.is_some());
        assert!((pct_fin.unwrap() - 99.9).abs() < 0.1);

        // Invalid cases
        assert!(MakeMkvTranscoder::parse_progress_line("MSG:5004,0,0").is_none());
        assert!(MakeMkvTranscoder::parse_progress_line("PRGV:").is_none());
        assert!(MakeMkvTranscoder::parse_progress_line("PRGV:abc,def").is_none());
        assert!(MakeMkvTranscoder::parse_progress_line("PRGV:10,0").is_none());
        assert!(MakeMkvTranscoder::parse_progress_line("PRGV:10,0,0").is_none());
    }

    #[test]
    fn test_parse_makemkv_operation_title() {
        assert_eq!(
            MakeMkvTranscoder::parse_operation_title("PRGC:5018,0,\"Scanning CD-ROM devices\""),
            Some("Scanning CD-ROM devices".to_string())
        );
        assert_eq!(
            MakeMkvTranscoder::parse_operation_title("PRGT:3404,0,\"Opening Blu-ray disc\""),
            Some("Opening Blu-ray disc".to_string())
        );
        assert_eq!(
            MakeMkvTranscoder::parse_operation_title("PRGC:5014,0,\"Saving 1 titles\""),
            Some("Saving 1 titles".to_string())
        );
        assert_eq!(
            MakeMkvTranscoder::parse_operation_title("MSG:1005,0,1,\"MakeMKV v2.0.0 started\""),
            None
        );
    }

    #[test]
    fn test_makemkv_is_available_nonexistent() {
        assert!(!MakeMkvTranscoder::is_available(
            "nonexistent_makemkvcon_xyz_1234"
        ));
    }

    #[test]
    fn test_makemkv_transcode_nonexistent_binary() {
        let transcoder = MakeMkvTranscoder::new("nonexistent_makemkvcon_xyz_1234");
        let tmp = std::env::temp_dir().join(format!("mmkv_test_{}", std::process::id()));
        let out_file = tmp.join("out.mkv");
        let job = TranscodeJob {
            source_dvd: Path::new("D:\\"),
            output_path: &out_file,
            title_number: 1,
            display_title: "Title 1",
            expected_duration_secs: Some(3600.0),
        };

        let res = transcoder.transcode(&job, None, None);
        assert!(res.is_err());
        assert!(
            res.unwrap_err()
                .to_string()
                .contains("Failed to spawn makemkvcon")
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_makemkv_transcode_iso_source_arg() {
        let transcoder = MakeMkvTranscoder::new("nonexistent_makemkvcon_xyz_1234");
        let tmp = std::env::temp_dir().join(format!("mmkv_iso_test_{}", std::process::id()));
        let out_file = tmp.join("out.mkv");
        let job = TranscodeJob {
            source_dvd: Path::new("C:\\movies\\sample.iso"),
            output_path: &out_file,
            title_number: 0,
            display_title: "Main",
            expected_duration_secs: None,
        };

        let res = transcoder.transcode(&job, None, None);
        assert!(res.is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_format_source_arg() {
        assert_eq!(
            MakeMkvTranscoder::format_source_arg(Path::new("D:")),
            "dev:D:"
        );
        assert_eq!(
            MakeMkvTranscoder::format_source_arg(Path::new("D:\\")),
            "dev:D:"
        );
        assert_eq!(
            MakeMkvTranscoder::format_source_arg(Path::new("disc:0")),
            "disc:0"
        );
        assert_eq!(
            MakeMkvTranscoder::format_source_arg(Path::new("C:\\rips\\movie.iso")),
            "iso:C:\\rips\\movie.iso"
        );
    }

    #[test]
    fn test_parse_makemkv_info_lines_bluray_filtering() {
        let lines = vec![
            "TINFO:0,9,0,\"0:04:05\"".to_string(),
            "TINFO:0,16,0,\"00009.mpls\"".to_string(),
            "TINFO:1,9,0,\"0:58:13\"".to_string(),
            "TINFO:1,16,0,\"00800.mpls\"".to_string(),
            "TINFO:2,9,0,\"0:25:02\"".to_string(),
            "TINFO:2,16,0,\"00270.mpls\"".to_string(),
            "TINFO:3,9,0,\"0:52:34\"".to_string(),
            "TINFO:3,16,0,\"00801.mpls\"".to_string(),
            // Raw stream duplicate of title 1
            "TINFO:6,9,0,\"0:58:13\"".to_string(),
            "TINFO:6,16,0,\"00045.m2ts\"".to_string(),
            // Raw stream duplicate of title 3
            "TINFO:9,9,0,\"0:52:34\"".to_string(),
            "TINFO:9,16,0,\"00074.m2ts\"".to_string(),
        ];

        let titles = MakeMkvTranscoder::parse_makemkv_info_lines(&lines);
        // Should only retain the 4 MPLS titles, discarding raw M2TS duplicates
        assert_eq!(titles.len(), 4);
        assert_eq!(titles[0].title_num, 1); // 00009.mpls
        assert_eq!(titles[0].duration_secs, 245.0);
        assert_eq!(titles[1].title_num, 2); // 00800.mpls (Ep 1)
        assert_eq!(titles[1].duration_secs, 3493.0);
        assert_eq!(titles[2].title_num, 3); // 00270.mpls (Bonus)
        assert_eq!(titles[2].duration_secs, 1502.0);
        assert_eq!(titles[3].title_num, 4); // 00801.mpls (Ep 2)
        assert_eq!(titles[3].duration_secs, 3154.0);
    }
}
