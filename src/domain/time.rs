//! Zero-dependency pure-`std` UTC civil-calendar formatting and parsing (Howard Hinnant algorithm).
//!
//! Eliminates `chrono` and its transitive crates (`num-traits`, `iana-time-zone`, `windows-link`)
//! from the library dependency footprint while keeping timestamp formatting/parsing deterministic
//! across Windows, Linux, and macOS.

use std::time::{SystemTime, UNIX_EPOCH};

/// Converts days since Unix epoch (`1970-01-01`) to `(year, month, day)` in the proleptic Gregorian calendar.
#[must_use]
pub fn civil_from_days(days_since_epoch: i64) -> (i32, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u32, d as u32)
}

/// Converts `(year, month, day)` in the proleptic Gregorian calendar to days since Unix epoch (`1970-01-01`).
#[must_use]
pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = (year as i64) - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + (day as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

/// Returns current Unix timestamp in whole seconds.
#[must_use]
pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Formats a Unix epoch timestamp (seconds) as `"YYYY-MM-DD HH:MM:SS"` (UTC).
#[must_use]
pub fn format_unix_secs_utc(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        year, month, day, hour, min, sec
    )
}

/// Formats a Unix epoch timestamp (seconds) as RFC 3339 `"YYYY-MM-DDTHH:MM:SSZ"` (UTC).
#[must_use]
pub fn format_unix_secs_rfc3339(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        year, month, day, hour, min, sec
    )
}

/// Returns the current UTC timestamp formatted as `"YYYY-MM-DD HH:MM:SS"`.
#[must_use]
pub fn now_utc_timestamp_str() -> String {
    format_unix_secs_utc(now_unix_secs())
}

/// Returns the current UTC timestamp formatted as RFC 3339 (`"YYYY-MM-DDTHH:MM:SSZ"`).
#[must_use]
pub fn now_utc_rfc3339_str() -> String {
    format_unix_secs_rfc3339(now_unix_secs())
}

/// Parses `"YYYY-MM-DD HH:MM:SS"` (or `"YYYY-MM-DDTHH:MM:SS..."`) into Unix epoch seconds (UTC).
#[must_use]
pub fn parse_utc_timestamp_secs(ts: &str) -> Option<u64> {
    let clean = ts.trim().trim_end_matches('Z');
    let (date_part, time_part) = clean.split_once(' ').or_else(|| clean.split_once('T'))?;
    let mut d_iter = date_part.split('-');
    let year: i32 = d_iter.next()?.parse().ok()?;
    let month: u32 = d_iter.next()?.parse().ok()?;
    let day: u32 = d_iter.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let time_base = time_part.split(['.', '+', '-']).next()?;
    let mut t_iter = time_base.split(':');
    let hour: u64 = t_iter.next()?.parse().ok()?;
    let min: u64 = t_iter.next()?.parse().ok()?;
    let sec: u64 = t_iter.next()?.parse().ok()?;
    if hour > 23 || min > 59 || sec > 59 {
        return None;
    }

    let days = days_from_civil(year, month, day);
    if days < 0 {
        return None;
    }
    let total = (days as u64)
        .checked_mul(86_400)?
        .checked_add(hour * 3600 + min * 60 + sec)?;
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_civil_calendar_roundtrip_and_leap_years() {
        assert_eq!(format_unix_secs_utc(0), "1970-01-01 00:00:00");
        assert_eq!(format_unix_secs_rfc3339(0), "1970-01-01T00:00:00Z");
        // 2024-02-29 12:34:56 UTC (leap day) = 1709210096
        assert_eq!(format_unix_secs_utc(1_709_210_096), "2024-02-29 12:34:56");
        assert_eq!(
            parse_utc_timestamp_secs("2024-02-29 12:34:56"),
            Some(1_709_210_096)
        );
        assert_eq!(
            parse_utc_timestamp_secs("2024-02-29T12:34:56Z"),
            Some(1_709_210_096)
        );
        assert_eq!(parse_utc_timestamp_secs("1969-12-31 23:59:59"), None);
        assert_eq!(parse_utc_timestamp_secs("invalid"), None);
    }

    #[test]
    fn test_civil_calendar_pre_epoch_century_rules_and_parse_validation() {
        // Pre-epoch date (negative days since 1970-01-01)
        let pre_epoch = days_from_civil(1969, 12, 31);
        assert_eq!(pre_epoch, -1);
        assert_eq!(civil_from_days(-1), (1969, 12, 31));

        // 1900 is NOT a leap year; 2000 IS a leap year
        assert_eq!(
            days_from_civil(1900, 3, 1) - days_from_civil(1900, 2, 28),
            1
        );
        assert_eq!(
            days_from_civil(2000, 3, 1) - days_from_civil(2000, 2, 28),
            2
        );
        assert_eq!(civil_from_days(days_from_civil(2000, 2, 29)), (2000, 2, 29));

        // Fractional seconds and timezone suffix stripping
        assert_eq!(
            parse_utc_timestamp_secs("2024-02-29T12:34:56.789Z"),
            Some(1_709_210_096)
        );
        assert_eq!(
            parse_utc_timestamp_secs("2024-02-29T12:34:56+00:00"),
            Some(1_709_210_096)
        );

        // Out-of-bounds month/day/hour/min/sec rejected
        assert_eq!(parse_utc_timestamp_secs("2024-00-10 00:00:00"), None);
        assert_eq!(parse_utc_timestamp_secs("2024-13-10 00:00:00"), None);
        assert_eq!(parse_utc_timestamp_secs("2024-01-00 00:00:00"), None);
        assert_eq!(parse_utc_timestamp_secs("2024-01-32 00:00:00"), None);
        assert_eq!(parse_utc_timestamp_secs("2024-01-10 24:00:00"), None);
        assert_eq!(parse_utc_timestamp_secs("2024-01-10 00:60:00"), None);
        assert_eq!(parse_utc_timestamp_secs("2024-01-10 00:00:60"), None);

        // Current time helpers produce valid parseable UTC strings
        let utc = now_utc_timestamp_str();
        let rfc = now_utc_rfc3339_str();
        assert!(parse_utc_timestamp_secs(&utc).is_some());
        assert!(rfc.ends_with('Z'));
        assert!(parse_utc_timestamp_secs(&rfc).is_some());
    }
}
