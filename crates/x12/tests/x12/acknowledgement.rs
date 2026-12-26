use openrunic_x12::acknowledgement::{
    AcknowledgedGroup, Acknowledgement, ElementError, GroupAck, SegmentError, TransactionAck,
    decode,
};

use crate::{Outcome, edit, fixture, invalid, kind_of, refused, resize};

fn some(text: &str) -> Option<String> {
    Some(text.into())
}

fn faults(report: &Acknowledgement) -> Vec<String> {
    let transactions = report.transactions.iter();
    transactions.flat_map(TransactionAck::faults).collect()
}

fn element_errors(report: &Acknowledgement) -> Vec<&ElementError> {
    report
        .transactions
        .iter()
        .flat_map(|transaction| &transaction.segment_errors)
        .flat_map(|failed| &failed.element_errors)
        .collect()
}

#[test]
fn reads_a_clean_acknowledgement_whole() -> Outcome {
    let report = decode(&fixture("999-accepted"))?;

    assert_eq!(
        report,
        Acknowledgement {
            functional_group: AcknowledgedGroup {
                identifier: "HC".into(),
                control_number: "1".into(),
                version: some("005010X222A1"),
            },
            transactions: vec![TransactionAck {
                set_identifier: "837".into(),
                control_number: "0001".into(),
                implementation_convention: some("005010X222A1"),
                acknowledgement_code: "A".into(),
                error_codes: vec![],
                segment_errors: vec![],
            }],
            group: GroupAck {
                acknowledgement_code: "A".into(),
                sets_included: 1,
                sets_received: 1,
                sets_accepted: 1,
                error_codes: vec![],
            },
            control_numbers: report.control_numbers.clone(),
        }
    );
    assert!(report.accepted());
    assert!(report.transactions.iter().all(TransactionAck::accepted));
    assert!(faults(&report).is_empty());
    Ok(())
}

#[test]
fn names_the_exact_segments_and_elements_that_failed() -> Outcome {
    let report = decode(&fixture("999-rejected"))?;
    let element = |position, component, reference: &str, value: &str| ElementError {
        element_position: position,
        component_position: component,
        repeat_position: None,
        reference_number: some(reference),
        error_code: "7".into(),
        bad_value: some(value),
    };

    assert_eq!(
        report.transactions,
        [TransactionAck {
            set_identifier: "837".into(),
            control_number: "0001".into(),
            implementation_convention: some("005010X222A1"),
            acknowledgement_code: "R".into(),
            error_codes: vec!["5".into()],
            segment_errors: vec![
                SegmentError {
                    segment_id: "NM1".into(),
                    segment_position: 8,
                    loop_identifier: some("2010AA"),
                    error_code: some("8"),
                    element_errors: vec![element(9, None, "67", "19028746")],
                },
                SegmentError {
                    segment_id: "SV1".into(),
                    segment_position: 31,
                    loop_identifier: some("2400"),
                    error_code: some("8"),
                    element_errors: vec![element(1, Some(2), "234", "9921X")],
                },
            ],
        }]
    );
    assert_eq!(report.group.acknowledgement_code, "R");
    assert_eq!(report.group.sets_accepted, 0);
    assert_eq!(report.group.error_codes, ["5"]);
    assert!(!report.accepted());
    assert!(!report.transactions.iter().any(TransactionAck::accepted));
    assert_eq!(
        faults(&report),
        [
            "NM1 at position 8 (8), element 9 (7)",
            "SV1 at position 31 (8), element 1 (7)"
        ]
    );
    Ok(())
}

/// The claim is being adjudicated and the errors are advisory. Treating this as a failure would stall
/// claims that are in fact being paid.
#[test]
fn counts_accepted_with_errors_as_advanced() -> Outcome {
    let report = decode(&edit(&fixture("999-rejected"), "IK5*R*5~", "IK5*E*5~"))?;
    assert!(report.transactions.iter().all(TransactionAck::accepted));
    Ok(())
}

#[test]
fn describes_a_segment_error_with_no_element_or_no_code() -> Outcome {
    let base = fixture("999-rejected");

    let bare = decode(&resize(&base, "IK4*1:2*234*7*9921X~", ""))?;
    assert_eq!(
        faults(&bare),
        [
            "NM1 at position 8 (8), element 9 (7)",
            "SV1 at position 31 (8)"
        ]
    );
    let uncoded = decode(&edit(&base, "IK3*NM1*8*2010AA*8~", "IK3*NM1*8*2010AA~"))?;
    assert_eq!(
        faults(&uncoded).first().map(String::as_str),
        Some("NM1 at position 8, element 9 (7)")
    );
    Ok(())
}

#[test]
fn reads_an_error_inside_a_repeating_element() -> Outcome {
    let report = decode(&edit(&fixture("999-rejected"), "IK4*1:2*", "IK4*1:2:3*"))?;
    let repeats: Vec<_> = element_errors(&report)
        .iter()
        .map(|error| error.repeat_position)
        .collect();
    assert_eq!(repeats, [None, Some(3)]);
    Ok(())
}

#[test]
fn refuses_a_position_that_is_not_a_positive_integer() {
    let base = fixture("999-rejected");
    let oversized = "9".repeat(400);
    let segment = "IK3*NM1*8*";
    let element = "IK4*1:2*";
    for (from, to, expected) in [
        (segment, "IK3*NM1*8e0*".to_owned(), refused("IK3", 2, "8e0")),
        (segment, "IK3*NM1*0*".to_owned(), refused("IK3", 2, "0")),
        (segment, "IK3*NM1*+8*".to_owned(), refused("IK3", 2, "+8")),
        (segment, "IK3*NM1**".to_owned(), refused("IK3", 2, "")),
        (
            segment,
            format!("IK3*NM1*{oversized}*"),
            refused("IK3", 2, &oversized),
        ),
        (element, "IK4*1e0:2*".to_owned(), refused("IK4", 1, "1e0")),
        (element, "IK4*1:2e0*".to_owned(), refused("IK4", 1, "2e0")),
        (element, "IK4*1:2:3e0*".to_owned(), refused("IK4", 1, "3e0")),
    ] {
        assert_eq!(invalid(decode(&edit(&base, from, &to))), expected, "{to}");
    }
    assert_eq!(
        kind_of(decode(&fixture("277-accepted"))),
        "unsupported_transaction"
    );
}

/// Both verdicts end with five optional codes. What a sender adds after them has no meaning here.
#[test]
fn reads_the_five_codes_that_follow_a_verdict() -> Outcome {
    let edited = edit(&fixture("999-rejected"), "IK5*R*5~", "IK5*R*1*2**4*5*6~");
    let report = decode(&edit(&edited, "AK9*R*1*1*0*5~", "AK9*R*1*1*0*1*2*3**5*6~"))?;
    let codes: Vec<_> = report
        .transactions
        .iter()
        .map(|transaction| transaction.error_codes.join(" "))
        .collect();

    assert_eq!(codes, ["1 2 4 5"]);
    assert_eq!(report.group.error_codes, ["1", "2", "3", "5"]);
    Ok(())
}

#[test]
fn reads_an_unreadable_group_count_as_zero() -> Outcome {
    let base = fixture("999-rejected");
    for count in ["", "many", "-1", "+1"] {
        let counts = format!("AK9*R*{count}*1*0*5~");
        let report = decode(&edit(&base, "AK9*R*1*1*0*5~", &counts))?;
        assert_eq!(report.group.sets_included, 0, "{count}");
        assert_eq!(report.group.sets_received, 1);
    }
    Ok(())
}

/// An error that names no transaction set, or no segment, is about nothing.
#[test]
fn passes_over_detail_that_belongs_to_nothing() -> Outcome {
    let base = fixture("999-rejected");

    let no_set = decode(&resize(&base, "AK2*837*0001*005010X222A1~", ""))?;
    assert!(no_set.transactions.is_empty());
    assert_eq!(no_set.group.acknowledgement_code, "R");

    let no_segment = decode(&resize(&base, "IK3*NM1*8*2010AA*8~", ""))?;
    assert_eq!(element_errors(&no_segment).len(), 1);

    let late = decode(&resize(&base, "IK5*R*5~", "IK5*R*5~IK4*3*1*7~"))?;
    assert_eq!(element_errors(&late).len(), 2);

    let after = decode(&resize(&base, "~SE*", "~IK3*CLM*1~IK5*A~SE*"))?;
    assert_eq!(after, decode(&base)?);
    Ok(())
}

#[test]
fn passes_over_a_segment_it_does_not_know_and_a_missing_header() -> Outcome {
    let context = "CTX*SITUATIONAL TRIGGER*NM1**8**66~IK5*R*5~";
    let known = resize(&fixture("999-rejected"), "IK5*R*5~", context);
    assert_eq!(faults(&decode(&known)?).len(), 2);

    let bare = resize(&fixture("999-accepted"), "AK1*HC*1*005010X222A1~", "");
    assert_eq!(
        decode(&bare)?.functional_group,
        AcknowledgedGroup::default()
    );
    Ok(())
}
