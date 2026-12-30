// SPDX-License-Identifier: MIT
//! Calendar words for the window. Keep the clock and the stored instant in
//! the same time zone, including when a file crosses a year boundary.
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: u64 = 86_400_000;
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub(crate) fn now() -> u64 {
    unix_ms(SystemTime::now())
}

pub(crate) fn unix_ms(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_millis() as u64)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Date {
    pub short: String,
    pub exact: String,
}

impl Date {
    pub fn new(when: u64, now: u64) -> Self {
        let stamp = ferritecad_jobs::format_utc(when);
        let mut parts = stamp.split_whitespace();
        let mut date = parts.next().expect("formatted date").split('-');
        let year = date.next().expect("year");
        let month: usize = date.next().expect("month").parse().expect("numeric month");
        let day = date.next().expect("day").trim_start_matches('0');
        let clock = parts.next().expect("formatted time");
        let calendar = format!("{day} {}", MONTHS[month - 1]);
        let exact = format!("{calendar} {year} at {clock} (+00:00)");
        let minutes = now.saturating_sub(when) / 60_000;
        let days = (now / DAY).saturating_sub(when / DAY);
        let short = match (minutes, days) {
            (0, _) => "just now".into(),
            (1, _) => "1 minute ago".into(),
            (2..60, _) => format!("{minutes} minutes ago"),
            (_, 1) => "yesterday".into(),
            (_, 2..=7) => format!("{days} days ago"),
            (60..120, 0) => "1 hour ago".into(),
            (_, 0) => format!("{} hours ago", minutes / 60),
            _ if ferritecad_jobs::format_utc(now).split('-').next() == Some(year) => calendar,
            _ => format!("{calendar} {year}"),
        };
        Self { short, exact }
    }

    /// Checkpoint timestamps are SQLite calendar strings, unlike file and
    /// recovery times. A malformed field must not leak opaque text into a row.
    pub fn checkpoint(stamp: &str, now: u64) -> Self {
        checkpoint_ms(stamp).map_or_else(
            || Self {
                short: "Unknown date".into(),
                exact: "Time unavailable".into(),
            },
            |ms| Self::new(ms, now),
        )
    }
}

fn checkpoint_ms(stamp: &str) -> Option<u64> {
    let (date, time) = stamp.strip_suffix('Z')?.split_once('T')?;
    let time = time.split('.').next()?;
    let number = |s: &str| s.parse::<u64>().ok();
    let year = number(date.get(..4)?)?;
    let month = number(date.get(5..7)?)?;
    let day = number(date.get(8..10)?)?;
    let hour = number(time.get(..2)?)?;
    let minute = number(time.get(3..5)?)?;
    let second = number(time.get(6..8)?)?;
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Count complete years, including Gregorian leap days through the preceding year.
    let leaps = |y: u64| y / 4 - y / 100 + y / 400;
    let jan = (year - 1970) * 365 + (leaps(year - 1) - leaps(1969));
    let offset = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][month as usize - 1];
    let leap = u64::from(month > 2 && leaps(year) > leaps(year - 1));
    let ms = (jan + offset + leap + day - 1) * DAY + (hour * 3600 + minute * 60 + second) * 1000;
    // Reject invalid day or time components which would otherwise roll over.
    ferritecad_jobs::format_utc(ms)
        .starts_with(&format!("{date} {time} "))
        .then_some(ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_cover_minutes_calendar_days_and_previous_years() {
        let now = checkpoint_ms("2026-12-30T16:30:00Z").expect("December");
        for (elapsed, expected) in [
            (0, "just now"),
            (59_999, "just now"),
            (60_000, "1 minute ago"),
            (300_000, "5 minutes ago"),
            (3_600_000, "1 hour ago"),
            (10_800_000, "3 hours ago"),
            (DAY, "yesterday"),
            (4 * DAY, "4 days ago"),
            (7 * DAY, "7 days ago"),
            (9 * DAY, "21 December"),
            (374 * DAY, "21 December 2025"),
        ] {
            let d = Date::new(now - elapsed, now);
            assert_eq!(d.short, expected);
            assert!(!d.exact.contains("UTC") && !d.exact.contains("2026-"));
        }
        assert_eq!(Date::new(now + 1, now).short, "just now");
        assert_eq!(Date::new(u64::MAX, now).short, "just now");
        assert_eq!(Date::new(0, now).short, "1 January 1970");
    }
    #[test]
    fn checkpoints_and_recent_files_share_the_clock() {
        let when = 1_709_164_800_000;
        let leap = Date::checkpoint("2024-02-29T00:00:00.900Z", when + DAY);
        assert_eq!(leap, Date::new(when, when + DAY));
        assert_eq!(leap.exact, "29 February 2024 at 00:00:00 (+00:00)");
        for bad in [
            "",
            "2025-02-29T00:00:00Z",
            "2026-08-99T01:00:02Z",
            "2026-01-03T24:61:01Z",
        ] {
            assert_eq!(Date::checkpoint(bad, when).short, "Unknown date");
        }
    }
}
