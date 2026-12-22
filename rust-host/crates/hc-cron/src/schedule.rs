//! Cron expression parsing for the scheduling shell.
//!
//! # Why not a crate
//!
//! The scheduler owns *when* a job fires; the job body stays in Python. The
//! expression grammar that ships with HappyClaw jobs is the classic five-field
//! form (`minute hour day-of-month month day-of-week`) plus the `@hourly`-style
//! aliases, which is small enough to own outright and unit-test against
//! hand-computed expectations.
//!
//! # Time zones
//!
//! Job rows carry a `timezone` string. Only fixed offsets are supported here
//! (a named table for the zones HappyClaw installs use, plus `UTC±H`/`+H:MM`
//! forms); DST-aware evaluation needs a tz database and is deferred to §M7. For
//! `Asia/Shanghai` — the default — a fixed offset is exact.

use std::fmt;

use hc_core::{Error, Result};

/// One parsed cron expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    minutes: Vec<u32>,
    hours: Vec<u32>,
    days_of_month: Vec<u32>,
    months: Vec<u32>,
    days_of_week: Vec<u32>,
    /// True when the day-of-month field is `*` and day-of-week is not: the classic
    /// cron rule is "either" only when *both* are restricted.
    dom_star: bool,
    dow_star: bool,
}

impl Schedule {
    /// Parse a five-field expression or one of the `@hourly` aliases.
    pub fn parse(expr: &str) -> Result<Self> {
        let expr = expr.trim();
        if expr.is_empty() {
            return Err(Error::new("CRON_SPEC_INVALID", "empty schedule"));
        }
        let lowered = expr.to_ascii_lowercase();
        let expanded = match lowered.as_str() {
            "@hourly" => "0 * * * *",
            "@daily" | "@midnight" => "0 0 * * *",
            "@weekly" => "0 0 * * 0",
            "@monthly" => "0 0 1 * *",
            "@yearly" | "@annually" => "0 0 1 1 *",
            other => other,
        };
        let fields: Vec<&str> = expanded.split_whitespace().collect();
        if fields.len() != 5 {
            return Err(Error::new(
                "CRON_SPEC_INVALID",
                format!("expected 5 fields, got {}", fields.len()),
            ));
        }
        let minutes = parse_field(fields[0], 0, 59)?;
        let hours = parse_field(fields[1], 0, 23)?;
        let days_of_month = parse_field(fields[2], 1, 31)?;
        let months = parse_field(fields[3], 1, 12)?;
        let days_of_week = parse_field(fields[4], 0, 7)?
            .into_iter()
            .map(|day| if day == 7 { 0 } else { day })
            .collect::<Vec<_>>();
        Ok(Schedule {
            minutes,
            hours,
            days_of_month,
            months,
            days_of_week,
            dom_star: fields[2] == "*",
            dow_star: fields[4] == "*",
        })
    }

    /// Is this schedule allowed to fire at `ts` (epoch seconds, already offset)?
    pub fn matches(&self, ts: i64) -> bool {
        let (year, month, day, hour, minute, weekday) = civil_from_epoch(ts);
        let _ = year;
        if !self.months.contains(&(month as u32)) {
            return false;
        }
        if !self.hours.contains(&(hour as u32)) || !self.minutes.contains(&(minute as u32)) {
            return false;
        }
        let dom_ok = self.days_of_month.contains(&(day as u32));
        let dow_ok = self.days_of_week.contains(&weekday);
        if self.dom_star && self.dow_star {
            return true;
        }
        if self.dom_star {
            return dow_ok;
        }
        if self.dow_star {
            return dom_ok;
        }
        // Both restricted: cron fires when *either* matches.
        dom_ok || dow_ok
    }

    /// First fire time strictly after `after` (epoch seconds, local offset applied).
    ///
    /// Scans minute by minute with a hard bound (four years) so a valid but
    /// impossible expression such as `0 0 30 2 *` returns `None` instead of looping.
    pub fn next_after(&self, after: i64) -> Option<i64> {
        const MAX_MINUTES: i64 = 4 * 366 * 24 * 60;
        let mut candidate = align_to_minute(after) + 60;
        for _ in 0..MAX_MINUTES {
            if self.matches(candidate) {
                return Some(candidate);
            }
            candidate += 60;
        }
        None
    }
}

impl fmt::Display for Schedule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} {} {} {}",
            join(&self.minutes),
            join(&self.hours),
            join(&self.days_of_month),
            join(&self.months),
            join(&self.days_of_week)
        )
    }
}

fn join(values: &[u32]) -> String {
    values
        .iter()
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn align_to_minute(ts: i64) -> i64 {
    ts - ts.rem_euclid(60)
}

/// `*`, `a`, `a-b`, `*/n`, `a-b/n`, and comma lists of those.
fn parse_field(raw: &str, min: u32, max: u32) -> Result<Vec<u32>> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(Error::new("CRON_SPEC_INVALID", "empty list element"));
        }
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => {
                let step = step.parse::<u32>().map_err(|_| {
                    Error::new("CRON_SPEC_INVALID", format!("bad step in {part:?}"))
                })?;
                if step == 0 {
                    return Err(Error::new("CRON_SPEC_INVALID", "step must be >= 1"));
                }
                (range, step)
            }
            None => (part, 1),
        };
        let (start, end) = if range == "*" {
            (min, max)
        } else if let Some((start, end)) = range.split_once('-') {
            (
                parse_bound(start, min, max, part)?,
                parse_bound(end, min, max, part)?,
            )
        } else {
            let value = parse_bound(range, min, max, part)?;
            // `a/n` means "from a to max, every n".
            (value, if step > 1 { max } else { value })
        };
        if start > end {
            return Err(Error::new(
                "CRON_SPEC_INVALID",
                format!("descending range in {part:?}"),
            ));
        }
        let mut value = start;
        while value <= end {
            out.push(value);
            value += step;
        }
    }
    out.sort_unstable();
    out.dedup();
    if out.is_empty() {
        return Err(Error::new("CRON_SPEC_INVALID", "no values matched"));
    }
    Ok(out)
}

fn parse_bound(raw: &str, min: u32, max: u32, whole: &str) -> Result<u32> {
    // Numeric bounds, plus the usual three-letter weekday/month names.
    let value = match raw.to_ascii_lowercase().as_str() {
        "sun" => 0,
        "mon" => 1,
        "tue" => 2,
        "wed" => 3,
        "thu" => 4,
        "fri" => 5,
        "sat" => 6,
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        other => other
            .parse::<u32>()
            .map_err(|_| Error::new("CRON_SPEC_INVALID", format!("bad value in {whole:?}")))?,
    };
    if value < min || value > max {
        return Err(Error::new(
            "CRON_SPEC_INVALID",
            format!("{value} out of range {min}..={max}"),
        ));
    }
    Ok(value)
}

/// Convert epoch seconds to `(year, month, day, hour, minute, weekday 0=Sunday)`.
///
/// Kept local so the scheduler has no date-library dependency; the algorithm is the
/// standard days-from-civil inverse.
pub fn civil_from_epoch(ts: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = ts.div_euclid(86_400);
    let seconds_of_day = ts.rem_euclid(86_400);
    let hour = (seconds_of_day / 3600) as u32;
    let minute = ((seconds_of_day % 3600) / 60) as u32;
    // 1970-01-01 was a Thursday (weekday 4 with Sunday = 0).
    let weekday = ((days + 4).rem_euclid(7)) as u32;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if month <= 2 { y + 1 } else { y };
    (year, month, day, hour, minute, weekday)
}

/// Fixed offset in seconds for a job's `timezone` column.
///
/// Returns `None` for an unknown zone so the caller can fall back to the host
/// default instead of silently scheduling in UTC.
pub fn fixed_offset_seconds(timezone: &str) -> Option<i64> {
    let zone = timezone.trim();
    if zone.is_empty() || zone.eq_ignore_ascii_case("utc") || zone.eq_ignore_ascii_case("etc/utc") {
        return Some(0);
    }
    // Zones without DST that HappyClaw installs commonly use.
    const TABLE: &[(&str, i64)] = &[
        ("asia/shanghai", 8 * 3600),
        ("asia/chongqing", 8 * 3600),
        ("asia/hong_kong", 8 * 3600),
        ("asia/taipei", 8 * 3600),
        ("asia/singapore", 8 * 3600),
        ("asia/tokyo", 9 * 3600),
        ("asia/seoul", 9 * 3600),
        ("asia/kolkata", 5 * 3600 + 1800),
        ("australia/brisbane", 10 * 3600),
        ("europe/london", 0),
        ("europe/berlin", 3600),
        ("europe/paris", 3600),
        ("america/new_york", -5 * 3600),
        ("america/los_angeles", -8 * 3600),
    ];
    let lowered = zone.to_ascii_lowercase();
    for (name, offset) in TABLE {
        if lowered == *name {
            return Some(*offset);
        }
    }
    // `+08:00`, `-05:00`, `UTC+8`.
    let stripped = zone
        .strip_prefix("UTC")
        .or_else(|| zone.strip_prefix("utc"))
        .unwrap_or(zone)
        .trim();
    let sign = match stripped.chars().next() {
        Some('+') => 1,
        Some('-') => -1,
        _ => return None,
    };
    let rest = &stripped[1..];
    let (hours, minutes) = match rest.split_once(':') {
        Some((h, m)) => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?),
        None => (rest.parse::<i64>().ok()?, 0),
    };
    if !(0..=14).contains(&hours) || !(0..60).contains(&minutes) {
        return None;
    }
    Some(sign * (hours * 3600 + minutes * 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_shapes_jobs_use() {
        assert_eq!(
            Schedule::parse("*/5 * * * *").expect("step").minutes.len(),
            12
        );
        assert_eq!(
            Schedule::parse("0 9 * * 1-5").expect("range").days_of_week,
            vec![1, 2, 3, 4, 5]
        );
        assert_eq!(
            Schedule::parse("0 0 1,15 * *").expect("list").days_of_month,
            vec![1, 15]
        );
        assert_eq!(Schedule::parse("@daily").expect("alias").hours, vec![0]);
        assert_eq!(
            Schedule::parse("0 0 * * 7")
                .expect("sunday as 7")
                .days_of_week,
            vec![0]
        );
        assert_eq!(
            Schedule::parse("0 0 * jan mon").expect("names").months,
            vec![1]
        );
    }

    #[test]
    fn rejects_invalid_expressions() {
        for expr in [
            "",
            "* * * *",
            "60 * * * *",
            "* 24 * * *",
            "*/0 * * * *",
            "5-1 * * * *",
            "x * * * *",
        ] {
            assert!(Schedule::parse(expr).is_err(), "{expr} should be rejected");
        }
        assert_eq!(
            Schedule::parse("60 * * * *").expect_err("range").code(),
            "CRON_SPEC_INVALID"
        );
    }

    #[test]
    fn next_after_advances_to_the_next_matching_minute() {
        // 2026-11-27T13:42:30Z
        let now = 1_795_786_950;
        let schedule = Schedule::parse("*/5 * * * *").expect("every 5");
        let next = schedule.next_after(now).expect("next");
        // 13:45:00 — the next five-minute boundary.
        assert_eq!(next, 1_795_787_100);
        assert_eq!(civil_from_epoch(next).3, 13);
        assert_eq!(civil_from_epoch(next).4, 45);
        assert!(next > now);
        // Exactly on a boundary: it must move forward, never return `now`.
        let boundary = align_to_minute(next);
        assert_eq!(schedule.next_after(boundary), Some(next + 300));
    }

    #[test]
    fn daily_at_nine_matches_only_that_minute() {
        let schedule = Schedule::parse("0 9 * * *").expect("daily");
        let now = 1_795_778_850;
        let next = schedule.next_after(now).expect("next");
        let (_, _, _, hour, minute, _) = civil_from_epoch(next);
        assert_eq!((hour, minute), (9, 0));
        assert!(schedule.matches(next));
        assert!(!schedule.matches(next + 60));
    }

    #[test]
    fn impossible_dates_return_none() {
        // 30 February never exists.
        let schedule = Schedule::parse("0 0 30 2 *").expect("parse");
        assert_eq!(schedule.next_after(1_795_778_850), None);
    }

    #[test]
    fn day_of_month_and_weekday_use_the_or_rule_when_both_are_set() {
        // 1st of the month OR Monday.
        let schedule = Schedule::parse("0 0 1 * 1").expect("parse");
        let now = 1_795_778_850; // 2026-11-27, a Friday
        let next = schedule.next_after(now).expect("next");
        let (_, month, day, _, _, weekday) = civil_from_epoch(next);
        assert!(day == 1 || weekday == 1, "{month}/{day} weekday={weekday}");
    }

    #[test]
    fn civil_conversion_round_trips_known_instants() {
        assert_eq!(civil_from_epoch(0), (1970, 1, 1, 0, 0, 4));
        // 2026-11-27T13:42:00Z (a Friday).
        let ts = 1_795_786_920;
        let (year, month, day, hour, minute, weekday) = civil_from_epoch(ts);
        assert_eq!((year, month, day), (2026, 11, 27));
        assert_eq!((hour, minute), (13, 42));
        assert_eq!(weekday, 5);
    }

    #[test]
    fn offsets_cover_the_default_zone_and_fixed_forms() {
        assert_eq!(fixed_offset_seconds("Asia/Shanghai"), Some(8 * 3600));
        assert_eq!(fixed_offset_seconds(""), Some(0));
        assert_eq!(fixed_offset_seconds("UTC"), Some(0));
        assert_eq!(fixed_offset_seconds("+05:30"), Some(5 * 3600 + 1800));
        assert_eq!(fixed_offset_seconds("-03:00"), Some(-3 * 3600));
        assert_eq!(fixed_offset_seconds("UTC+8"), Some(8 * 3600));
        assert_eq!(fixed_offset_seconds("Mars/Olympus"), None);
    }
}
