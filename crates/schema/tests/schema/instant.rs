use chrono::{DateTime, Utc};
use openrunic_schema::{Instant, document};
use serde_json::json;

fn instant(text: &str) -> Instant {
    text.parse().unwrap()
}

#[test]
fn an_instant_is_written_with_its_milliseconds_and_as_utc() {
    for (read, written) in [
        ("2026-08-17T09:30:00Z", "2026-08-17T09:30:00.000Z"),
        ("2026-08-17T09:30:00.5Z", "2026-08-17T09:30:00.500Z"),
        ("2026-08-17T09:30:00+02:00", "2026-08-17T07:30:00.000Z"),
        ("2026-08-17T00:30:00.125+02:00", "2026-08-16T22:30:00.125Z"),
    ] {
        assert_eq!(instant(read).to_string(), written, "{read}");
    }
}

#[test]
fn an_instant_from_the_database_has_no_zone_and_is_utc() {
    let whole = instant("2026-08-17T09:30:00");
    assert_eq!(whole, instant("2026-08-17T09:30:00Z"));
    let read: Instant = serde_json::from_value(json!("2026-08-17T09:30:00.12")).unwrap();
    assert_eq!(read, instant("2026-08-17T09:30:00.120Z"));
}

#[test]
fn what_is_finer_than_a_millisecond_is_dropped_and_never_rounded_up() {
    let fine: DateTime<Utc> = "2026-08-17T09:30:00.123999Z".parse().unwrap();
    assert_eq!(Instant::from(fine), instant("2026-08-17T09:30:00.123Z"));
    let now = Instant::now();
    assert_eq!(instant(&now.to_string()), now);
}

#[test]
fn an_instant_travels_as_text_and_reads_back_the_same() {
    let start = instant("2026-08-17T09:30:00.250Z");
    let sent = serde_json::to_value(start).unwrap();
    assert_eq!(sent, json!("2026-08-17T09:30:00.250Z"));
    assert_eq!(serde_json::from_value::<Instant>(sent).unwrap(), start);
    let error = serde_json::from_value::<Instant>(json!("tomorrow")).unwrap_err();
    assert!(error.to_string().contains("invalid characters"), "{error}");
}

#[test]
fn an_instant_answers_what_a_moment_answers() {
    let start = instant("2026-08-17T09:30:00Z");
    assert_eq!(start.timestamp(), 1_786_959_000);
    assert!(start < instant("2026-08-17T09:30:00.001Z"));
}

#[test]
fn an_instant_is_published_with_its_format() {
    let published = document::<Instant>();
    assert_eq!(published["type"], "string");
    assert_eq!(published["format"], "date-time");
}
