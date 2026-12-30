// SPDX-License-Identifier: MIT
//! Stored instants are UTC. A person reads them on the clock of the computer.
//! SQLite asks the C library, so no time zone database is carried here.
use rusqlite::Connection;

thread_local! {
    static SQL: Option<Connection> = Connection::open_in_memory().ok();
}

/// Add this to an instant to read it as a local calendar date and time.
/// Zero when the system cannot tell.
pub fn local_offset_ms(unix_ms: u64) -> i64 {
    let Ok(seconds) = i64::try_from(unix_ms / 1000) else {
        return 0;
    };
    ask(
        "SELECT CAST(strftime('%s', ?1, 'unixepoch', 'localtime') AS INTEGER) - ?1",
        [seconds],
    )
    .unwrap_or(0)
        * 1000
}

/// The local date of a timestamp stored in the document, as `2026-12-30`.
pub fn local_date(stamp: &str) -> Option<String> {
    ask("SELECT date(?1, 'localtime')", [stamp])
}

fn ask<T: rusqlite::types::FromSql>(sql: &str, value: impl rusqlite::Params) -> Option<T> {
    SQL.with(|sqlite| {
        sqlite
            .as_ref()?
            .prepare_cached(sql)
            .ok()?
            .query_row(value, |row| row.get::<_, Option<T>>(0))
            .ok()?
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_offset_is_a_whole_number_of_minutes_and_never_a_day_away() {
        for ms in [0, 1_709_164_800_000, 1_798_637_651_839] {
            let offset = local_offset_ms(ms);
            assert_eq!(offset % 1000, 0);
            assert!(offset.abs() <= 14 * 3_600_000, "{offset}");
        }
        assert_eq!(local_offset_ms(u64::MAX), 0);
        assert_eq!(local_date("no date"), None);
    }
}
