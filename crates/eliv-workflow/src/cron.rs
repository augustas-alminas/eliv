//! Zero-dependency 5-field cron expression parser and wake-safe scheduler helper.
//!
//! Format: `minute hour day-of-month month day-of-week` (UTC minutes) plus common aliases
//! (`@hourly`, `@daily`, `@weekdays`, `@weekly`).
//!
//! Wake safety: on desktop sleep/wake, missed ticks are skipped unless `catch_up_latest` is
//! explicitly enabled, in which case at most ONE catch-up fire is emitted.

use thiserror::Error;

const MAX_CATCH_UP_LOOKBACK_MINUTES: i64 = 7 * 24 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CronError {
    #[error("cron expression must contain 5 fields (minute hour dom month dow), got {0}")]
    FieldCount(usize),

    #[error("invalid cron {field} field '{raw}': {reason}")]
    InvalidField {
        field: &'static str,
        raw: String,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronSchedule {
    minutes: u64,   // bits 0..=59
    hours: u32,     // bits 0..=23
    doms: u32,      // bits 1..=31
    months: u16,    // bits 1..=12
    dows: u8,       // bits 0..=6 (0 = Sunday)
    dom_wildcard: bool,
    dow_wildcard: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleDecision {
    NoFire,
    Fire { scheduled_minute: i64, catch_up: bool },
}

impl CronSchedule {
    pub fn parse(raw: &str) -> Result<Self, CronError> {
        let trimmed = raw.trim();
        let expanded = match trimmed.to_ascii_lowercase().as_str() {
            "@hourly" => "0 * * * *",
            "@daily" | "@midnight" => "0 0 * * *",
            "@weekdays" => "0 9 * * MON-FRI",
            "@weekly" => "0 0 * * 0",
            _ => trimmed,
        };
        let parts: Vec<&str> = expanded.split_whitespace().collect();
        if parts.len() != 5 {
            return Err(CronError::FieldCount(parts.len()));
        }

        let minutes = parse_field(parts[0], "minute", 0, 59, false, None)?;
        let hours = parse_field(parts[1], "hour", 0, 23, false, None)? as u32;
        let dom_wildcard = parts[2] == "*";
        let doms = parse_field(parts[2], "day-of-month", 1, 31, false, None)? as u32;
        let months = parse_field(parts[3], "month", 1, 12, false, Some(parse_month_name))? as u16;
        let dow_wildcard = parts[4] == "*";
        let dows = parse_field(parts[4], "day-of-week", 0, 6, true, Some(parse_dow_name))? as u8;

        Ok(Self {
            minutes,
            hours,
            doms,
            months,
            dows,
            dom_wildcard,
            dow_wildcard,
        })
    }

    /// Returns whether the UTC timestamp represented by `unix_minute` (`unix_secs / 60`) matches.
    pub fn matches_unix_minute(&self, unix_minute: i64) -> bool {
        let (minute, hour, dom, month, dow) = unix_minute_to_utc_parts(unix_minute);
        if (self.minutes & (1u64 << minute)) == 0 {
            return false;
        }
        if (self.hours & (1u32 << hour)) == 0 {
            return false;
        }
        if (self.months & (1u16 << month)) == 0 {
            return false;
        }
        let dom_ok = (self.doms & (1u32 << dom)) != 0;
        let dow_ok = (self.dows & (1u8 << dow)) != 0;
        if !self.dom_wildcard && !self.dow_wildcard {
            dom_ok || dow_ok
        } else {
            dom_ok && dow_ok
        }
    }

    /// Evaluates whether a schedule should fire at `now_minute` given the last recorded fire minute.
    ///
    /// - If `last_fire_minute == Some(now_minute)`, never double-fires within the same minute.
    /// - If `now_minute` matches, fires immediately (`catch_up: false`).
    /// - Otherwise, if `catch_up_latest` is true and `last_fire_minute` is known, searches backwards
    ///   (up to 7 days) for the most recent missed fire strictly after `last_fire_minute` and fires
    ///   at most ONE catch-up run (`catch_up: true`).
    pub fn evaluate_tick(
        &self,
        last_fire_minute: Option<i64>,
        now_minute: i64,
        catch_up_latest: bool,
    ) -> ScheduleDecision {
        if last_fire_minute.is_some_and(|prev| prev >= now_minute) {
            return ScheduleDecision::NoFire;
        }
        if self.matches_unix_minute(now_minute) {
            return ScheduleDecision::Fire {
                scheduled_minute: now_minute,
                catch_up: false,
            };
        }
        if !catch_up_latest {
            return ScheduleDecision::NoFire;
        }
        let Some(prev) = last_fire_minute else {
            return ScheduleDecision::NoFire;
        };
        let lower = prev.max(now_minute - MAX_CATCH_UP_LOOKBACK_MINUTES);
        let mut candidate = now_minute - 1;
        while candidate > lower {
            if self.matches_unix_minute(candidate) {
                return ScheduleDecision::Fire {
                    scheduled_minute: candidate,
                    catch_up: true,
                };
            }
            candidate -= 1;
        }
        ScheduleDecision::NoFire
    }
}

fn parse_field(
    raw: &str,
    field: &'static str,
    min: u32,
    max: u32,
    allow_seven_as_zero: bool,
    named: Option<fn(&str) -> Option<u32>>,
) -> Result<u64, CronError> {
    if raw.is_empty() {
        return Err(CronError::InvalidField {
            field,
            raw: raw.to_string(),
            reason: "empty field".to_string(),
        });
    }
    let mut mask: u64 = 0;
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(CronError::InvalidField {
                field,
                raw: raw.to_string(),
                reason: "empty list entry".to_string(),
            });
        }
        let (range_part, step) = match part.split_once('/') {
            Some((left, right)) => {
                let step: u32 = right.parse().map_err(|_| CronError::InvalidField {
                    field,
                    raw: raw.to_string(),
                    reason: format!("invalid step '{right}'"),
                })?;
                if step == 0 {
                    return Err(CronError::InvalidField {
                        field,
                        raw: raw.to_string(),
                        reason: "step must be >= 1".to_string(),
                    });
                }
                (left, step)
            }
            None => (part, 1),
        };

        let (start, end) = if range_part == "*" {
            (min, max)
        } else if let Some((a, b)) = range_part.split_once('-') {
            let s = parse_atom(a, field, raw, min, max, allow_seven_as_zero, named)?;
            let e = parse_atom(b, field, raw, min, max, allow_seven_as_zero, named)?;
            if s > e {
                return Err(CronError::InvalidField {
                    field,
                    raw: raw.to_string(),
                    reason: format!("range start {s} exceeds end {e}"),
                });
            }
            (s, e)
        } else {
            let v = parse_atom(range_part, field, raw, min, max, allow_seven_as_zero, named)?;
            if part.contains('/') {
                (v, max)
            } else {
                (v, v)
            }
        };

        let mut cur = start;
        while cur <= end {
            mask |= 1u64 << cur;
            match cur.checked_add(step) {
                Some(next) => cur = next,
                None => break,
            }
        }
    }
    if mask == 0 {
        return Err(CronError::InvalidField {
            field,
            raw: raw.to_string(),
            reason: "matches no values".to_string(),
        });
    }
    Ok(mask)
}

fn parse_atom(
    atom: &str,
    field: &'static str,
    raw: &str,
    min: u32,
    max: u32,
    allow_seven_as_zero: bool,
    named: Option<fn(&str) -> Option<u32>>,
) -> Result<u32, CronError> {
    let trimmed = atom.trim();
    let parsed = if let Some(val) = named.and_then(|f| f(trimmed)) {
        val
    } else {
        trimmed.parse::<u32>().map_err(|_| CronError::InvalidField {
            field,
            raw: raw.to_string(),
            reason: format!("unexpected token '{trimmed}'"),
        })?
    };
    let normalized = if allow_seven_as_zero && parsed == 7 {
        0
    } else {
        parsed
    };
    if normalized < min || normalized > max {
        return Err(CronError::InvalidField {
            field,
            raw: raw.to_string(),
            reason: format!("value {parsed} outside {min}..={max}"),
        });
    }
    Ok(normalized)
}

fn parse_month_name(s: &str) -> Option<u32> {
    match s.to_ascii_uppercase().as_str() {
        "JAN" => Some(1),
        "FEB" => Some(2),
        "MAR" => Some(3),
        "APR" => Some(4),
        "MAY" => Some(5),
        "JUN" => Some(6),
        "JUL" => Some(7),
        "AUG" => Some(8),
        "SEP" => Some(9),
        "OCT" => Some(10),
        "NOV" => Some(11),
        "DEC" => Some(12),
        _ => None,
    }
}

fn parse_dow_name(s: &str) -> Option<u32> {
    match s.to_ascii_uppercase().as_str() {
        "SUN" => Some(0),
        "MON" => Some(1),
        "TUE" => Some(2),
        "WED" => Some(3),
        "THU" => Some(4),
        "FRI" => Some(5),
        "SAT" => Some(6),
        _ => None,
    }
}

/// Converts a UTC unix minute (`unix_seconds.div_euclid(60)`) into `(minute, hour, dom, month, dow)`
/// using Howard Hinnant's civil-from-days algorithm (zero external date crates).
pub fn unix_minute_to_utc_parts(unix_minute: i64) -> (u32, u32, u32, u32, u32) {
    let days = unix_minute.div_euclid(1440);
    let rem_min = unix_minute.rem_euclid(1440) as u32;
    let hour = rem_min / 60;
    let minute = rem_min % 60;
    // 1970-01-01 was Thursday (dow = 4, where 0 = Sunday).
    let dow = (days + 4).rem_euclid(7) as u32;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let dom = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (minute, hour, dom, month, dow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_weekday_schedule_and_matches_known_timestamps() {
        let sched = CronSchedule::parse("30 6 * * MON-FRI").unwrap();
        // 2026-12-04 is Friday. Days since 1970-01-01:
        // Verify via unix_minute_to_utc_parts: 2026-12-04 06:30 UTC = 1796365800s -> minute 29939430.
        let fri_0630 = 1_796_365_800i64 / 60;
        let parts = unix_minute_to_utc_parts(fri_0630);
        assert_eq!(parts, (30, 6, 4, 12, 5)); // Fri = 5
        assert!(sched.matches_unix_minute(fri_0630));
        assert!(!sched.matches_unix_minute(fri_0630 + 1));

        // Saturday 2026-12-05 06:30 UTC should not match MON-FRI.
        let sat_0630 = fri_0630 + 1440;
        assert_eq!(unix_minute_to_utc_parts(sat_0630).4, 6);
        assert!(!sched.matches_unix_minute(sat_0630));
    }

    #[test]
    fn wake_skip_and_catch_up_latest_behave_safely() {
        let sched = CronSchedule::parse("0 9 * * *").unwrap();
        let day1_0900 = 1_796_374_800i64 / 60; // 2026-12-04 09:00 UTC
        let day3_1100 = day1_0900 + 2 * 1440 + 120; // missed day2 09:00 and day3 09:00

        // Default wake safety: skips missed ticks completely.
        assert_eq!(
            sched.evaluate_tick(Some(day1_0900), day3_1100, false),
            ScheduleDecision::NoFire
        );
        // With catch_up_latest: fires AT MOST ONE catch-up for the latest missed tick (day3 09:00).
        assert_eq!(
            sched.evaluate_tick(Some(day1_0900), day3_1100, true),
            ScheduleDecision::Fire {
                scheduled_minute: day1_0900 + 2 * 1440,
                catch_up: true,
            }
        );
        // Never double-fires in the same minute.
        assert_eq!(
            sched.evaluate_tick(Some(day1_0900), day1_0900, false),
            ScheduleDecision::NoFire
        );
    }

    #[test]
    fn rejects_invalid_cron_syntax() {
        assert!(CronSchedule::parse("* * *").is_err());
        assert!(CronSchedule::parse("61 * * * *").is_err());
        assert!(CronSchedule::parse("*/0 * * * *").is_err());
        assert!(CronSchedule::parse("5-2 * * * *").is_err());
    }
}
