use openrunic_x12::{
    Delimiters, Element, Error, Location, Segment, format_amount, parse_amount, parse_date,
    parse_number, read_segments, write_segment,
};

use crate::{Outcome, day, error_of, fixture, kind_of};

#[test]
fn reads_all_four_separators_out_of_a_real_header() -> Outcome {
    assert_eq!(
        Delimiters::detect(&fixture("837p-single-line"))?,
        Delimiters::default()
    );

    let exotic = fixture("837p-single-line")
        .replace('*', "|")
        .replace('~', "'")
        .replacen("|:", "|+", 1);
    assert_eq!(
        Delimiters::detect(&exotic)?,
        Delimiters {
            element: '|',
            component: '+',
            repetition: '^',
            segment: '\'',
        }
    );
    Ok(())
}

#[test]
fn rejects_a_header_it_cannot_read_rather_than_guessing_separators() {
    assert_eq!(
        error_of(Delimiters::detect("")),
        "[empty_input] the interchange is empty"
    );
    assert_eq!(
        error_of(Delimiters::detect("GS*HC*A*B~")),
        "[malformed_envelope] the interchange does not begin with an ISA segment"
    );
    assert_eq!(
        error_of(Delimiters::detect(&fixture("malformed-truncated-isa"))),
        "[malformed_envelope] (segment ISA #0) the ISA header is 60 characters, expected 106"
    );
}

/// A document whose element and segment separators are the same character cannot be tokenized, and
/// pretending otherwise would turn a transport bug into a mis-posted payment.
#[test]
fn rejects_any_two_separators_that_collide() {
    let good = Delimiters::default();
    for bad in [
        Delimiters {
            segment: '*',
            ..good
        },
        Delimiters {
            component: '*',
            ..good
        },
        Delimiters {
            repetition: ':',
            ..good
        },
        Delimiters {
            segment: '^',
            ..good
        },
    ] {
        assert_eq!(
            error_of(bad.validated()),
            "[malformed_envelope] the four delimiters must be four distinct characters"
        );
    }
    assert_eq!(good.validated(), Ok(good));
}

fn clm() -> Segment {
    let mut elements: Vec<Element> = ["CLM1", "148", "", ""].map(Into::into).to_vec();
    elements.extend([["11", "B", "1"].into(), "Y".into()]);
    Segment {
        tag: "CLM".into(),
        elements,
    }
}

fn written(source: &Segment) -> String {
    write_segment(source, Delimiters::default())
}

#[test]
fn reads_elements_and_components_by_their_one_based_position() {
    let claim = clm();

    assert_eq!(claim.simple(1), "CLM1");
    assert_eq!(claim.simple(2), "148");
    assert_eq!(claim.simple(5), "11");
    assert_eq!(claim.component(5, 3), "1");
    assert_eq!(claim.component(1, 1), "CLM1");
}

/// X12 does not distinguish "omitted" from "present but empty".
#[test]
fn reads_anything_absent_as_empty() {
    let claim = clm();

    assert_eq!(claim.simple(3), "");
    assert_eq!(claim.simple(99), "");
    assert_eq!(claim.simple(0), "");
    assert_eq!(claim.component(5, 9), "");
    assert_eq!(claim.component(5, 0), "");
    assert_eq!(claim.component(1, 2), "");
    let bare = Segment {
        tag: "SVC".into(),
        elements: vec![Element::Composite(vec![])],
    };
    assert_eq!(bare.simple(1), "");
}

#[test]
fn drops_trailing_empty_elements_and_keeps_interior_ones() {
    assert_eq!(written(&clm()), "CLM*CLM1*148***11:B:1*Y~");
    let trailing = Segment {
        tag: "REF".into(),
        elements: ["F8", "ABC", "", ""].map(Into::into).to_vec(),
    };
    assert_eq!(written(&trailing), "REF*F8*ABC~");
    let empty = Segment {
        tag: "LS".into(),
        elements: vec!["".into()],
    };
    assert_eq!(written(&empty), "LS~");
}

#[test]
fn reads_a_pretty_printed_document_as_if_it_were_one_line() {
    let raw = fixture("999-accepted");
    let plain = read_segments(&raw, Delimiters::default());

    assert_eq!(plain.len(), 10);
    for ending in ["~\n", "~\r\n", "~\n\t  "] {
        let printed = raw.replace('~', ending);
        assert_eq!(read_segments(&printed, Delimiters::default()), plain);
    }
}

/// ISA elements are space-padded to a fixed width, and that padding is data.
#[test]
fn keeps_the_padding_inside_and_at_the_end_of_a_header() {
    let first = |raw: &str| read_segments(raw, Delimiters::default()).into_iter().next();
    let sender = first(&fixture("837p-single-line")).map(|isa| isa.simple(6).to_owned());
    assert_eq!(sender.as_deref(), Some("CEDARHOLLOW    "));

    let padded = first("ISA*00*          ~").map(|isa| isa.simple(2).to_owned());
    assert_eq!(padded.as_deref(), Some("          "));
}

/// ISA16 carries the component separator as a literal value.
#[test]
fn never_splits_a_header_into_components() {
    let isa = read_segments("ISA*00*:~", Delimiters::default());
    assert_eq!(isa.first().map(|isa| isa.simple(2)), Some(":"));
}

#[test]
fn writes_amounts_without_insignificant_zeros_and_keeps_the_sign() {
    for (cents, text) in [
        (14_800, "148"),
        (0, "0"),
        (33_150, "331.5"),
        (12_345, "123.45"),
        (10, ".1"),
        (5, ".05"),
        (-5, "-.05"),
        (-7_400, "-74"),
        (-1_205, "-12.05"),
        (99_999_999, "999999.99"),
    ] {
        assert_eq!(format_amount(cents), text);
        assert_eq!(parse_amount(text), Some(cents));
    }
}

/// Truncating would lose half a cent on every such line, forever.
#[test]
fn rounds_half_a_cent_away_from_zero() {
    for (text, cents) in [
        ("12.005", 1_201),
        ("-12.005", -1_201),
        ("1.005", 101),
        ("12.0049", 1_200),
        ("0.999", 100),
        ("0.45", 45),
        ("-.5", -50),
        (".005", 1),
        ("12.3", 1_230),
        ("012.30", 1_230),
    ] {
        assert_eq!(parse_amount(text), Some(cents), "{text}");
    }
}

/// A silently zeroed payment is worse than a failed parse.
#[test]
fn never_reads_something_that_is_not_an_amount() {
    let oversized = "9".repeat(400);
    for text in [
        "",
        "-",
        ".",
        "-.",
        "abc",
        "12.3.4",
        "1,200",
        "5.",
        "+5",
        "1e3",
        " 5",
        "--5",
        &oversized,
        "92233720368547759",
    ] {
        assert_eq!(parse_amount(text), None, "{text}");
    }
}

/// Payers really do write a twenty percent coinsurance as `.2`.
#[test]
fn reads_plain_numbers() {
    for (text, number) in [("3", 3.0), ("-1.5", -1.5), (".2", 0.2), ("-.5", -0.5)] {
        assert_eq!(parse_number(text), Some(number));
    }
    let oversized = "9".repeat(400);
    for text in [
        "", "-", ".", "5.", "n/a", "1e3", "inf", "NaN", "+3", &oversized,
    ] {
        assert_eq!(parse_number(text), None, "{text}");
    }
}

#[test]
fn reads_only_dates_that_are_on_the_calendar() {
    assert_eq!(parse_date("20260312"), Some(day("2026-03-12")));
    assert_eq!(parse_date("20240229"), Some(day("2024-02-29")));
    for text in [
        "2026031",
        "",
        "CCYYMMDD",
        "20261301",
        "20260300",
        "20260229",
        "20260431",
        "202603120",
        "+2026031",
        "2026-3-1",
    ] {
        assert_eq!(parse_date(text), None, "{text}");
    }
}

#[test]
fn names_the_kind_the_place_and_the_fault() {
    let at = |segment_tag: &str, element_position| Location {
        segment_index: 4,
        segment_tag: segment_tag.into(),
        element_position,
    };
    let invalid = Error::InvalidElement {
        message: "expected a monetary amount".into(),
        at: at("CLP", Some(3)),
        value: "x".into(),
        expected: "a monetary amount".into(),
    };
    assert_eq!(
        invalid.to_string(),
        "[invalid_element] (03 of segment CLP #4) expected a monetary amount"
    );

    let unidentified = Error::MalformedEnvelope {
        message: "broken".into(),
        at: Some(at("", None)),
    };
    assert_eq!(
        unidentified.to_string(),
        "[malformed_envelope] (segment ? #4) broken"
    );
    assert_eq!(kind_of::<()>(Err(unidentified)), "malformed_envelope");
}

/// A payer's file, padded, must not cost more than its length to read.
#[test]
fn reads_long_runs_of_padding_in_linear_time() {
    const RUN: usize = 100_000;
    let started = std::time::Instant::now();

    for raw in [
        format!("NM1*IL{}~", "\n".repeat(RUN)),
        format!("{}NM1*IL~", " ".repeat(RUN)),
        format!("NM1*IL{}", "\r\n".repeat(RUN)),
    ] {
        let tags: Vec<String> = read_segments(&raw, Delimiters::default())
            .into_iter()
            .map(|segment| segment.tag)
            .collect();
        assert_eq!(tags, ["NM1"]);
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}
