//! Minimal local-day helpers for learning dates (timezone offset based).

const DAY_MS: i64 = 86_400_000;

pub const DEFAULT_TIMEZONE: &str = "Asia/Shanghai";

pub fn timezone_offset_minutes(timezone: &str) -> i64 {
    match timezone {
        "UTC" | "Etc/UTC" | "GMT" | "Europe/London" | "Africa/Abidjan" => 0,
        "Asia/Shanghai" | "Asia/Chongqing" | "Asia/Hong_Kong" | "Asia/Singapore"
        | "Asia/Taipei" | "Asia/Kuala_Lumpur" | "Asia/Manila" => 480,
        "Asia/Tokyo" | "Asia/Seoul" => 540,
        "Asia/Kolkata" => 330,
        "Europe/Berlin" | "Europe/Paris" | "Europe/Madrid" | "Europe/Rome" => 60,
        "America/New_York" | "America/Toronto" => -300,
        "America/Chicago" | "America/Mexico_City" => -360,
        "America/Los_Angeles" | "America/Vancouver" => -480,
        "Australia/Sydney" => 600,
        "Pacific/Auckland" => 720,
        _ => 0,
    }
}

pub fn local_day_start_ms(now_ms: i64, offset_minutes: i64) -> i64 {
    let offset_ms = offset_minutes * 60_000;
    let local = now_ms + offset_ms;
    let day_start_local = local.div_euclid(DAY_MS) * DAY_MS;
    day_start_local - offset_ms
}

pub fn local_day_end_ms(now_ms: i64, offset_minutes: i64) -> i64 {
    local_day_start_ms(now_ms, offset_minutes) + DAY_MS
}

/// Parse `YYYY-MM-DD` as the start of that local day in the given timezone.
pub fn parse_local_date_start_ms(date: &str, offset_minutes: i64) -> Option<i64> {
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
    let days = days_from_civil(year, month, day);
    let local_midnight = days.checked_mul(DAY_MS)?;
    let utc = local_midnight - offset_minutes * 60_000;
    // Validate that the date round-trips in that timezone (rejects e.g. Feb 30).
    let local = utc + offset_minutes * 60_000;
    if local.div_euclid(DAY_MS) != days {
        return None;
    }
    Some(utc)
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

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - if month <= 2 { 1 } else { 0 };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let month = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * month + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
