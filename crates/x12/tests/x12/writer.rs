//! The point of the writer is that SE01, GE01 and IEA01 are computed rather than supplied, so no mapper
//! can get them wrong.

use openrunic_x12::{
    ControlNumbers, Delimiters, Element, EnvelopeOptions, Error, FunctionalGroupDraft,
    InterchangeDraft, Segment, TradingPartner, TransactionDraft, UsageIndicator, read_interchange,
    write_interchange,
};

use crate::{Outcome, error_of, instant, invalid, path_of, refused};

fn segment<const N: usize>(tag: &str, elements: [&str; N]) -> Segment {
    Segment {
        tag: tag.into(),
        elements: elements.map(Into::into).to_vec(),
    }
}

fn filler(count: usize) -> Vec<Segment> {
    let numbered = |index: usize| segment("REF", ["ZZ", &index.to_string()]);
    (1..=count).map(numbered).collect()
}

fn group(bodies: Vec<Vec<Segment>>) -> FunctionalGroupDraft {
    let transaction = |segments| TransactionDraft {
        set_identifier: "837".into(),
        implementation_convention: "X".into(),
        segments,
    };
    FunctionalGroupDraft {
        functional_identifier: "HC".into(),
        version: "005010X222A1".into(),
        transactions: bodies.into_iter().map(transaction).collect(),
    }
}

fn partner(id: &str, application_id: &str) -> TradingPartner {
    TradingPartner {
        qualifier: "ZZ".into(),
        id: id.into(),
        application_id: application_id.into(),
    }
}

fn options() -> EnvelopeOptions {
    EnvelopeOptions {
        sender: partner("SENDERID", "SENDERAPP"),
        receiver: partner("RECEIVERID", "RECEIVERAPP"),
        usage: UsageIndicator::Test,
        control_numbers: ControlNumbers {
            interchange: 5,
            group: 9,
            transaction_start: 3,
        },
        delimiters: Delimiters::default(),
    }
}

fn write(options: &EnvelopeOptions, groups: Vec<FunctionalGroupDraft>) -> Result<String, Error> {
    write_interchange(&InterchangeDraft {
        options,
        created: instant("2026-03-16T14:05:00Z"),
        groups,
    })
}

fn write_body(segments: Vec<Segment>) -> Result<String, Error> {
    write(&options(), vec![group(vec![segments])])
}

#[test]
fn writes_a_header_of_exactly_106_characters() -> Outcome {
    let written = write_body(filler(4))?;

    assert!(written.starts_with(concat!(
        "ISA*00*          *00*          *ZZ*SENDERID       *ZZ*RECEIVERID     ",
        "*260316*1405*^*00501*000000005*0*T*:~GS*"
    )));
    assert_eq!(written.find('~'), Some(105));
    Ok(())
}

#[test]
fn marks_a_live_document_as_live() -> Outcome {
    let live = EnvelopeOptions {
        usage: UsageIndicator::Production,
        ..options()
    };
    assert!(write(&live, vec![group(vec![filler(1)])])?.contains("*0*P*:~"));
    Ok(())
}

/// A service date must not move because the server is somewhere else.
#[test]
fn stamps_the_document_in_utc() -> Outcome {
    let written = write_interchange(&InterchangeDraft {
        options: &options(),
        created: instant("2026-03-17T00:45:00+01:00"),
        groups: vec![group(vec![filler(1)])],
    })?;

    assert!(written.contains("*260316*2345*"));
    assert!(written.contains("*20260316*2345*"));
    Ok(())
}

#[test]
fn numbers_and_counts_everything_itself() -> Outcome {
    let written = write(
        &options(),
        vec![group(vec![filler(2), filler(5)]), group(vec![filler(1)])],
    )?;

    for expected in [
        "GS*HC*SENDERAPP*RECEIVERAPP*20260316*1405*9*X*005010X222A1~",
        "ST*837*0003*X~",
        "SE*4*0003~",
        "ST*837*0004*X~",
        "SE*7*0004~GE*2*9~",
        "SE*3*0003~GE*1*10~IEA*2*000000005~",
    ] {
        assert!(written.contains(expected), "{expected}");
    }
    assert_eq!(read_interchange(&written)?.groups.len(), 2);
    Ok(())
}

#[test]
fn honours_partner_specific_delimiters_end_to_end() -> Outcome {
    let delimiters = Delimiters {
        element: '|',
        component: '+',
        repetition: '!',
        segment: '\'',
    };
    let partner = EnvelopeOptions {
        delimiters,
        ..options()
    };
    let written = write(&partner, vec![group(vec![filler(1)])])?;

    assert!(written.starts_with("ISA|00|"));
    assert!(written.ends_with("IEA|1|000000005'"));
    let interchange = read_interchange(&written)?;
    assert_eq!(interchange.delimiters, delimiters);
    assert_eq!(interchange.isa.simple(16), "+");
    Ok(())
}

#[test]
fn refuses_an_envelope_a_partner_would_reject() {
    let body = || vec![group(vec![filler(1)])];
    let with = |change: fn(&mut EnvelopeOptions)| {
        let mut changed = options();
        change(&mut changed);
        write(&changed, body())
    };

    assert_eq!(path_of(write(&options(), vec![])), "groups");
    assert_eq!(
        path_of(write(
            &options(),
            vec![group(vec![filler(1)]), group(vec![])]
        )),
        "groups.1.transactions"
    );
    assert_eq!(
        error_of(with(|options| options.delimiters.component = '*')),
        "[malformed_envelope] the four delimiters must be four distinct characters"
    );
    assert_eq!(
        path_of(with(|options| options.sender.id.clear())),
        "sender.id"
    );
    assert_eq!(
        path_of(with(|options| options.receiver.id = "X".repeat(16))),
        "receiver.id"
    );
    assert!(with(|options| options.receiver.id = "X".repeat(15)).is_ok());
    assert_eq!(
        path_of(with(|options| options.sender.qualifier = "Z".into())),
        "sender.qualifier"
    );
}

/// Zero is almost always an uninitialised counter, and ten digits do not fit.
#[test]
fn refuses_a_control_number_that_cannot_be_written() {
    const LARGEST: u32 = 999_999_999;
    let numbered = |interchange, group, transaction_start, groups| {
        let options = EnvelopeOptions {
            control_numbers: ControlNumbers {
                interchange,
                group,
                transaction_start,
            },
            ..options()
        };
        path_of(write(&options, groups))
    };
    let one = || group(vec![filler(1)]);
    let two = || group(vec![filler(1), filler(1)]);

    for (numbers, groups, refused) in [
        ((0, 1, 1), vec![one()], "control_numbers.interchange"),
        ((1, LARGEST + 1, 1), vec![one()], "control_numbers.group"),
        ((1, 1, 0), vec![one()], "control_numbers.transaction_start"),
        ((LARGEST, LARGEST, LARGEST), vec![one()], "None"),
        // The numbers after the first are written too.
        ((1, LARGEST, 1), vec![one(), one()], "control_numbers.group"),
        (
            (1, 1, LARGEST),
            vec![two()],
            "control_numbers.transaction_start",
        ),
        // Nothing comes after the largest number there is.
        ((1, u32::MAX, 1), vec![one()], "control_numbers.group"),
        (
            (1, 1, u32::MAX),
            vec![one()],
            "control_numbers.transaction_start",
        ),
    ] {
        let (interchange, group, transaction_start) = numbers;
        let found = numbered(interchange, group, transaction_start, groups);
        assert_eq!(found, refused, "{numbers:?}");
    }
}

/// X12 has no escape, so a separator inside an element IS a separator. Written out, a member id of
/// `A*B` shifts every element after it and the claim goes out for whatever identifier lands there. A
/// claim that cannot be encoded is a work item; one encoded for somebody else's member id is a payment.
#[test]
fn refuses_a_value_that_carries_a_delimiter() {
    let member = |value| {
        vec![
            segment("REF", ["ZZ", "1"]),
            segment("NM1", ["IL", "1", value]),
        ]
    };

    for (value, name) in [
        ("MEMBER*ID", "element"),
        ("SMITH~REF", "segment"),
        ("AUTH:FORGED", "component"),
    ] {
        let result = write_body(member(value));
        assert!(error_of(result.clone()).contains(&format!("{name} delimiter")));
        assert_eq!(invalid(result), refused("NM1", 3, value));
    }
    // ISA, GS, ST and one REF come first.
    assert_eq!(
        error_of(write_body(member("MEMBER*ID"))),
        "[invalid_element] (03 of segment NM1 #4) element 3 of NM1 contains the element delimiter, which would split it into fields this document does not mean"
    );
}

#[test]
fn checks_inside_a_composite_and_in_the_tag() {
    let composite = Segment {
        tag: "HI".into(),
        elements: vec![Element::from(["ABK", "K92.2~SE*99*0001"])],
    };
    assert_eq!(
        invalid(write_body(vec![composite])),
        refused("HI", 1, "K92.2~SE*99*0001")
    );
    assert!(
        error_of(write_body(vec![segment("RE*F", ["ZZ", "1"])]))
            .contains("the segment tag \"RE*F\" contains an X12 delimiter")
    );
}

#[test]
fn checks_the_partner_identifiers_in_the_header_too() {
    let mut forged = options();
    forged.receiver.id = "NWMH1*ZZ".into();

    assert_eq!(
        invalid(write(&forged, vec![group(vec![filler(1)])])),
        refused("ISA", 8, "NWMH1*ZZ       ")
    );
}

/// This codec never splits on it, and EB03 on a 271 carries repeated codes exactly that way.
#[test]
fn allows_the_repetition_separator() -> Outcome {
    let written = write_body(vec![segment("EB", ["1", "", "AL^30^35"])])?;
    assert!(written.contains("EB*1**AL^30^35~"));
    Ok(())
}
