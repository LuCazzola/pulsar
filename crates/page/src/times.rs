//! The times of the state: UTC to the second, as GitHub writes them.
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

/// A time of GitHub, or one of the runner's own files, which has no zone and is of this computer's clock.
pub fn moment(text: &str) -> Option<Timestamp> {
    text.parse().ok().or_else(|| Some(text.parse::<DateTime>().ok()?.to_zoned(TimeZone::system()).ok()?.timestamp()))
}

pub fn utc(moment: Timestamp) -> String {
    moment.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// Such a time in the form of the state. None for a text that is no time.
pub fn iso(text: &str) -> Option<String> {
    moment(text).map(utc)
}

pub fn iso_or_empty(text: &str) -> String {
    iso(text).unwrap_or_default()
}

/// Whether it is of the last 24 hours, which the report is about.
pub fn is_recent(text: &str) -> bool {
    moment(text).is_some_and(|then| Timestamp::now().duration_since(then) < SignedDuration::from_hours(24))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_with_a_zone_and_one_without_are_read() {
        assert_eq!(iso("2026-12-24T07:00:00+02:00").as_deref(), Some("2026-12-24T05:00:00Z"));
        assert_eq!(iso("2026-12-24T07:00:00Z").as_deref(), Some("2026-12-24T07:00:00Z"));
        let here = "2026-12-24T07:00:00".parse::<DateTime>().expect("a time").to_zoned(TimeZone::system()).expect("a moment");
        assert_eq!(moment("2026-12-24 07:00:00"), Some(here.timestamp()));
        assert!(iso("soon").is_none() && !is_recent("") && is_recent(&utc(Timestamp::now())) && !is_recent("2026-01-01T00:00:00Z"));
    }
}
