//! Binary DVD-Video IFO (`VIDEO_TS.IFO` and `VTS_xx_0.IFO`) structure parser.
//!
//! Provides sub-10ms inspection of DVD titles, Program Chain (`VTS_PGCITI`) durations,
//! `VTS_PTT_SRPT` title-to-PGC mappings, cell playback sector topologies (`C_PBIT`),
//! and audio/subtitle/chapter metadata without spawning FFmpeg subprocesses.

use std::path::{Path, PathBuf};

use crate::domain::entities::disc::{
    AudioStreamInfo, Chapter, DvdTitleInfo, SubtitleStreamInfo, TitleStreamDetails,
    format_channel_layout,
};
use crate::domain::heuristics::TitleCellTopology;

/// Single title record from `VIDEO_TS.IFO`'s `TT_SRPT` (Video Manager Title Search Pointer Table).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VmgTitleEntry {
    /// Number of camera angles available for this title.
    pub angle_count: u8,
    /// Number of chapters (parts-of-title / PTTs) in this title.
    pub num_chapters: u16,
    /// Video Title Set number (`VTSN`, 1-based) containing this title.
    pub vtsn: u8,
    /// Title number within its Video Title Set (`VTS_TTN`, 1-based).
    pub vts_ttn: u8,
}

/// Maximum allowed size of a single DVD-Video `.IFO`/`.BUP` binary table (4 MiB).
pub const MAX_IFO_FILE_BYTES: usize = 4 * 1024 * 1024;

/// Decodes a 3-byte DVD-Video BCD playback duration `(hours, minutes, seconds)` into seconds.
/// Invalid non-BCD nibbles (`> 9`) are clamped to `9` to defend against malformed disc tables.
pub fn decode_bcd_duration_secs(h_bcd: u8, m_bcd: u8, s_bcd: u8) -> f64 {
    let decode_bcd = |b: u8| -> u32 {
        let hi = ((b >> 4) & 0x0F).min(9) as u32;
        let lo = (b & 0x0F).min(9) as u32;
        hi * 10 + lo
    };
    let h = decode_bcd(h_bcd) as f64;
    let m = decode_bcd(m_bcd).min(59) as f64;
    let s = decode_bcd(s_bcd).min(59) as f64;
    h * 3600.0 + m * 60.0 + s
}

/// Parses `VIDEO_TS.IFO` (`TT_SRPT` at `0xC4..0xC8`) into its ordered list of title entries.
pub fn parse_vmg_title_table(data: &[u8]) -> Option<Vec<VmgTitleEntry>> {
    if data.len() < 0xC8 {
        return None;
    }
    let sector_offset = u32::from_be_bytes([data[0xC4], data[0xC5], data[0xC6], data[0xC7]]);
    let byte_offset = (sector_offset as usize).checked_mul(2048)?;
    let header_end = byte_offset.checked_add(8)?;
    if header_end > data.len() {
        return None;
    }
    let nr_titles = u16::from_be_bytes([data[byte_offset], data[byte_offset + 1]]) as usize;
    let table_bytes = nr_titles.checked_mul(12)?;
    let table_end = header_end.checked_add(table_bytes)?;
    if nr_titles == 0 || table_end > data.len() {
        return None;
    }
    let mut entries = Vec::with_capacity(nr_titles);
    for t in 0..nr_titles {
        let entry_off = header_end + t * 12;
        entries.push(VmgTitleEntry {
            angle_count: data[entry_off + 1].max(1),
            num_chapters: u16::from_be_bytes([data[entry_off + 2], data[entry_off + 3]]),
            vtsn: data[entry_off + 6],
            vts_ttn: data[entry_off + 7],
        });
    }
    Some(entries)
}

/// Resolves a 1-based VTS title number (`vts_ttn`) to `(pgcn, pgc_byte_offset)` inside `VTS_xx_0.IFO`.
pub fn resolve_pgc_offset(vts_data: &[u8], vts_ttn: u8) -> Option<(usize, usize)> {
    if vts_ttn == 0 || vts_data.len() <= 0xCF {
        return None;
    }
    let pgciti_sec = u32::from_be_bytes([
        vts_data[0xCC],
        vts_data[0xCD],
        vts_data[0xCE],
        vts_data[0xCF],
    ]);
    let pgciti_off = (pgciti_sec as usize).checked_mul(2048)?;
    let pgcn = resolve_vts_ttn_to_pgcn(vts_data, vts_ttn);
    let table_end = pgciti_off
        .checked_add(8)?
        .checked_add(pgcn.checked_mul(8)?)?;
    if pgcn == 0 || table_end > vts_data.len() {
        return None;
    }
    let pgc_entry_off = pgciti_off + 8 + (pgcn - 1) * 8;
    let pgc_start_rel = u32::from_be_bytes([
        vts_data[pgc_entry_off + 4],
        vts_data[pgc_entry_off + 5],
        vts_data[pgc_entry_off + 6],
        vts_data[pgc_entry_off + 7],
    ]);
    let pgc_off = pgciti_off.checked_add(pgc_start_rel as usize)?;
    Some((pgcn, pgc_off))
}

/// Extracts `(first_sector, last_sector)` spans from a Program Chain's Cell Playback Table (`C_PBIT`).
pub fn parse_pgc_cells(vts_data: &[u8], pgc_off: usize) -> Option<Vec<(u32, u32)>> {
    if pgc_off.checked_add(0xEC)? > vts_data.len() {
        return None;
    }
    let nr_cells = vts_data[pgc_off + 3] as usize;
    let c_pbit_rel =
        u16::from_be_bytes([vts_data[pgc_off + 0xE8], vts_data[pgc_off + 0xE9]]) as usize;
    let c_pbit_off = pgc_off.checked_add(c_pbit_rel)?;
    let table_end = c_pbit_off.checked_add(nr_cells.checked_mul(24)?)?;
    if c_pbit_rel == 0 || nr_cells == 0 || table_end > vts_data.len() {
        return None;
    }
    let mut cells = Vec::with_capacity(nr_cells);
    for c in 0..nr_cells {
        let c_off = c_pbit_off + c * 24;
        let first_sec = u32::from_be_bytes([
            vts_data[c_off + 8],
            vts_data[c_off + 9],
            vts_data[c_off + 10],
            vts_data[c_off + 11],
        ]);
        let last_sec = u32::from_be_bytes([
            vts_data[c_off + 16],
            vts_data[c_off + 17],
            vts_data[c_off + 18],
            vts_data[c_off + 19],
        ]);
        cells.push((first_sec, last_sec));
    }
    Some(cells)
}

/// Finds and reads the binary contents of `VTS_xx_0.IFO` (or `.BUP`), checking `preferred_dir` first.
pub fn find_vts_ifo_data(
    preferred_dir: Option<&Path>,
    dvd_path: &Path,
    vtsn: u8,
) -> Option<Vec<u8>> {
    let base_vts = format!("VTS_{:02}_0", vtsn);
    preferred_dir
        .and_then(|dir| find_dvd_table_data(dir, &base_vts))
        .or_else(|| find_dvd_table_data(dvd_path, &base_vts))
        .map(|(_, data)| data)
        .filter(|d| d.len() > 0xCF)
}

/// Resolves a 1-based VTS title number (`vts_ttn`) to its 1-based Program Chain Number (`pgcn`)
/// via the `VTS_PTT_SRPT` table (sector pointer at `0xC8..0xCC` in `VTS_xx_0.IFO`).
/// Falls back to `vts_ttn as usize` if `VTS_PTT_SRPT` is absent or out of bounds.
pub fn resolve_vts_ttn_to_pgcn(vts_data: &[u8], vts_ttn: u8) -> usize {
    let fallback = (vts_ttn as usize).max(1);
    if vts_ttn == 0 || vts_data.len() < 0xCC {
        return fallback;
    }
    let ptt_srpt_sec = u32::from_be_bytes([
        vts_data[0xC8],
        vts_data[0xC9],
        vts_data[0xCA],
        vts_data[0xCB],
    ]) as usize;
    if ptt_srpt_sec == 0 {
        return fallback;
    }
    let Some(ptt_srpt_off) = ptt_srpt_sec.checked_mul(2048) else {
        return fallback;
    };
    let Some(header_end) = ptt_srpt_off.checked_add(8) else {
        return fallback;
    };
    if header_end > vts_data.len() {
        return fallback;
    }
    let nr_ttu = u16::from_be_bytes([vts_data[ptt_srpt_off], vts_data[ptt_srpt_off + 1]]) as usize;
    let ttn_idx = (vts_ttn as usize).saturating_sub(1);
    let Some(table_end) = nr_ttu
        .checked_mul(4)
        .and_then(|n| header_end.checked_add(n))
    else {
        return fallback;
    };
    if nr_ttu == 0 || ttn_idx >= nr_ttu || table_end > vts_data.len() {
        return fallback;
    }
    let ptr_off = header_end + ttn_idx * 4;
    let ttu_rel = u32::from_be_bytes([
        vts_data[ptr_off],
        vts_data[ptr_off + 1],
        vts_data[ptr_off + 2],
        vts_data[ptr_off + 3],
    ]) as usize;
    let Some(first_ptt_off) = ptt_srpt_off.checked_add(ttu_rel) else {
        return fallback;
    };
    let Some(ptt_end) = first_ptt_off.checked_add(4) else {
        return fallback;
    };
    if ttu_rel < 8 || ptt_end > vts_data.len() {
        return fallback;
    }
    let pgcn = u16::from_be_bytes([vts_data[first_ptt_off], vts_data[first_ptt_off + 1]]) as usize;
    if pgcn == 0 { fallback } else { pgcn }
}

/// Finds and reads the binary contents of an IFO table (or its backup .BUP table).
pub fn find_dvd_table_data(dvd_path: &Path, base_name: &str) -> Option<(PathBuf, Vec<u8>)> {
    let subdirs = [
        dvd_path.join("VIDEO_TS"),
        dvd_path.join("video_ts"),
        dvd_path.to_path_buf(),
    ];
    let file_variants = [
        format!("{}.IFO", base_name),
        format!("{}.BUP", base_name),
        format!("{}.ifo", base_name.to_lowercase()),
        format!("{}.bup", base_name.to_lowercase()),
        format!("{}.ifo", base_name),
        format!("{}.bup", base_name),
    ];

    for dir in &subdirs {
        for name in &file_variants {
            let p = dir.join(name);
            if let Ok(data) =
                crate::infrastructure::storage::fs_util::read_file_capped(&p, MAX_IFO_FILE_BYTES)
                && data.len() >= 0xC8
            {
                return Some((p, data));
            }
        }
    }
    None
}

/// Ultra-fast DVD title probing by directly reading DVD-Video IFO structures (`VIDEO_TS.IFO` and `VTS_xx_0.IFO`).
/// Returns titles and exact durations in <10ms without launching FFmpeg subprocesses.
pub fn probe_dvd_titles_ifo(dvd_path: &Path) -> Option<Vec<DvdTitleInfo>> {
    if let Some((ifo_path, data)) = find_dvd_table_data(dvd_path, "VIDEO_TS")
        && let Some(entries) = parse_vmg_title_table(&data)
    {
        let ifo_dir = ifo_path.parent().unwrap_or(dvd_path);
        let mut vts_cache: std::collections::HashMap<u8, Option<Vec<u8>>> =
            std::collections::HashMap::new();
        let mut titles = Vec::with_capacity(entries.len());

        for (t, entry) in entries.into_iter().enumerate() {
            let mut duration_secs = 0.0;
            let vts_opt = vts_cache
                .entry(entry.vtsn)
                .or_insert_with(|| find_vts_ifo_data(Some(ifo_dir), dvd_path, entry.vtsn));
            if let Some(vts_data) = vts_opt.as_deref()
                && let Some((_, pgc_off)) = resolve_pgc_offset(vts_data, entry.vts_ttn)
                && pgc_off + 8 <= vts_data.len()
            {
                duration_secs = decode_bcd_duration_secs(
                    vts_data[pgc_off + 4],
                    vts_data[pgc_off + 5],
                    vts_data[pgc_off + 6],
                );
            }

            titles.push(DvdTitleInfo {
                title_num: (t + 1) as u32,
                duration_secs,
            });
        }

        return Some(titles);
    }

    // Direct VTS scan fallback if VIDEO_TS.IFO/BUP is corrupt (ARccOS / Sony / Disney copy protection):
    let mut titles = Vec::new();
    for vtsn in 1..=99u8 {
        if let Some(vts_data) = find_vts_ifo_data(None, dvd_path, vtsn) {
            let mut duration_secs = 0.0;
            if let Some((_, pgc_off)) = resolve_pgc_offset(&vts_data, 1)
                && pgc_off + 8 <= vts_data.len()
            {
                duration_secs = decode_bcd_duration_secs(
                    vts_data[pgc_off + 4],
                    vts_data[pgc_off + 5],
                    vts_data[pgc_off + 6],
                );
            }
            titles.push(DvdTitleInfo {
                title_num: vtsn as u32,
                duration_secs,
            });
        } else if vtsn > 1 {
            break;
        }
    }

    if titles.is_empty() {
        None
    } else {
        Some(titles)
    }
}

/// Parses binary `VIDEO_TS.IFO` and `VTS_xx_0.IFO` Cell Playback Tables (`C_PBIT`) to build
/// [`TitleCellTopology`] entries for structural fake-title de-obfuscation.
pub fn probe_dvd_cell_topologies_ifo(dvd_path: &Path) -> Option<Vec<TitleCellTopology>> {
    let (ifo_path, data) = find_dvd_table_data(dvd_path, "VIDEO_TS")?;
    let entries = parse_vmg_title_table(&data)?;

    let ifo_dir = ifo_path.parent().unwrap_or(dvd_path);
    let mut vts_cache: std::collections::HashMap<u8, Option<Vec<u8>>> =
        std::collections::HashMap::new();
    let mut topologies = Vec::with_capacity(entries.len());

    for (t, entry) in entries.into_iter().enumerate() {
        let mut duration_secs = 0.0;
        let mut cell_sectors = Vec::new();

        let vts_opt = vts_cache
            .entry(entry.vtsn)
            .or_insert_with(|| find_vts_ifo_data(Some(ifo_dir), dvd_path, entry.vtsn));
        if let Some(vts_data) = vts_opt.as_deref()
            && let Some((_, pgc_off)) = resolve_pgc_offset(vts_data, entry.vts_ttn)
            && pgc_off + 0xEC <= vts_data.len()
        {
            duration_secs = decode_bcd_duration_secs(
                vts_data[pgc_off + 4],
                vts_data[pgc_off + 5],
                vts_data[pgc_off + 6],
            );
            if let Some(cells) = parse_pgc_cells(vts_data, pgc_off) {
                cell_sectors = cells;
            }
        }

        topologies.push(TitleCellTopology {
            title_num: (t + 1) as u32,
            duration_secs,
            cell_sectors,
            angle_count: entry.angle_count,
        });
    }

    if topologies.is_empty() {
        None
    } else {
        Some(topologies)
    }
}

/// Directly parses binary DVD-Video `VIDEO_TS.IFO` and `VTS_xx_0.IFO` tables to extract deep per-title stream topology:
/// chapters, audio streams (codec, language, channels), subtitle tracks, video aspect/resolution, and camera angles.
pub fn probe_title_details_ifo(dvd_path: &Path, title_num: u32) -> Option<TitleStreamDetails> {
    if title_num == 0 {
        return None;
    }

    let mut vtsn = title_num.clamp(1, 99) as u8;
    let mut vts_ttn = 1u8;
    let mut angles = 1u8;
    let mut num_chapters = 1u32;
    let mut ifo_dir_opt: Option<PathBuf> = None;

    if let Some((ifo_path, data)) = find_dvd_table_data(dvd_path, "VIDEO_TS")
        && let Some(entries) = parse_vmg_title_table(&data)
        && let Some(entry) = (title_num as usize)
            .checked_sub(1)
            .and_then(|idx| entries.get(idx))
    {
        angles = entry.angle_count;
        num_chapters = entry.num_chapters as u32;
        vtsn = entry.vtsn;
        vts_ttn = entry.vts_ttn;
        ifo_dir_opt = ifo_path.parent().map(|p| p.to_path_buf());
    }

    let vts_data = find_vts_ifo_data(ifo_dir_opt.as_deref(), dvd_path, vtsn)?;

    if vts_data.len() < 0x300 {
        return None;
    }

    // 1. Video attributes at 0x200..0x202
    let v_attr0 = vts_data[0x200];
    let is_pal = ((v_attr0 >> 4) & 0x03) == 1;
    let aspect_code = (v_attr0 >> 2) & 0x03;
    let aspect_ratio = Some(if aspect_code == 3 {
        "16:9".to_string()
    } else {
        "4:3".to_string()
    });
    let resolution = Some(if is_pal { (720, 576) } else { (720, 480) });
    let frame_rate = Some(if is_pal {
        "25.00".to_string()
    } else {
        "29.97".to_string()
    });

    // 2. Audio streams at 0x202..0x204 (count) and 0x204.. (8 bytes per stream, up to 8 streams)
    let nr_audio = (u16::from_be_bytes([vts_data[0x202], vts_data[0x203]]) as usize).min(8);
    let mut audio_streams = Vec::with_capacity(nr_audio);
    for a in 0..nr_audio {
        let a_off = 0x204 + a * 8;
        if a_off + 8 > vts_data.len() {
            break;
        }
        let coding_mode = (vts_data[a_off] >> 5) & 0x07;
        let codec = match coding_mode {
            0 => "ac3",
            2 | 3 => "mp2",
            4 => "pcm",
            6 => "dts",
            _ => "ac3",
        }
        .to_string();
        let channels = ((vts_data[a_off + 1] & 0x07) + 1) as u32;
        let lang_bytes = &vts_data[a_off + 2..a_off + 4];
        let language = if lang_bytes.iter().all(|b| b.is_ascii_alphabetic()) {
            String::from_utf8_lossy(lang_bytes).to_lowercase()
        } else {
            "und".to_string()
        };
        let channel_layout = format_channel_layout(channels, false);
        let ext_code = vts_data[a_off + 5];
        let title = match ext_code {
            2 => Some("Visually Impaired".to_string()),
            3 | 4 => Some("Director's Commentary".to_string()),
            _ => None,
        };
        audio_streams.push(AudioStreamInfo {
            stream_index: a as u32,
            codec,
            language,
            channels,
            channel_layout,
            title,
        });
    }

    // 3. Subtitle streams at 0x254..0x256 (count) and 0x256.. (6 bytes per stream, up to 32 streams)
    let nr_subs = (u16::from_be_bytes([vts_data[0x254], vts_data[0x255]]) as usize).min(32);
    let mut subtitle_streams = Vec::with_capacity(nr_subs);
    for s in 0..nr_subs {
        let s_off = 0x256 + s * 6;
        if s_off + 6 > vts_data.len() {
            break;
        }
        let lang_bytes = &vts_data[s_off + 2..s_off + 4];
        let language = if lang_bytes.iter().all(|b| b.is_ascii_alphabetic()) {
            String::from_utf8_lossy(lang_bytes).to_lowercase()
        } else {
            "und".to_string()
        };
        let ext_code = vts_data[s_off + 5];
        let forced = ext_code == 9;
        subtitle_streams.push(SubtitleStreamInfo {
            stream_index: s as u32,
            language,
            format: "dvdsub".to_string(),
            forced,
        });
    }

    // 4. PGC Duration & Chapters
    let mut duration_secs = 0.0;
    let mut chapters = Vec::new();
    if let Some((_, pgc_off)) = resolve_pgc_offset(&vts_data, vts_ttn)
        && pgc_off + 0xEC <= vts_data.len()
    {
        let nr_programs = vts_data[pgc_off + 2] as u32;
        let nr_cells = vts_data[pgc_off + 3] as usize;
        duration_secs = decode_bcd_duration_secs(
            vts_data[pgc_off + 4],
            vts_data[pgc_off + 5],
            vts_data[pgc_off + 6],
        );

        let pg_map_rel =
            u16::from_be_bytes([vts_data[pgc_off + 0xE6], vts_data[pgc_off + 0xE7]]) as usize;
        let c_pbit_rel =
            u16::from_be_bytes([vts_data[pgc_off + 0xE8], vts_data[pgc_off + 0xE9]]) as usize;
        let c_pbit_off = pgc_off + c_pbit_rel;
        if c_pbit_rel > 0 && nr_cells > 0 && c_pbit_off + nr_cells * 24 <= vts_data.len() {
            let mut cell_durations = Vec::with_capacity(nr_cells);
            for c in 0..nr_cells {
                let cell_off = c_pbit_off + c * 24;
                cell_durations.push(decode_bcd_duration_secs(
                    vts_data[cell_off + 4],
                    vts_data[cell_off + 5],
                    vts_data[cell_off + 6],
                ));
            }

            let pg_map_off = pgc_off + pg_map_rel;
            let has_valid_pg_map = pg_map_rel > 0
                && nr_programs > 0
                && pg_map_off + (nr_programs as usize) <= vts_data.len()
                && (0..nr_programs as usize).all(|p| {
                    let start_cell = vts_data[pg_map_off + p] as usize;
                    start_cell >= 1 && start_cell <= nr_cells
                });

            let mut cur_start = 0.0;
            if has_valid_pg_map {
                let prog_count = nr_programs as usize;
                for p in 0..prog_count {
                    let start_cell_idx = (vts_data[pg_map_off + p] as usize) - 1;
                    let end_cell_idx = if p + 1 < prog_count {
                        ((vts_data[pg_map_off + p + 1] as usize) - 1).max(start_cell_idx + 1)
                    } else {
                        nr_cells
                    }
                    .min(nr_cells);
                    let prog_dur: f64 = cell_durations[start_cell_idx..end_cell_idx]
                        .iter()
                        .copied()
                        .sum();
                    if prog_dur > 0.0 {
                        let ch_idx = (chapters.len() + 1) as u32;
                        chapters.push(Chapter {
                            index: ch_idx,
                            start_secs: cur_start,
                            end_secs: cur_start + prog_dur,
                            title: format!("Chapter {:02}", ch_idx),
                        });
                        cur_start += prog_dur;
                    }
                }
            } else {
                for cell_dur in cell_durations {
                    if cell_dur > 0.0 {
                        let ch_idx = (chapters.len() + 1) as u32;
                        chapters.push(Chapter {
                            index: ch_idx,
                            start_secs: cur_start,
                            end_secs: cur_start + cell_dur,
                            title: format!("Chapter {:02}", ch_idx),
                        });
                        cur_start += cell_dur;
                    }
                }
            }
        } else {
            let count = nr_programs.max(num_chapters).max(1);
            let step = if duration_secs > 0.0 {
                duration_secs / (count as f64)
            } else {
                300.0
            };
            for c in 1..=count {
                chapters.push(Chapter {
                    index: c,
                    start_secs: (c - 1) as f64 * step,
                    end_secs: c as f64 * step,
                    title: format!("Chapter {:02}", c),
                });
            }
        }
    }

    Some(TitleStreamDetails {
        title_num,
        duration_secs,
        chapters,
        audio_streams,
        subtitle_streams,
        angles,
        resolution,
        aspect_ratio,
        frame_rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ifo_parser_resolve_vts_ttn_fallbacks() {
        assert_eq!(resolve_vts_ttn_to_pgcn(&[], 0), 1);
        assert_eq!(resolve_vts_ttn_to_pgcn(&[0u8; 10], 2), 2);

        // Valid data length but zero ptt_srpt_sec
        let mut data = vec![0u8; 300];
        assert_eq!(resolve_vts_ttn_to_pgcn(&data, 3), 3);

        // ptt_srpt_sec points past data length
        data[0xC8..0xCC].copy_from_slice(&100u32.to_be_bytes());
        assert_eq!(resolve_vts_ttn_to_pgcn(&data, 4), 4);
    }

    #[test]
    fn test_ifo_parser_probe_nonexistent_paths() {
        let fake_path = Path::new("Z:\\nonexistent_dvd_path_xyz");
        assert!(probe_dvd_titles_ifo(fake_path).is_none());
        assert!(probe_dvd_cell_topologies_ifo(fake_path).is_none());
        assert!(probe_title_details_ifo(fake_path, 0).is_none());
        assert!(probe_title_details_ifo(fake_path, 1).is_none());
    }

    #[test]
    fn test_ifo_parser_synthetic_full_parsing() {
        let tmp = std::env::temp_dir().join(format!("ifo_test_synth_{}", std::process::id()));
        let video_ts = tmp.join("VIDEO_TS");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&video_ts).unwrap();

        // 1. VIDEO_TS.IFO
        let mut vmg = vec![0u8; 4096];
        vmg[0xc4..0xc8].copy_from_slice(&1u32.to_be_bytes());
        vmg[2048..2050].copy_from_slice(&1u16.to_be_bytes()); // 1 title
        let entry = 2048 + 8;
        vmg[entry + 1] = 2; // 2 angles
        vmg[entry + 2] = 0;
        vmg[entry + 3] = 2; // 2 chapters
        vmg[entry + 6] = 1; // VTS 1
        vmg[entry + 7] = 1; // TTN 1
        std::fs::write(video_ts.join("VIDEO_TS.IFO"), &vmg).unwrap();

        // 2. VTS_01_0.IFO
        let mut vts = vec![0u8; 8192];
        // Attributes
        vts[0x200] = 0x10 | 0x0C; // PAL (0x10), 16:9 (0x0C)
        vts[0x202..0x204].copy_from_slice(&1u16.to_be_bytes()); // 1 audio stream
        vts[0x204] = 0x00; // AC3
        vts[0x205] = 5; // 6 channels (5.1)
        vts[0x206] = b'e';
        vts[0x207] = b'n';

        vts[0x254..0x256].copy_from_slice(&1u16.to_be_bytes()); // 1 sub stream
        vts[0x258] = b'e';
        vts[0x259] = b'n';
        vts[0x25B] = 9; // Forced

        // PTT_SRPT at sector 1 (offset 2048)
        vts[0xC8..0xCC].copy_from_slice(&1u32.to_be_bytes());
        let ptt = 2048;
        vts[ptt..ptt + 2].copy_from_slice(&1u16.to_be_bytes());
        vts[ptt + 8..ptt + 12].copy_from_slice(&12u32.to_be_bytes());
        vts[ptt + 12..ptt + 14].copy_from_slice(&1u16.to_be_bytes()); // PGCN 1

        // PGCITI at sector 2 (offset 4096)
        vts[0xCC..0xD0].copy_from_slice(&2u32.to_be_bytes());
        let pgciti = 4096;
        vts[pgciti..pgciti + 2].copy_from_slice(&1u16.to_be_bytes());
        let ptr = pgciti + 8;
        vts[ptr + 4..ptr + 8].copy_from_slice(&16u32.to_be_bytes());
        let pgc = pgciti + 16;
        vts[pgc + 2] = 2; // 2 programs
        vts[pgc + 3] = 2; // 2 cells
        vts[pgc + 4] = 0x01; // 1 hour
        vts[pgc + 5] = 0x30; // 30 mins
        vts[pgc + 6] = 0x00; // 0 secs

        let pg_map_rel: u16 = 0xEC;
        let c_pbit_rel: u16 = 0xF0;
        vts[pgc + 0xE6..pgc + 0xE8].copy_from_slice(&pg_map_rel.to_be_bytes());
        vts[pgc + 0xE8..pgc + 0xEA].copy_from_slice(&c_pbit_rel.to_be_bytes());
        vts[pgc + 0xEC] = 1;
        vts[pgc + 0xED] = 2;

        let c1 = pgc + (c_pbit_rel as usize);
        vts[c1 + 4] = 0x00;
        vts[c1 + 5] = 0x45; // 45 min
        vts[c1 + 6] = 0x00;
        vts[c1 + 8..c1 + 12].copy_from_slice(&100u32.to_be_bytes());
        vts[c1 + 16..c1 + 20].copy_from_slice(&200u32.to_be_bytes());

        let c2 = c1 + 24;
        vts[c2 + 4] = 0x00;
        vts[c2 + 5] = 0x45; // 45 min
        vts[c2 + 6] = 0x00;
        vts[c2 + 8..c2 + 12].copy_from_slice(&201u32.to_be_bytes());
        vts[c2 + 16..c2 + 20].copy_from_slice(&300u32.to_be_bytes());

        std::fs::write(video_ts.join("VTS_01_0.IFO"), &vts).unwrap();

        let titles = probe_dvd_titles_ifo(&tmp).unwrap();
        assert_eq!(titles.len(), 1);
        assert_eq!(titles[0].duration_secs, 5400.0);

        let topologies = probe_dvd_cell_topologies_ifo(&tmp).unwrap();
        assert_eq!(topologies.len(), 1);
        assert_eq!(topologies[0].angle_count, 2);
        assert_eq!(topologies[0].cell_sectors.len(), 2);

        let details = probe_title_details_ifo(&tmp, 1).unwrap();
        assert_eq!(details.title_num, 1);
        assert_eq!(details.duration_secs, 5400.0);
        assert_eq!(details.resolution, Some((720, 576)));
        assert_eq!(details.aspect_ratio.as_deref(), Some("16:9"));
        assert_eq!(details.audio_streams.len(), 1);
        assert_eq!(details.audio_streams[0].codec, "ac3");
        assert_eq!(details.subtitle_streams.len(), 1);
        assert!(details.subtitle_streams[0].forced);
        assert_eq!(details.chapters.len(), 2);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_ifo_parser_bup_backup_and_direct_vts_fallback() {
        let tmp = std::env::temp_dir().join(format!("ifo_test_bup_{}", std::process::id()));
        let video_ts = tmp.join("VIDEO_TS");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&video_ts).unwrap();

        // Corrupt VIDEO_TS.IFO (e.g. Sony ARccOS bad sectors)
        std::fs::write(video_ts.join("VIDEO_TS.IFO"), [0u8; 128]).unwrap();

        // Valid VTS_01_0.BUP (backup table)
        let mut vts = vec![0u8; 4096];
        vts[0x200] = 0x10 | 0x0C; // PAL, 16:9
        vts[0xCC..0xD0].copy_from_slice(&1u32.to_be_bytes()); // PGCITI sector 1
        let pgciti = 2048;
        vts[pgciti..pgciti + 2].copy_from_slice(&1u16.to_be_bytes());
        let ptr = pgciti + 8;
        vts[ptr + 4..ptr + 8].copy_from_slice(&16u32.to_be_bytes());
        let pgc = pgciti + 16;
        vts[pgc + 2] = 1;
        vts[pgc + 3] = 1;
        vts[pgc + 4] = 0x01; // 1 hr
        vts[pgc + 5] = 0x15; // 15 min
        vts[pgc + 6] = 0x00;
        std::fs::write(video_ts.join("VTS_01_0.BUP"), &vts).unwrap();

        // Direct VTS probing should succeed even with corrupt VIDEO_TS.IFO!
        let titles = probe_dvd_titles_ifo(&tmp).unwrap();
        assert_eq!(titles.len(), 1);
        assert_eq!(titles[0].duration_secs, 4500.0);

        let details = probe_title_details_ifo(&tmp, 1).unwrap();
        assert_eq!(details.title_num, 1);
        assert_eq!(details.duration_secs, 4500.0);
        assert_eq!(details.resolution, Some((720, 576)));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
