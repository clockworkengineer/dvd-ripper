//! High-performance, zero-allocation parser for FFmpeg progress logs.

/// Structured metrics parsed from an FFmpeg stderr progress line.
#[derive(Debug, Clone, PartialEq)]
pub struct FfmpegProgressMetrics {
    /// Current encoding rate in frames per second, if reported.
    pub fps: Option<f64>,
    /// Current encoding speed multiplier string (e.g., `"2.4x"`), if reported.
    pub speed: Option<String>,
    /// Current output bitrate string (e.g., `"2450.0kbits/s"`), if reported.
    pub bitrate: Option<String>,
    /// Elapsed encoded media duration in seconds, if reported.
    pub time_secs: Option<f64>,
}

/// Parses an FFmpeg timestamp string (`HH:MM:SS.xx`) into total seconds.
pub fn parse_duration(s: &str) -> Option<f64> {
    let mut parts = s.split(':');
    let hours: f64 = parts.next()?.trim().parse().ok()?;
    let minutes: f64 = parts.next()?.trim().parse().ok()?;
    let seconds: f64 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_none() {
        Some(hours * 3600.0 + minutes * 60.0 + seconds)
    } else {
        None
    }
}

/// Zero-allocation view of parsed FFmpeg progress metrics.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProgressSlice<'a> {
    /// Current encoding rate in frames per second, if reported.
    pub fps: Option<f64>,
    /// Borrowed slice of the encoding speed multiplier (e.g., `"2.4x"`), if reported.
    pub speed: Option<&'a str>,
    /// Borrowed slice of the output bitrate (e.g., `"2450.0kbits/s"`), if reported.
    pub bitrate: Option<&'a str>,
    /// Elapsed encoded media duration in seconds, if reported.
    pub time_secs: Option<f64>,
}

/// Zero-allocation helper that extracts a key-value field directly from a byte slice.
pub fn extract_kv_field_bytes<'a>(bytes: &'a [u8], key: &[u8]) -> Option<&'a str> {
    if key.is_empty() {
        return None;
    }
    if let Some(pos) = bytes.windows(key.len()).position(|w| w == key) {
        let after_key = &bytes[pos + key.len()..];
        let val_bytes = after_key
            .split(|&b| b == b' ' || b == b'\t' || b == b'\r' || b == b'\n')
            .find(|part| !part.is_empty())?;
        std::str::from_utf8(val_bytes).ok()
    } else {
        None
    }
}

/// Extracts the whitespace-delimited value associated with a key prefix in a log line.
pub fn extract_kv_field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    extract_kv_field_bytes(line.as_bytes(), key.as_bytes())
}

/// Parses an FFmpeg progress output byte slice (e.g., `frame= 100 fps=25.5 ...`) with zero heap allocations
/// in a single linear pass over the line.
///
/// # Examples
///
/// ```
/// use dvd_ripper::infrastructure::ffmpeg::progress_parser::parse_ffmpeg_progress_bytes;
///
/// let line = b"frame= 100 fps= 50.0 q=28.0 size= 1024kB time=00:01:30.50 speed= 2.0x";
/// let metrics = parse_ffmpeg_progress_bytes(line).unwrap();
/// assert_eq!(metrics.fps, Some(50.0));
/// assert_eq!(metrics.speed, Some("2.0x"));
/// assert_eq!(metrics.time_secs, Some(90.5));
/// ```
pub fn parse_ffmpeg_progress_bytes(line_bytes: &[u8]) -> Option<ProgressSlice<'_>> {
    let mut fps: Option<f64> = None;
    let mut speed: Option<&str> = None;
    let mut bitrate: Option<&str> = None;
    let mut time_secs: Option<f64> = None;
    let mut saw_time_or_fps = false;

    let mut i = 0;
    let len = line_bytes.len();
    while i < len {
        // Advance to next '=' delimiter
        while i < len && line_bytes[i] != b'=' {
            i += 1;
        }
        if i >= len {
            break;
        }
        let eq_pos = i;
        // Walk backwards over ASCII key token before '='
        let mut key_start = eq_pos;
        while key_start > 0 {
            let b = line_bytes[key_start - 1];
            if b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' {
                break;
            }
            key_start -= 1;
        }
        let key = &line_bytes[key_start..eq_pos];

        // Skip whitespace after '=' and read the value token
        let mut val_start = eq_pos + 1;
        while val_start < len && matches!(line_bytes[val_start], b' ' | b'\t' | b'\r' | b'\n') {
            val_start += 1;
        }
        let mut val_end = val_start;
        while val_end < len && !matches!(line_bytes[val_end], b' ' | b'\t' | b'\r' | b'\n') {
            val_end += 1;
        }
        let val = std::str::from_utf8(&line_bytes[val_start..val_end]).ok();

        match key {
            b"fps" => {
                saw_time_or_fps = true;
                if fps.is_none() {
                    fps = val.and_then(|v| v.parse::<f64>().ok());
                }
            }
            b"time" => {
                saw_time_or_fps = true;
                if time_secs.is_none() {
                    time_secs = val.and_then(parse_duration);
                }
            }
            b"speed" if speed.is_none() => {
                speed = val.filter(|v| !v.is_empty());
            }
            b"bitrate" if bitrate.is_none() => {
                bitrate = val.filter(|v| !v.is_empty());
            }
            _ => {}
        }

        i = val_end;
    }

    if !saw_time_or_fps {
        return None;
    }

    Some(ProgressSlice {
        fps,
        speed,
        bitrate,
        time_secs,
    })
}

/// Parses an FFmpeg progress stderr line into structured metrics.
pub fn parse_ffmpeg_progress_line(line: &str) -> Option<FfmpegProgressMetrics> {
    parse_ffmpeg_progress_bytes(line.as_bytes()).map(|slice| FfmpegProgressMetrics {
        fps: slice.fps,
        speed: slice.speed.map(|s| s.to_string()),
        bitrate: slice.bitrate.map(|s| s.to_string()),
        time_secs: slice.time_secs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_progress() {
        let line = "frame=  120 fps= 45 q=28.0 size=    1024kB time=00:01:30.50 bitrate=  92.7kbits/s speed=1.85x";
        let res = parse_ffmpeg_progress_line(line);
        assert!(res.is_some());
        let metrics = res.unwrap();
        assert_eq!(metrics.fps, Some(45.0));
        assert_eq!(metrics.speed.as_deref(), Some("1.85x"));
        assert_eq!(metrics.time_secs, Some(90.5));
    }

    #[test]
    fn test_parse_progress_bytes_zero_alloc() {
        let line = b"frame=  120 fps= 45 q=28.0 size=    1024kB time=00:01:30.50 bitrate=  92.7kbits/s speed=1.85x";
        let res = parse_ffmpeg_progress_bytes(line);
        assert!(res.is_some());
        let metrics = res.unwrap();
        assert_eq!(metrics.fps, Some(45.0));
        assert_eq!(metrics.speed, Some("1.85x"));
        assert_eq!(metrics.bitrate, Some("92.7kbits/s"));
        assert_eq!(metrics.time_secs, Some(90.5));
    }

    #[test]
    fn test_parse_progress_edge_cases() {
        // Unrelated log line returns None
        assert!(parse_ffmpeg_progress_line("Input #0, mpeg, from 'VTS_01_1.VOB':").is_none());
        assert!(parse_ffmpeg_progress_bytes(b"").is_none());

        // Time-only line (no fps=) still parses
        let time_only =
            parse_ffmpeg_progress_line("size= 512kB time=00:00:12.25 speed=1.0x").unwrap();
        assert_eq!(time_only.fps, None);
        assert_eq!(time_only.time_secs, Some(12.25));
        assert_eq!(time_only.speed.as_deref(), Some("1.0x"));

        // Non-numeric fps yields None for fps without failing the whole parse
        let bad_fps = parse_ffmpeg_progress_bytes(b"fps=N/A time=00:00:05.00\r\n").unwrap();
        assert_eq!(bad_fps.fps, None);
        assert_eq!(bad_fps.time_secs, Some(5.0));

        // Direct KV extraction handles leading spaces and CRLF
        assert_eq!(
            extract_kv_field_bytes(b"speed=   3.25x\r\n", b"speed="),
            Some("3.25x")
        );
        assert_eq!(extract_kv_field_bytes(b"frame=10", b"speed="), None);
    }
}
