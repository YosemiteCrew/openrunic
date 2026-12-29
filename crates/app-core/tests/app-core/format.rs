//! How dates, amounts and readings are written, for whoever reads them.

use jiff::Timestamp;
use openrunic_app_core::format::{
    BelowZero, Money, Range, Reading, age, beside, csv, date, elapsed, moment, mrn, recent_date,
    recent_moment, sums, unit, with_credential,
};
use openrunic_i18n::Language::{En, Es};
use openrunic_schema::Day;
use openrunic_ui::BadgeTone;

fn day(text: &str) -> Day {
    text.parse().unwrap()
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

#[test]
fn what_nobody_knows_is_said_the_same_way_everywhere() {
    let (now, today) = (at("2026-08-12T10:20:00Z"), day("2026-08-12"));
    for (t, said) in [(En, "Not recorded"), (Es, "No registrado")] {
        assert_eq!(date(t, None), said);
        assert_eq!(moment(t, None), said);
        assert_eq!(age(t, None, None, today), said);
        assert_eq!(elapsed(t, None, now), said);
        let nothing = Reading {
            label: "BMI",
            unit: "kg/m2",
            ..Reading::default()
        };
        assert_eq!((nothing.value(t).as_str(), nothing.word(t)), (said, said));
        // Two clocks that disagree, and a birth that was typed wrong, are not known either.
        assert_eq!(age(t, day("2026-08-13"), None, today), said);
        assert_eq!(elapsed(t, at("2026-08-12T10:20:01Z"), now), said);
    }
}

#[test]
fn a_date_cannot_be_read_as_another_one() {
    let twelfth = day("2026-08-12");
    assert_eq!(date(En, twelfth), "12 Aug 2026");
    assert_eq!(date(Es, twelfth), "12 ago 2026");
    assert_eq!(moment(En, at("2026-08-12T09:20:59Z")), "12 Aug 2026, 09:20");
    assert_eq!(moment(Es, at("2026-08-12T21:05:00Z")), "12 ago 2026, 21:05");
    for (t, written, none) in [
        (En, "12 Aug, 21:05", moment(En, None)),
        (Es, "12 ago, 21:05", moment(Es, None)),
    ] {
        let this_year = at("2026-12-31T23:59:59Z");
        assert_eq!(
            recent_moment(t, at("2026-08-12T21:05:59Z"), this_year),
            written
        );
        assert_eq!(recent_moment(t, None, this_year), none);
    }
    for (month, name) in (1..).zip("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(' ')) {
        let first = day(&format!("2026-{month:02}-01"));
        assert_eq!(date(En, first), format!("1 {name} 2026"));
    }
    // The last minute of a day belongs to that day.
    assert_eq!(moment(En, at("2025-12-31T23:59:59Z")), "31 Dec 2025, 23:59");
}

/// What is a year old must not look like something of this summer.
#[test]
fn a_date_in_a_list_has_its_year_when_that_is_not_this_one() {
    for (moment, now, date, written) in [
        (
            "2026-01-01T00:00:00Z",
            "2026-12-31T23:59:59Z",
            "1 Jan",
            "1 Jan, 00:00",
        ),
        (
            "2025-08-12T21:05:59Z",
            "2026-08-12T21:05:59Z",
            "12 Aug 2025",
            "12 Aug 2025, 21:05",
        ),
        (
            "2026-12-31T23:59:59Z",
            "2027-01-01T00:00:00Z",
            "31 Dec 2026",
            "31 Dec 2026, 23:59",
        ),
        // When something is due can be next year.
        (
            "2027-01-02T08:00:00Z",
            "2026-12-31T23:59:59Z",
            "2 Jan 2027",
            "2 Jan 2027, 08:00",
        ),
    ] {
        let (now, day) = (at(now), day(&moment[..10]));
        assert_eq!(recent_date(En, day, now), date);
        assert_eq!(recent_moment(En, at(moment), now), written);
    }
}

#[test]
fn a_text_beside_a_number_stays_because_the_two_are_not_the_same() {
    for (value, text, written) in [
        (Some(500.0), Some(">500"), "500 (>500)"),
        (Some(8.0), Some(" 8.00 "), "8"),
        // The unit stands behind it in any case.
        (Some(142.0), Some("142 mg/dL"), "142"),
        (Some(7.9), None, "7.9"),
        (None, Some("Positive"), "Positive"),
        // A machine that could not measure.
        (Some(f64::NAN), Some("Clotted"), "Clotted"),
        (None, None, "Not recorded"),
    ] {
        let reading = Reading {
            label: "Glucose",
            value,
            text,
            unit: "mg/dL",
            ..Reading::default()
        };
        assert_eq!(reading.value(En), written);
    }
    // A ratio has no unit.
    let ratio = Reading {
        label: "INR",
        value: Some(8.0),
        text: Some(">8.0"),
        high: Some(1.2),
        ..Reading::default()
    };
    assert_eq!(ratio.sentence(En), "8 (>8.0), above range");
}

#[test]
fn an_age_is_told_in_the_unit_that_matters_at_that_age() {
    let today = day("2026-08-12");
    for (born, english, spanish) in [
        ("2026-08-12", "0 d", "0 d"),
        ("2026-08-01", "11 d", "11 d"),
        ("2026-07-13", "30 d", "30 d"),
        ("2026-07-12", "1 mo", "1 m."),
        ("2025-11-02", "9 mo", "9 m."),
        // The month counts once its day has come.
        ("2024-08-13", "23 mo", "23 m."),
        ("2024-08-12", "2 y", "2 a"),
        ("1987-08-13", "38 y", "38 a"),
        ("1987-08-12", "39 y", "39 a"),
    ] {
        assert_eq!(
            (
                age(En, day(born), None, today),
                age(Es, day(born), None, today)
            ),
            (english.into(), spanish.into()),
            "{born}"
        );
    }
}

#[test]
fn an_age_stops_on_the_day_on_which_somebody_dies() {
    let born = day("1940-03-01");
    for (died, looked_at, said) in [
        (None, "2026-08-12", "86 y"),
        (Some("2023-05-10T00:00:00Z"), "2026-08-12", "83 y"),
        // It was the last day before their birthday.
        (Some("2023-02-28T23:59:59Z"), "2026-08-12", "82 y"),
        // On the day of an earlier visit they were as old as they were.
        (Some("2023-05-10T00:00:00Z"), "2019-02-28", "78 y"),
    ] {
        let died = died.map(|died| at(died).into());
        let age = age(En, born, died, day(looked_at));
        assert_eq!(age, said, "{died:?}, {looked_at}");
    }
}

#[test]
fn how_long_somebody_waits_is_told_without_seconds() {
    let now = at("2026-08-12T10:20:00Z");
    for (since, said) in [
        ("2026-08-12T10:20:00Z", "just now"),
        ("2026-08-12T10:19:01Z", "just now"),
        ("2026-08-12T10:19:00Z", "1 min"),
        ("2026-08-12T09:20:01Z", "59 min"),
        ("2026-08-12T09:20:00Z", "1 h"),
        ("2026-08-12T08:15:00Z", "2 h 05 min"),
        ("2026-08-11T10:20:01Z", "23 h 59 min"),
        ("2026-08-11T10:20:00Z", "1 d"),
        ("2026-08-09T08:20:00Z", "3 d"),
    ] {
        assert_eq!(elapsed(En, at(since), now), said, "{since}");
    }
    assert_eq!(elapsed(Es, at("2026-08-12T10:19:40Z"), now), "ahora mismo");
}

#[test]
fn an_amount_below_zero_says_what_that_means() {
    let owed = Money::new(En, 123_450, "USD");
    assert_eq!((owed.text().as_str(), owed.word()), ("$1,234.50", None));
    assert_eq!(owed.spoken(), "1,234.50 US dollars");
    let credit = Money::new(En, -3800, "USD");
    assert_eq!(
        (credit.text().as_str(), credit.word()),
        ("($38.00)", Some("Credit"))
    );
    assert!(credit.spoken().ends_with("credit"), "{}", credit.spoken());
    let refund = Money {
        below_zero: BelowZero::Refund,
        ..credit
    };
    assert_eq!(refund.word(), Some("Refund"));
    assert_eq!(refund.spoken(), "38.00 US dollars refund");
    // In Spanish the comma, the place of the sign and the word are other ones, and the brackets stay.
    let credit = Money::new(Es, -3800, "USD");
    assert_eq!(
        (credit.text().as_str(), credit.word()),
        ("(38,00\u{a0}$)", Some("Saldo a favor"))
    );
    assert_eq!(
        credit.spoken(),
        "38,00 dólares estadounidenses de saldo a favor"
    );
}

/// Nobody here knows what an amount in one currency is worth in another.
#[test]
fn amounts_in_two_currencies_stand_beside_each_other() {
    for (case, amounts, expected) in [
        ("one currency", vec![("GBP", 5), ("GBP", 100)], "£1.05"),
        (
            "in the order of their codes, however they come",
            vec![("USD", 3_800), ("EUR", 1_000), ("USD", 200)],
            "€10.00 + $40.00",
        ),
        (
            "whichever way the letters are written, it is the same money",
            vec![("usd", 200), ("EUR", 1_000), ("USD", 3_800)],
            "€10.00 + $40.00",
        ),
        (
            "a credit in one takes nothing off the other",
            vec![("EUR", -3_800), ("USD", 3_800)],
            "(€38.00) + $38.00",
        ),
        (
            "one that comes to nothing is still there",
            vec![("EUR", 500), ("EUR", -500), ("USD", 1)],
            "€0.00 + $0.01",
        ),
        ("no amount", Vec::new(), "$0.00"),
    ] {
        assert_eq!(beside(&sums(En, amounts)), expected, "{case}");
    }
    // Each of them can be more than one amount has room for.
    let most = [("USD", i32::MAX), ("USD", i32::MAX)];
    assert_eq!(sums(En, most)[0].hundredths, 2 * i64::from(i32::MAX));
}

#[tokio::test]
async fn an_amount_is_read_out_once_and_as_a_sentence() {
    let total = Money {
        is_total: true,
        ..Money::new(En, -3800, "USD")
    };
    let visitor = crate::support::shown(maud::html! { p id="total" { (total) } }).await;
    let said = visitor.text();
    assert!(said.contains(&total.spoken()), "{said}");
    assert!(
        !said.contains("($38.00)") && !said.contains("Credit"),
        "{said}"
    );
}

#[test]
fn a_reading_says_in_words_where_it_stands() {
    let reading = |value, low, high| Reading {
        label: "Glucose",
        value: Some(value),
        text: None,
        code: None,
        unit: "mmol/L",
        low,
        high,
        said: None,
    };
    for (reading, range, tone, word, sentence, normal) in [
        (
            reading(7.4, Some(3.9), Some(5.8)),
            Range::Above,
            BadgeTone::Danger,
            "Above range",
            "7.4 mmol/L, above range",
            Some("3.9 to 5.8 mmol/L"),
        ),
        (
            reading(2.9, Some(3.5), None),
            Range::Below,
            BadgeTone::Danger,
            "Below range",
            "2.9 mmol/L, below range",
            Some("At least 3.5 mmol/L"),
        ),
        // The limits themselves are normal.
        (
            reading(5.8, Some(3.9), Some(5.8)),
            Range::In,
            BadgeTone::Success,
            "In range",
            "5.8 mmol/L, in range",
            Some("3.9 to 5.8 mmol/L"),
        ),
        (
            reading(3.9, Some(3.9), None),
            Range::In,
            BadgeTone::Success,
            "In range",
            "3.9 mmol/L, in range",
            Some("At least 3.9 mmol/L"),
        ),
        (
            reading(5.9, None, Some(5.8)),
            Range::Above,
            BadgeTone::Danger,
            "Above range",
            "5.9 mmol/L, above range",
            Some("Up to 5.8 mmol/L"),
        ),
        (
            reading(71.0, None, None),
            Range::Unknown,
            BadgeTone::Neutral,
            "No range recorded",
            "71 mmol/L, no range recorded",
            None,
        ),
    ] {
        assert_eq!(
            (reading.range(), reading.range().tone()),
            (range, tone),
            "{reading:?}"
        );
        assert_eq!(
            (reading.word(En), reading.sentence(En).as_str()),
            (word, sentence)
        );
        assert_eq!(reading.normal(En).as_deref(), normal);
    }
    // A device that could not measure sends something that is not a number.
    for value in [None, Some(f64::NAN), Some(f64::INFINITY)] {
        let nothing = Reading {
            value,
            ..reading(1.0, Some(3.9), Some(5.8))
        };
        assert_eq!(
            (nothing.range(), nothing.range().tone()),
            (Range::Absent, BadgeTone::Neutral)
        );
        assert_eq!(nothing.sentence(En), "Glucose: Not recorded");
        assert_eq!(nothing.value(En), "Not recorded");
        // What is normal is known all the same.
        assert_eq!(nothing.normal(En).as_deref(), Some("3.9 to 5.8 mmol/L"));
    }
}

#[test]
fn what_nobody_can_compare_is_not_said_to_be_without_a_range() {
    let reading = Reading {
        label: "Troponin T",
        unit: "ng/L",
        ..Reading::default()
    };
    for (reading, range, word, sentence, normal) in [
        (
            Reading {
                text: Some("<5"),
                high: Some(14.0),
                ..reading
            },
            Range::Unjudged,
            "Not known to be in range",
            "<5 ng/L, not known to be in range",
            Some("Up to 14 ng/L"),
        ),
        (
            Reading {
                value: Some(5.2),
                said: Some("Fasting below 5.6"),
                ..reading
            },
            Range::Unjudged,
            "Not known to be in range",
            "5.2 ng/L, not known to be in range",
            Some("Fasting below 5.6"),
        ),
        // Beside words the words say more, and beside a number the limits do.
        (
            Reading {
                text: Some("Trace"),
                high: Some(14.0),
                said: Some("None"),
                ..reading
            },
            Range::Unjudged,
            "Not known to be in range",
            "Trace ng/L, not known to be in range",
            Some("None"),
        ),
        (
            Reading {
                value: Some(9.0),
                high: Some(14.0),
                said: Some("None"),
                ..reading
            },
            Range::In,
            "In range",
            "9 ng/L, in range",
            Some("Up to 14 ng/L"),
        ),
        (
            Reading {
                text: Some("See comment"),
                unit: "",
                ..reading
            },
            Range::Unknown,
            "No range recorded",
            "See comment, no range recorded",
            None,
        ),
        // A ratio has no unit.
        (
            Reading {
                value: Some(1.1),
                unit: "",
                high: Some(1.2),
                ..reading
            },
            Range::In,
            "In range",
            "1.1, in range",
            Some("Up to 1.2"),
        ),
    ] {
        assert_eq!(reading.range(), range, "{reading:?}");
        assert_eq!(
            (reading.word(En), reading.sentence(En).as_str()),
            (word, sentence)
        );
        assert_eq!(reading.normal(En).as_deref(), normal);
    }
    assert_eq!(Range::Unjudged.tone(), BadgeTone::Neutral);
}

/// A machine that counts no further than 500 writes ">500", and 500 beside it. The number alone would be in range.
#[test]
fn what_stands_beside_a_number_decides_whether_it_is_in_range() {
    for (value, text, low, high, range, sentence) in [
        (500.0, "500", 70.0, 500.0, Range::In, "500 mg/dL, in range"),
        (
            500.0,
            ">500 mg/dL",
            70.0,
            500.0,
            Range::Above,
            "500 (>500) mg/dL, above range",
        ),
        (
            500.0,
            ">500",
            70.0,
            600.0,
            Range::Unjudged,
            "500 (>500) mg/dL, not known to be in range",
        ),
        (
            500.0,
            ">=500",
            70.0,
            500.0,
            Range::Unjudged,
            "500 (>=500) mg/dL, not known to be in range",
        ),
        (
            20.0,
            "<20",
            20.0,
            90.0,
            Range::Below,
            "20 (<20) mg/dL, below range",
        ),
        (
            30.0,
            "<30",
            20.0,
            90.0,
            Range::Unjudged,
            "30 (<30) mg/dL, not known to be in range",
        ),
        (
            80.0,
            "haemolysed",
            70.0,
            90.0,
            Range::Unjudged,
            "80 (haemolysed) mg/dL, not known to be in range",
        ),
        (
            95.0,
            "haemolysed",
            70.0,
            90.0,
            Range::Above,
            "95 (haemolysed) mg/dL, above range",
        ),
        // That normal begins at zero does not say that nothing can be below it.
        (
            5.0,
            "<5",
            0.0,
            90.0,
            Range::Unjudged,
            "5 (<5) mg/dL, not known to be in range",
        ),
    ] {
        let reading = Reading {
            label: "Glucose",
            value: Some(value),
            text: Some(text),
            code: None,
            unit: "mg/dL",
            low: Some(low),
            high: Some(high),
            said: None,
        };
        assert_eq!(
            (reading.range(), reading.sentence(En).as_str()),
            (range, sentence)
        );
        // With nothing to compare it with, a sign changes nothing.
        let unlimited = Reading {
            low: None,
            high: None,
            ..reading
        };
        assert_eq!(unlimited.range(), Range::Unknown, "{text}");
        let in_words = Reading {
            said: Some("Fasting below 100"),
            ..unlimited
        };
        assert_eq!(in_words.range(), Range::Unjudged, "{text}");
    }
}

/// A laboratory can send 500 with nothing but the code `>`. Whoever reads only 500 does not know that it was more.
#[test]
fn what_the_code_says_about_a_number_stands_beside_it() {
    for (code, high, range, sentence) in [
        (">", 500.0, Range::Above, "500 (>500) mg/dL, above range"),
        (
            ">",
            600.0,
            Range::Unjudged,
            "500 (>500) mg/dL, not known to be in range",
        ),
        ("<", 600.0, Range::In, "500 (<500) mg/dL, in range"),
        // The test has failed.
        (
            "QCF",
            600.0,
            Range::Unjudged,
            "500 mg/dL, not known to be in range",
        ),
        // What the laboratory calls it is said by whoever shows the value.
        ("HH", 600.0, Range::In, "500 mg/dL, in range"),
    ] {
        let reading = Reading {
            value: Some(500.0),
            code: Some(code),
            unit: "mg/dL",
            high: Some(high),
            ..Reading::default()
        };
        assert_eq!(
            (reading.range(), reading.sentence(En).as_str()),
            (range, sentence)
        );
    }
    // When the words say the opposite, both are there for whoever has to find out which of them is wrong.
    let contradicted = Reading {
        value: Some(500.0),
        text: Some("<500"),
        code: Some(">"),
        unit: "mg/dL",
        high: Some(600.0),
        ..Reading::default()
    };
    assert_eq!(
        contradicted.sentence(En),
        "500 (>500, <500) mg/dL, not known to be in range"
    );
}

#[test]
fn a_number_and_a_title_are_written_the_way_people_know_them() {
    assert_eq!(mrn("  or-100482 "), "OR-100482");
    assert_eq!(
        with_credential("Alex Example", Some("MD")),
        "Alex Example, MD"
    );
    assert_eq!(with_credential("Alex Example", Some("")), "Alex Example");
    assert_eq!(with_credential("Alex Example", None), "Alex Example");
}

#[test]
fn a_table_for_a_spreadsheet_stays_a_table_and_runs_nothing() {
    let rows = [
        vec!["Name", "Note"],
        vec!["Patientsson, Tess", "said \"no\""],
        vec!["two\nlines", "two\rlines"],
        // Each of these begins a formula, or lets one begin.
        vec!["=1+1", "+1"],
        vec!["-1", "@SUM(A1)"],
        vec!["\t=1", "\r=1"],
        vec!["a=1", "Söhne"],
    ];
    let expected = "Name,Note\r\n\"Patientsson, Tess\",\"said \"\"no\"\"\"\r\n\"two\nlines\",\"two\rlines\"\r\n\
                    '=1+1,'+1\r\n'-1,'@SUM(A1)\r\n'\t=1,\"'\r=1\"\r\na=1,Söhne";
    assert_eq!(String::from_utf8(csv(rows)).unwrap(), expected);
    assert_eq!(csv([vec!["Name"]]), b"Name");
    assert!(csv(Vec::<Vec<String>>::new()).is_empty());
}

#[test]
fn a_unit_is_written_the_way_people_say_it() {
    let written = [
        ("mm[Hg]", "mmHg"),
        ("Cel", "°C"),
        ("[lb_av]", "lb"),
        ("{dose}", "dose"),
        ("m[IU]/L", "mIU/L"),
        ("10*9/L", "x10^9/L"),
        ("mL/min/{1.73_m2}", "mL/min/1.73 m2"),
    ];
    for (code, words) in written {
        assert_eq!(unit(code), words);
    }
    // What nobody has listed is not changed, because a wrong unit is worse than an odd one.
    for code in [
        "mmol/L",
        "/min",
        "ug/kg/min",
        "%{saturation}",
        "[foz_us]",
        "",
    ] {
        assert_eq!(unit(code), code);
    }
}
