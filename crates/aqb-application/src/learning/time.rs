//! Local-day helpers for learning dates using the embedded IANA timezone database.

use chrono::{DateTime, Offset, Utc};
use chrono_tz::Tz;

const DAY_MS: i64 = 86_400_000;
pub const DEFAULT_TIMEZONE: &str = "Asia/Shanghai";

fn parse_zone(name: &str) -> Option<Tz> {
    name.trim().parse::<Tz>().ok()
}

pub fn is_valid_timezone(timezone: &str) -> bool {
    parse_zone(timezone).is_some()
}

pub fn zone_offset_ms(timezone: &str, utc_ms: i64) -> i64 {
    let Some(zone) = parse_zone(timezone) else {
        return 0;
    };
    let Some(instant) = DateTime::<Utc>::from_timestamp_millis(utc_ms) else {
        return 0;
    };
    i64::from(
        instant
            .with_timezone(&zone)
            .offset()
            .fix()
            .local_minus_utc(),
    ) * 1_000
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - if month <= 2 { 1 } else { 0 };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let month = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * month + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    }
}

pub fn local_date_string(utc_ms: i64, timezone: &str) -> String {
    let local = utc_ms + zone_offset_ms(timezone, utc_ms);
    let (year, month, day) = civil_from_days(local.div_euclid(DAY_MS));
    format!("{year:04}-{month:02}-{day:02}")
}

fn parse_date_parts(date: &str) -> Option<(i64, i64, i64)> {
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) {
        return None;
    }
    if day < 1 || day > days_in_month(year, month) {
        return None;
    }
    Some((year, month, day))
}

pub fn parse_local_date_start_ms_tz(date: &str, timezone: &str) -> Option<i64> {
    let (year, month, day) = parse_date_parts(date)?;
    let local_midnight = days_from_civil(year, month, day).checked_mul(DAY_MS)?;
    let approximate = local_midnight - zone_offset_ms(timezone, local_midnight);
    let offset = zone_offset_ms(timezone, approximate);
    let candidate = local_midnight - offset;
    if local_date_string(candidate, timezone) != date {
        // Search nearby offsets for DST transitions at midnight.
        for hours in [-2_i64, -1, 1, 2] {
            let probe = candidate + hours * 3_600_000;
            let offset = zone_offset_ms(timezone, probe);
            let value = local_midnight - offset;
            if local_date_string(value, timezone) == date {
                return Some(value);
            }
        }
        return None;
    }
    Some(candidate)
}

pub fn parse_local_date_end_ms_tz(date: &str, timezone: &str) -> Option<i64> {
    let (year, month, day) = parse_date_parts(date)?;
    let next_days = days_from_civil(year, month, day).checked_add(1)?;
    let (next_year, next_month, next_day) = civil_from_days(next_days);
    parse_local_date_start_ms_tz(
        &format!("{next_year:04}-{next_month:02}-{next_day:02}"),
        timezone,
    )
}

pub fn local_day_start_ms_tz(now_ms: i64, timezone: &str) -> i64 {
    let date = local_date_string(now_ms, timezone);
    parse_local_date_start_ms_tz(&date, timezone).unwrap_or(now_ms)
}

pub fn local_day_end_ms_tz(now_ms: i64, timezone: &str) -> i64 {
    let date = local_date_string(now_ms, timezone);
    parse_local_date_end_ms_tz(&date, timezone)
        .unwrap_or_else(|| local_day_start_ms_tz(now_ms, timezone) + DAY_MS)
}

pub fn default_timezone() -> String {
    DEFAULT_TIMEZONE.to_owned()
}

pub fn add_days(date: &str, delta: i64) -> Option<String> {
    let (year, month, day) = parse_date_parts(date)?;
    let days = days_from_civil(year, month, day).checked_add(delta)?;
    let (year, month, day) = civil_from_days(days);
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

/// Monday-based week start for a `YYYY-MM-DD` date.
pub fn week_start_date(date: &str) -> Option<String> {
    let (year, month, day) = parse_date_parts(date)?;
    let days = days_from_civil(year, month, day);
    let monday_index = (days + 3).rem_euclid(7);
    add_days(date, -monday_index)
}

pub fn days_between(start: &str, end: &str) -> Option<i64> {
    let (y1, m1, d1) = parse_date_parts(start)?;
    let (y2, m2, d2) = parse_date_parts(end)?;
    Some(days_from_civil(y2, m2, d2) - days_from_civil(y1, m1, d1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iana_timezones_do_not_depend_on_host_files() {
        assert!(is_valid_timezone("Asia/Shanghai"));
        assert!(is_valid_timezone("America/New_York"));
        assert!(is_valid_timezone("UTC"));
        assert!(!is_valid_timezone("Not/AZone"));
        assert!(!is_valid_timezone(""));
        assert!(!is_valid_timezone("../etc/passwd"));
    }

    #[test]
    fn offsets_follow_iana_dst_rules() {
        // 2026-01-15T00:00:00Z and 2026-07-15T00:00:00Z.
        let january = 1_768_435_200_000_i64;
        let july = 1_784_073_600_000_i64;
        assert_eq!(zone_offset_ms("UTC", january), 0);
        assert_eq!(zone_offset_ms("Asia/Shanghai", january), 8 * 3_600_000);
        assert_eq!(zone_offset_ms("America/New_York", january), -5 * 3_600_000);
        assert_eq!(zone_offset_ms("America/New_York", july), -4 * 3_600_000);
    }

    #[test]
    fn local_dates_respect_timezone_boundaries() {
        // 2026-01-15T23:30:00Z is 2026-01-16 07:30 in Asia/Shanghai.
        let instant = 1_768_519_800_000_i64;
        assert_eq!(local_date_string(instant, "UTC"), "2026-01-15");
        assert_eq!(local_date_string(instant, "Asia/Shanghai"), "2026-01-16");
    }
}
