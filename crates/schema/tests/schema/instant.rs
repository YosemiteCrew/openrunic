use jiff::Timestamp;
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
        ("2026-08-17T09:30:00-23:59", "2026-08-18T09:29:00.000Z"),
        ("2024-02-29T09:30:00Z", "2024-02-29T09:30:00.000Z"),
        // RFC 3339 has these as well.
        ("2026-08-17t09:30:00z", "2026-08-17T09:30:00.000Z"),
        ("2026-08-17 09:30:00+02:00", "2026-08-17T07:30:00.000Z"),
        // The second that is put in once in some years belongs to the minute it ends.
        ("2016-12-31T23:59:60Z", "2016-12-31T23:59:59.000Z"),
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

/// Whoever means "for ever" writes the end of the year 9999. A row that cannot be read takes its whole list with it, so
/// such a row has the last moment there is. Somebody who sends the same is told that it cannot be kept.
#[test]
fn a_later_moment_than_the_last_one_is_read_from_a_row_and_from_nobody_else() {
    for text in [
        "9999-12-30T22:00:01",
        "9999-12-31T00:00:00",
        "9999-12-31T23:59:59.999",
    ] {
        assert_eq!(instant(text), Instant::from(Timestamp::MAX), "{text}");
        let sent = format!("{text}Z");
        assert!(sent.parse::<Instant>().is_err(), "{sent}");
    }
    for text in [
        "9999-13-01T00:00:00",
        "9999-12-32T00:00:00",
        "9999-12-31T24:00:00",
        "10000-01-01T00:00:00",
    ] {
        assert!(text.parse::<Instant>().is_err(), "{text}");
    }
}

/// Every one of these is a moment for the library that knows the calendar.
#[test]
fn an_instant_is_written_in_one_of_two_ways_and_in_no_other() {
    for text in [
        "2026-08-17T09:30:00+0200",
        "2026-08-17T09:30:00+02",
        "2026-08-17T09:30:00+02:00:00",
        "2026-08-17T09:30:00+24:00",
        "2026-08-17T09:30:00+02:00[Europe/Berlin]",
        "2026-08-17T09:30:00Z[UTC]",
        "2026-08-17T09:30Z",
        "2026-08-17T09Z",
        "2026-08-17T093000Z",
        "20260817T09:30:00Z",
        "20260817T093000Z",
        "2026-08-17T09:30:00,5Z",
        "+002026-08-17T09:30:00Z",
    ] {
        assert!(text.parse::<Timestamp>().is_ok(), "{text}");
        assert!(text.parse::<Instant>().is_err(), "{text}");
    }
}

#[test]
fn what_is_no_moment_is_not_guessed_at() {
    for text in [
        "2026-08-17",
        "2026-08-17T09:30",
        "2026-08-17 09:30:00",
        "2026-08-17t09:30:00",
        "2026-08-17T09:30:00.",
        "2026-08-17T09:30:00.Z",
        "2026-08-17T09:30:0055Z",
        "2026-08-17T24:00:00Z",
        "2026-08-17T09:60:00Z",
        "2026-08-17T09:30:61Z",
        "2026-02-30T09:30:00Z",
        "2026-02-30T09:30:00",
        "2026-08-17T9:30:00Z",
        "2026-8-17T09:30:00Z",
        " 2026-08-17T09:30:00Z",
        "2026-08-17T09:30:00Z ",
        "2026-08-17T09:30:00Z\n",
        "2026-08-17T09:30:00 Z",
        "2026-08-17T09:30:0٧Z",
        "tomorrow",
        "",
    ] {
        assert!(text.parse::<Instant>().is_err(), "{text:?}");
    }
}

#[test]
fn what_is_finer_than_a_millisecond_is_dropped_and_never_rounded_up() {
    let moment = |text: &str| Instant::from(text.parse::<Timestamp>().unwrap()).to_string();
    assert_eq!(
        moment("2026-08-17T09:30:00.123999Z"),
        "2026-08-17T09:30:00.123Z"
    );
    assert_eq!(
        moment("1969-12-31T23:59:59.9999Z"),
        "1969-12-31T23:59:59.999Z"
    );
    assert_eq!(
        moment("1969-12-31T23:59:58.0001Z"),
        "1969-12-31T23:59:58.000Z"
    );
    // Some programs write more digits than anybody has a use for.
    let long = instant("2026-08-17T09:30:00.1239999999999999Z");
    assert_eq!(long, instant("2026-08-17T09:30:00.123Z"));
    let now = Instant::now();
    assert_eq!(instant(&now.to_string()), now);
}

/// Otherwise the records of the demo practice are too old one day, and nobody in it may open a chart any more.
#[test]
fn every_test_lives_on_the_same_day() {
    let began = instant(concat!(env!("DAY_OF_THE_TESTS"), "T00:00:00Z"));
    let now = Instant::now();
    // Whoever begins before midnight sees the next one too.
    let since = now.duration_since(*began);
    assert!((0..48).contains(&since.as_hours()), "{now}");
    let days_and_a_moment = Timestamp::now().duration_since(*now).as_secs();
    assert!(
        days_and_a_moment.rem_euclid(24 * 60 * 60) < 60,
        "the time of day is the one it is: {now}"
    );
}

/// In UTC the first of these is in the year 10000 and the last in the year -1, which nobody could read back.
/// The one between them would be in the year 10000 somewhere.
#[test]
fn an_instant_has_a_year_of_four_digits_everywhere() {
    for text in [
        "9999-12-31T23:59:59-01:00",
        "9999-12-30T22:00:01Z",
        "0000-01-01T00:00:00+01:00",
    ] {
        assert!(text.parse::<Instant>().is_err(), "{text}");
    }
    for text in ["9999-12-30T22:00:00.999Z", "0000-01-01T00:00:00.000Z"] {
        assert_eq!(instant(text).to_string(), text);
    }
    assert_eq!(
        Instant::from(Timestamp::MAX),
        instant("9999-12-30T22:00:00.999Z")
    );
}

#[test]
fn the_day_of_an_instant_is_the_one_in_utc() {
    for (moment, day) in [
        ("2026-08-17T00:00:00Z", "2026-08-17"),
        ("2026-08-17T23:59:59.999Z", "2026-08-17"),
        ("2026-08-17T23:30:00-02:00", "2026-08-18"),
        ("1969-12-31T23:59:59.999Z", "1969-12-31"),
    ] {
        assert_eq!(instant(moment).day(), day.parse().unwrap(), "{moment}");
    }
}

/// Somebody who had a vaccine elsewhere often knows the day and not the hour, and the column holds a moment.
#[test]
fn the_beginning_of_a_day_stands_for_the_whole_of_it() {
    for (moment, day) in [
        ("2025-03-10T00:00:00Z", Some("2025-03-10")),
        ("2025-03-10T02:00:00+02:00", Some("2025-03-10")),
        ("1969-12-31T00:00:00Z", Some("1969-12-31")),
        ("2025-03-10T00:00:00.001Z", None),
        ("2025-03-10T00:00:00+02:00", None),
        ("1969-12-31T23:59:59.999Z", None),
    ] {
        let day = day.map(|day| day.parse().unwrap());
        assert_eq!(instant(moment).whole_day(), day, "{moment}");
    }
}

#[test]
fn an_instant_travels_as_text_and_reads_back_the_same() {
    let start = instant("2026-08-17T09:30:00.250Z");
    let sent = serde_json::to_value(start).unwrap();
    assert_eq!(sent, json!("2026-08-17T09:30:00.250Z"));
    assert_eq!(serde_json::from_value::<Instant>(sent).unwrap(), start);
    // What it was reaches a log together with this, and is nobody's business there.
    let error = serde_json::from_value::<Instant>(json!("tomorrow")).unwrap_err();
    assert_eq!(error.to_string(), "Invalid ISO datetime");
}

#[test]
fn an_instant_answers_what_a_moment_answers() {
    let start = instant("2026-08-17T09:30:00Z");
    assert_eq!(start.as_second(), 1_786_959_000);
    assert!(start < instant("2026-08-17T09:30:00.001Z"));
}

#[test]
fn an_instant_is_published_with_its_format() {
    let published = document::<Instant>();
    assert_eq!(published["type"], "string");
    assert_eq!(published["format"], "date-time");
}
