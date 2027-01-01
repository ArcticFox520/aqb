//! Local-day helpers for learning dates using the system TZif database.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

const DAY_MS: i64 = 86_400_000;
pub const DEFAULT_TIMEZONE: &str = "Asia/Shanghai";

#[derive(Clone)]
struct Zone {
    transitions: Vec<i64>,
    type_indices: Vec<u8>,
    offsets: Vec<i32>,
    default_type: usize,
}

impl Zone {
    fn offset_ms(&self, utc_ms: i64) -> i64 {
        let index = self
            .transitions
            .partition_point(|transition| *transition <= utc_ms);
        let type_index = if index == 0 {
            self.default_type
        } else {
            self.type_indices
                .get(index - 1)
                .copied()
                .map(usize::from)
                .unwrap_or(self.default_type)
        };
        self.offsets.get(type_index).copied().unwrap_or(0) as i64 * 1_000
    }
}

fn cache() -> &'static Mutex<HashMap<String, Option<Zone>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Zone>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn safe_zone_path(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains("..")
        && !name.contains('\\')
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn load_zone(name: &str) -> Option<Zone> {
    if !safe_zone_path(name) {
        return None;
    }
    let mut guard = cache().lock().ok()?;
    if let Some(value) = guard.get(name) {
        return value.clone();
    }
    let mut loaded = None;
    for prefix in ["/usr/share/zoneinfo", "/usr/lib/zoneinfo", "/etc/zoneinfo"] {
        let path = format!("{prefix}/{name}");
        if let Ok(bytes) = std::fs::read(path) {
            loaded = parse_tzif(&bytes);
            if loaded.is_some() {
                break;
            }
        }
    }
    guard.insert(name.to_owned(), loaded.clone());
    loaded
}

fn be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_be_bytes(slice.try_into().ok()?))
}

fn be_i32(bytes: &[u8], offset: usize) -> Option<i32> {
    Some(be_u32(bytes, offset)? as i32)
}

fn be_i64(bytes: &[u8], offset: usize) -> Option<i64> {
    let slice = bytes.get(offset..offset + 8)?;
    Some(i64::from_be_bytes(slice.try_into().ok()?))
}

fn parse_tzif(bytes: &[u8]) -> Option<Zone> {
    if bytes.len() < 44 || bytes.get(0..4) != Some(b"TZif") {
        return None;
    }
    let version = *bytes.get(4)?;
    let counts_at = |base: usize| -> Option<(usize, usize, usize, usize, usize, usize)> {
        Some((
            be_u32(bytes, base)? as usize,
            be_u32(bytes, base + 4)? as usize,
            be_u32(bytes, base + 8)? as usize,
            be_u32(bytes, base + 12)? as usize,
            be_u32(bytes, base + 16)? as usize,
            be_u32(bytes, base + 20)? as usize,
        ))
    };
    let (isgmt1, isstd1, leap1, time1, type1, char1) = counts_at(20)?;
    let v1_len = 44_usize
        .checked_add(time1.checked_mul(4)?)?
        .checked_add(time1)?
        .checked_add(type1.checked_mul(6)?)?
        .checked_add(char1)?
        .checked_add(leap1.checked_mul(8)?)?
        .checked_add(isstd1)?
        .checked_add(isgmt1)?;
    let (data_offset, time_size, leap_size, timecnt, typecnt, isstd, isgmt) = if version >= b'2' {
        if bytes.get(v1_len..v1_len + 4) != Some(b"TZif") {
            return None;
        }
        let (isgmt, isstd, _leap, timecnt, typecnt, _char) = counts_at(v1_len + 20)?;
        (
            v1_len + 44,
            8_usize,
            12_usize,
            timecnt,
            typecnt,
            isstd,
            isgmt,
        )
    } else {
        (44, 4_usize, 8_usize, time1, type1, isstd1, isgmt1)
    };
    if typecnt == 0 {
        return None;
    }
    let transitions_end = data_offset.checked_add(timecnt.checked_mul(time_size)?)?;
    if transitions_end > bytes.len() {
        return None;
    }
    let mut transitions = Vec::with_capacity(timecnt);
    if time_size == 8 {
        for index in 0..timecnt {
            transitions.push(be_i64(bytes, data_offset + index * 8)?);
        }
    } else {
        for index in 0..timecnt {
            transitions.push(i64::from(be_i32(bytes, data_offset + index * 4)?));
        }
    }
    let indices_start = transitions_end;
    let type_indices = bytes.get(indices_start..indices_start + timecnt)?.to_vec();
    if type_indices
        .iter()
        .any(|index| usize::from(*index) >= typecnt)
    {
        return None;
    }
    let types_start = indices_start + timecnt;
    let mut offsets = Vec::with_capacity(typecnt);
    let mut default_type = 0_usize;
    let mut found_non_dst = false;
    for index in 0..typecnt {
        let base = types_start + index * 6;
        let offset = be_i32(bytes, base)?;
        let is_dst = *bytes.get(base + 4)?;
        offsets.push(offset);
        if is_dst == 0 && !found_non_dst {
            default_type = index;
            found_non_dst = true;
        }
    }
    let _ = (leap_size, isstd, isgmt);
    Some(Zone {
        transitions,
        type_indices,
        offsets,
        default_type,
    })
}

pub fn is_valid_timezone(timezone: &str) -> bool {
    if matches!(timezone, "UTC" | "Etc/UTC") {
        return true;
    }
    load_zone(timezone).is_some()
}

pub fn zone_offset_ms(timezone: &str, utc_ms: i64) -> i64 {
    if matches!(timezone, "UTC" | "Etc/UTC") {
        return 0;
    }
    load_zone(timezone)
        .map(|zone| zone.offset_ms(utc_ms))
        .unwrap_or(0)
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
