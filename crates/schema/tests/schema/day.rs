use std::collections::{BTreeSet, HashSet};

use jiff::{
    Timestamp,
    civil::{Date, date},
};
use openrunic_schema::{Day, Instant, document};
use serde_json::json;

fn day(text: &str) -> Day {
    text.parse().unwrap()
}

#[test]
fn a_day_is_written_as_it_is_read() {
    for text in ["2026-08-17", "2024-02-29", "0000-01-01", "9999-12-31"] {
        assert_eq!(day(text).to_string(), text);
    }
}

/// Every one of these is a day for the library that knows the calendar.
#[test]
fn a_day_has_four_digits_two_and_two_and_nothing_behind_them() {
    for text in [
        "20260817",
        "2026-08-17T10:00",
        "2026-08-17T10:00:00",
        "2026-08-17 10:00",
        "2026-08-17T10:00:00+02:00",
        "2026-08-17T10:00:00+02:00[Europe/Berlin]",
        "2026-08-17[Europe/Berlin]",
        "+002026-08-17",
        "-002026-08-17",
    ] {
        assert!(text.parse::<jiff::civil::Date>().is_ok(), "{text}");
        assert!(text.parse::<Day>().is_err(), "{text}");
    }
}

#[test]
fn a_day_that_is_in_no_calendar_is_none() {
    for text in [
        "2026-02-30",
        "2026-02-29",
        "1900-02-29",
        "2026-04-31",
        "2026-13-01",
        "2026-00-10",
        "2026-08-00",
        "2026-8-17",
        "26-08-17",
        " 2026-08-17",
        "2026-08-17 ",
        "2026-08-17\n",
        "2026-08-1٧",
        "2026-08-17T00:00:00Z",
        "yesterday",
        "",
    ] {
        assert!(text.parse::<Day>().is_err(), "{text:?}");
    }
}

/// It is somebody's date of birth as often as not, and what is said here reaches logs.
#[test]
fn what_is_said_about_a_text_does_not_repeat_it() {
    let refused = "1994-02-30".parse::<Day>().unwrap_err();
    assert_eq!(refused.to_string(), "expected YYYY-MM-DD");
    let refused = serde_json::from_value::<Day>(json!("1994-02-30")).unwrap_err();
    assert_eq!(refused.to_string(), "expected YYYY-MM-DD");
}

#[test]
fn a_day_travels_as_text_and_reads_back_the_same() {
    let born = day("1994-03-02");
    let sent = serde_json::to_value(born).unwrap();
    assert_eq!(sent, json!("1994-03-02"));
    assert_eq!(serde_json::from_value::<Day>(sent).unwrap(), born);
    assert!(serde_json::from_value::<Day>(json!(19_940_302)).is_err());
}

#[test]
fn days_are_in_the_order_of_the_calendar_and_answer_what_a_date_answers() {
    let (first, last) = (day("2025-12-31"), day("2026-01-01"));
    assert!(first < last);
    assert_eq!(first.tomorrow().map(Day::from).unwrap(), last);
    assert_eq!(Day::from(date(2026, 1, 1)), last);
    assert_eq!((last.year(), last.month(), last.day()), (2026, 1, 1));
    assert_eq!(BTreeSet::from([last, first, last]).len(), 2);
    assert_eq!(HashSet::from([last, first, last]).len(), 2);
}

#[test]
fn a_day_begins_at_midnight_in_utc() {
    for (text, begins) in [
        ("2026-08-17", "2026-08-17T00:00:00.000Z"),
        ("0000-01-01", "0000-01-01T00:00:00.000Z"),
        ("9999-12-30", "9999-12-30T00:00:00.000Z"),
    ] {
        assert_eq!(day(text).begins().to_string(), begins);
        assert_eq!(day(text).begins().day(), day(text));
    }
    // At both ends of the calendar there is a day whose midnight cannot be told.
    let ends = [Date::MIN, Date::MAX].map(|date| Day::from(date).begins());
    assert_eq!(ends, [Timestamp::MIN, Timestamp::MAX].map(Instant::from));
}

/// Twelve hours behind UTC is as far behind as it gets anywhere.
#[test]
fn a_day_is_over_when_it_has_ended_everywhere() {
    for (moment, is_over) in [
        ("2026-08-16T23:59:59Z", false),
        ("2026-08-17T10:00:00Z", false),
        // It is the evening of the day in Chicago.
        ("2026-08-18T00:00:00Z", false),
        ("2026-08-18T11:59:59.999Z", false),
        ("2026-08-18T12:00:00Z", true),
        ("2027-08-17T00:00:00Z", true),
    ] {
        let moment: Instant = moment.parse().unwrap();
        assert_eq!(day("2026-08-17").is_over(moment), is_over, "{moment}");
    }
    assert!(!day("9999-12-31").is_over(Timestamp::MAX.into()));
}

#[test]
fn a_day_is_published_with_its_format() {
    let published = document::<Day>();
    assert_eq!(published["type"], "string");
    assert_eq!(published["format"], "date");
    assert_eq!(
        document::<Vec<Day>>()["items"],
        json!({ "type": "string", "format": "date" })
    );
}
