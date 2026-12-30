// SPDX-License-Identifier: MIT
//! Calendar words for the window, in the time zone of the computer. Keep the
//! clock and the stored instant in it, also when a file crosses a year boundary.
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
        let offset = ferritecad_document::local_offset_ms;
        Self::at(when, now, offset(when), offset(now))
    }

    fn at(when: u64, now: u64, when_offset: i64, now_offset: i64) -> Self {
        let minutes = now.saturating_sub(when) / 60_000;
        // From here on a day starts at local midnight.
        let when = when.saturating_add_signed(when_offset);
        let now = now.saturating_add_signed(now_offset);
        let stamp = ferritecad_jobs::format_utc(when);
        let mut parts = stamp.split_whitespace();
        let mut date = parts.next().expect("formatted date").split('-');
        let year = date.next().expect("year");
        let month: usize = date.next().expect("month").parse().expect("numeric month");
        let day = date.next().expect("day").trim_start_matches('0');
        let clock = &parts.next().expect("formatted time")[..5];
        let calendar = format!("{day} {}", MONTHS[month - 1]);
        let exact = format!("{calendar} {year} at {clock}");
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
            let d = Date::at(now - elapsed, now, 0, 0);
            assert_eq!(d.short, expected);
            assert!(!d.exact.contains("UTC") && !d.exact.contains("2026-"));
        }
        assert_eq!(Date::at(now + 1, now, 0, 0).short, "just now");
        assert_eq!(Date::at(u64::MAX, now, 0, 0).short, "just now");
        assert_eq!(Date::at(0, now, 0, 0).short, "1 January 1970");
    }
    #[test]
    fn a_day_starts_at_local_midnight() {
        let hour = 3_600_000;
        // 1:00 UTC on 31 December is still the afternoon of the 30th.
        let when = checkpoint_ms("2026-12-31T01:00:00Z").expect("December");
        let west = Date::at(when, when + 3 * hour, -8 * hour as i64, -8 * hour as i64);
        assert_eq!(west.exact, "30 December 2026 at 17:00");
        assert_eq!(west.short, "3 hours ago");
        let later = Date::at(when, when + 8 * hour, -8 * hour as i64, -8 * hour as i64);
        assert_eq!(later.short, "yesterday");
        // Clocks moved between the two instants. Elapsed time ignores it.
        let moved = Date::at(when, when + hour / 2, hour as i64, 2 * hour as i64);
        assert_eq!(moved.short, "30 minutes ago");
    }
    #[test]
    fn checkpoints_and_recent_files_share_the_clock() {
        let when = 1_709_164_800_000;
        let leap = Date::checkpoint("2024-02-29T00:00:00.900Z", when + DAY);
        assert_eq!(leap, Date::new(when, when + DAY));
        let date = Date::at(when, when + DAY, 0, 0);
        assert_eq!(date.exact, "29 February 2024 at 00:00");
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
