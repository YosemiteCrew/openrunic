use openrunic_hl7v2::{Error, Timestamp};

use crate::support::{adt, at, edit, error_of, segment};

#[test]
fn reads_a_timestamp_at_whatever_precision_it_was_written() {
    for (sent, read) in [
        ("20260814093000+0000", "2026-08-14T09:30:00Z"),
        ("20260814093000", "2026-08-14T09:30:00Z"),
        ("20260814093000-0500", "2026-08-14T14:30:00Z"),
        ("20260814093000+0530", "2026-08-14T04:00:00Z"),
        ("20260814093015.500+0000", "2026-08-14T09:30:15Z"),
        ("202608140930", "2026-08-14T09:30:00Z"),
        ("2026081409", "2026-08-14T09:00:00Z"),
        ("20260814235959", "2026-08-14T23:59:59Z"),
        // Midnight at the end of a day is the one that starts the next.
        ("20261231240000", "2027-01-01T00:00:00Z"),
        ("20260814003000+2359", "2026-08-13T00:31:00Z"),
        (" 19940302 ", "1994-03-02"),
        ("19940302+0500", "1994-03-02"),
        ("20240229", "2024-02-29"),
        ("202608", "2026-08-01"),
        ("2026", "2026-01-01"),
    ] {
        assert_eq!(Timestamp::read(sent), Ok(at(read)), "{sent}");
    }
    for nothing in ["", "  "] {
        assert_eq!(Timestamp::read(nothing), Ok(None));
    }
}

#[test]
fn refuses_what_is_not_a_time() {
    for sent in [
        "yesterday",
        "202",
        "20261",
        "202608141",
        "2026081409300",
        "202608140930001",
        "2026-08-14",
        "20260814093000Z",
        "20260814093000+000",
        "20260814093000+00000",
        "20260814093000+",
        "20260814093000.",
        "20260814093000.5x",
        "20260814093000+0a00",
        "+0000",
        "\u{662}\u{660}\u{662}\u{666}",
    ] {
        let refused = Err(Error::NotATime(sent.into()));
        assert_eq!(Timestamp::read(sent), refused);
    }
}

#[test]
fn refuses_a_day_or_a_time_that_does_not_exist() {
    for sent in [
        "20260230",
        "20250229",
        "20261301",
        "20260800",
        "20260230093000+0000",
        "20260814250000",
        "20260814240001",
        "20260814240100",
        "20260814236000",
        "20260814235960",
        "20260814093000+2400",
        "20260814093000-0060",
    ] {
        let refused = Err(Error::ImpossibleTime(sent.into()));
        assert_eq!(Timestamp::read(sent), refused);
    }
}

#[test]
fn says_which_value_it_could_not_read() {
    assert_eq!(
        error_of(Timestamp::read("yesterday")),
        "Cannot read yesterday as an HL7 timestamp."
    );
    assert_eq!(
        error_of(Timestamp::read("20261345000000")),
        "Cannot read 20261345000000 as an HL7 timestamp: the fields are out of range."
    );
}

#[test]
fn writes_an_instant_in_utc_and_a_date_as_a_date() {
    for (value, written) in [
        ("2026-08-14T09:30:05Z", "20260814093005+0000"),
        ("2026-08-14T09:30:00.750Z", "20260814093000+0000"),
        ("2026-08-14T09:30:00+05:30", "20260814040000+0000"),
        ("1994-03-02", "19940302"),
    ] {
        assert_eq!(at(value).unwrap().write(), written);
    }
}

#[test]
fn is_made_from_a_date_or_an_instant() {
    let day: chrono::NaiveDate = "1994-03-02".parse().unwrap();
    assert_eq!(Timestamp::from(day), Timestamp::Date(day));
    let instant: chrono::DateTime<chrono::Utc> = "2026-08-14T09:30:00Z".parse().unwrap();
    assert_eq!(Timestamp::from(instant), Timestamp::Instant(instant));
}

/// A date of birth that moves a day stops matching the patient on the other side.
#[test]
fn a_date_of_birth_is_the_day_that_was_written() {
    let raw = adt().encode();
    assert_eq!(segment(&raw, "PID", 0).field(7), "19940302");

    for sent in ["19940302233000-0500", "19940302003000+0500", "19940302^D"] {
        let raw = edit(&raw, "|19940302|", &format!("|{sent}|"));
        let read = openrunic_hl7v2::AdtMessage::decode(&raw).unwrap();
        assert_eq!(read.patient.birth_date, adt().patient.birth_date, "{sent}");
    }
    let raw = edit(&raw, "|19940302|", "||");
    let read = openrunic_hl7v2::AdtMessage::decode(&raw).unwrap();
    assert_eq!(read.patient.birth_date, None);
}
