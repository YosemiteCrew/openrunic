//! The reader's job is not to be permissive. It is to refuse anything it cannot vouch for, so that no
//! mapper ever runs against a document whose own self-checks disagree with its contents.

use openrunic_x12::{
    ControlNumbers, Delimiters, EnvelopeLevel, EnvelopeOptions, Error, FunctionalGroupDraft,
    Interchange, InterchangeDraft, TradingPartner, TransactionDraft, UsageIndicator,
    read_interchange, read_segments, remittance, write_interchange, write_segment,
};

use crate::{Outcome, WELL_FORMED, body, edit, error_of, fixture, instant, kind_of};

#[test]
fn reconciles_the_envelope_of_every_well_formed_document() -> Outcome {
    for (name, set) in WELL_FORMED {
        let interchange = read_interchange(&fixture(name))?;

        assert_eq!(interchange.usage_indicator, "T", "{name}");
        assert_eq!(interchange.groups.len(), 1, "{name}");
        let transaction = interchange.transaction(set)?;
        assert_eq!(transaction.set_identifier, set);
        assert!(!transaction.segments.is_empty(), "{name}");
    }
    Ok(())
}

#[test]
fn exposes_the_group_header_a_partner_keys_on() -> Outcome {
    let interchange = read_interchange(&fixture("837p-single-line"))?;
    let headers: Vec<_> = interchange
        .groups
        .iter()
        .map(|group| {
            [
                &group.functional_identifier,
                &group.application_sender,
                &group.application_receiver,
                &group.date,
                &group.time,
                &group.control_number,
                &group.version,
            ]
        })
        .collect();

    assert_eq!(
        headers,
        [[
            "HC",
            "CEDARHOLLOW",
            "ROUTINGSVC",
            "20260316",
            "1405",
            "1",
            "005010X222A1"
        ]]
    );
    let transaction = interchange.transaction("837")?;
    assert_eq!(transaction.control_number, "0001");
    assert_eq!(transaction.implementation_convention, "005010X222A1");
    assert_eq!(transaction.start_index, 2);
    Ok(())
}

#[test]
fn hands_the_mapper_only_the_body() -> Outcome {
    let segments = body(&fixture("999-accepted"), "999")?;
    let tags: Vec<&str> = segments
        .iter()
        .map(|segment| segment.tag.as_str())
        .collect();

    assert_eq!(tags, ["AK1", "AK2", "IK5", "AK9"]);
    Ok(())
}

#[test]
fn reports_a_transaction_set_the_interchange_does_not_carry() -> Outcome {
    let interchange = read_interchange(&fixture("999-accepted"))?;
    assert_eq!(
        error_of(interchange.transaction("835")),
        "[unsupported_transaction] expected a 835 transaction set, the interchange carries 999"
    );

    let empty = Interchange {
        groups: vec![],
        ..interchange
    };
    assert_eq!(
        error_of(empty.transaction("835")),
        "[unsupported_transaction] expected a 835 transaction set, the interchange carries none"
    );
    Ok(())
}

/// Reading the first alone would leave the payments in the second unposted, and nobody would know.
#[test]
fn refuses_to_pass_over_a_second_document() -> Outcome {
    let base = fixture("835-full-payment");
    let (before, sets) = base.split_once("ST*").unwrap_or_default();
    let (set, after) = sets.split_once("GE*1*").unwrap_or_default();
    let two = format!("{before}ST*{set}ST*{set}GE*2*{after}");

    let interchange = read_interchange(&two)?;
    let carried: Vec<usize> = interchange
        .groups
        .iter()
        .map(|group| group.transactions.len())
        .collect();
    assert_eq!(carried, [2]);
    assert_eq!(
        error_of(remittance::decode(&two)),
        "[unexpected_segment] (segment ST #30) another 835 transaction set follows the first, and only one can be read"
    );

    let elsewhere = base.replace('*', "|").replace('~', "'");
    for second in [base.clone(), format!("\r\n\u{1a}~{base}"), elsewhere] {
        assert_eq!(
            kind_of(remittance::decode(&format!("{base}{second}"))),
            "unexpected_segment"
        );
    }
    assert_eq!(
        error_of(read_interchange(&format!("{base}{base}"))),
        "[unexpected_segment] (segment ISA #32) another interchange follows the first, and only one can be read"
    );
    // What some systems put at the end of every file is not a document.
    assert_eq!(
        remittance::decode(&format!("{base}\r\n\u{1a}"))?,
        remittance::decode(&base)?
    );
    Ok(())
}

/// The error a changed copy of the baseline claim is refused with.
fn refusal(from: &str, to: &str) -> String {
    error_of(read_interchange(&edit(
        &fixture("837p-single-line"),
        from,
        to,
    )))
}

#[test]
fn rejects_a_document_it_cannot_tokenize() {
    assert_eq!(
        error_of(read_interchange("")),
        "[empty_input] the interchange is empty"
    );
    assert_eq!(
        refusal("*:~", "*::"),
        "[malformed_envelope] the four delimiters must be four distinct characters"
    );
    assert_eq!(
        refusal("ISA*", "ISX*"),
        "[malformed_envelope] the interchange does not begin with an ISA segment"
    );
    // A terminator that occurs in the tag itself leaves no ISA to read.
    assert_eq!(
        refusal("*:~", "*:S"),
        "[malformed_envelope] (segment I #0) the first segment is not ISA"
    );
}

#[test]
fn rejects_a_count_that_disagrees_with_what_is_there() {
    use EnvelopeLevel::{Group, Interchange, Transaction};
    let base = fixture("837p-single-line");
    let mismatch = |level, declared, actual| {
        Some(Error::CountMismatch {
            level,
            declared,
            actual,
        })
    };

    assert_eq!(
        read_interchange(&fixture("malformed-se-count")).err(),
        mismatch(Transaction, Some(99), 29)
    );
    for (from, to, expected) in [
        ("IEA*1*", "IEA*2*", mismatch(Interchange, Some(2), 1)),
        ("GE*1*1~", "GE*3*1~", mismatch(Group, Some(3), 1)),
        // Something that is not a count is reported as that, not as zero.
        ("SE*29*", "SE*many*", mismatch(Transaction, None, 29)),
        ("SE*29*", "SE**", mismatch(Transaction, None, 29)),
        ("SE*29*", "SE*29e0*", mismatch(Transaction, None, 29)),
        ("GE*1*1~", "GE*+1*1~", mismatch(Group, None, 1)),
        ("IEA*1*", "IEA*1e0*", mismatch(Interchange, None, 1)),
    ] {
        assert_eq!(read_interchange(&edit(&base, from, to)).err(), expected);
    }
    assert_eq!(
        refusal("SE*29*", "SE*30*"),
        "[count_mismatch] SE01 does not match the number of segments in the transaction set"
    );
    assert_eq!(
        refusal("GE*1*1~", "GE*3*1~"),
        "[count_mismatch] GE01 does not match the number of transaction sets present"
    );
    assert_eq!(
        refusal("IEA*1*", "IEA*2*"),
        "[count_mismatch] IEA01 does not match the number of functional groups present"
    );
}

/// The signature of two interchanges spliced together by a broken transport.
#[test]
fn rejects_a_trailer_that_does_not_echo_its_header() {
    assert_eq!(
        read_interchange(&fixture("malformed-control-mismatch")).err(),
        Some(Error::ControlMismatch {
            level: EnvelopeLevel::Interchange,
            header: "000100001".into(),
            trailer: "000100009".into(),
        })
    );
    assert_eq!(
        refusal("*000100001~", "*000100009~"),
        "[control_mismatch] IEA02 does not echo ISA13"
    );
    assert_eq!(
        refusal("GE*1*1~", "GE*1*9~"),
        "[control_mismatch] GE02 does not echo GS06"
    );
    assert_eq!(
        refusal("SE*29*0001~", "SE*29*0009~"),
        "[control_mismatch] SE02 does not echo ST02"
    );
}

#[test]
fn rejects_a_segment_where_the_envelope_does_not_allow_one() {
    assert_eq!(
        refusal("GS*HC*", "ZZZ*1~GS*HC*"),
        "[unexpected_segment] (segment ZZZ #1) expected GS or IEA at the interchange level, found ZZZ"
    );
    assert_eq!(
        refusal("ST*837*", "ZZZ*1~ST*837*"),
        "[unexpected_segment] (segment ZZZ #2) expected ST or GE inside a functional group, found ZZZ"
    );
    assert_eq!(
        refusal("SE*29*0001~", ""),
        "[unexpected_segment] (segment GE #30) the transaction set is not terminated by SE before GE"
    );
    for closing in ["ST*837*0002~", "IEA*1*000100001~"] {
        let refused = refusal("SE*29*0001~", closing);
        assert!(refused.contains("is not terminated by SE"), "{refused}");
    }
}

#[test]
fn rejects_a_document_that_stops_before_a_trailer() {
    assert_eq!(
        refusal("SE*29*0001~GE*1*1~IEA*1*000100001~", ""),
        "[malformed_envelope] (segment ST #2) the transaction set has no SE trailer"
    );
    assert_eq!(
        refusal("GE*1*1~IEA*1*000100001~", ""),
        "[malformed_envelope] (segment GS #1) the functional group has no GE trailer"
    );
    assert_eq!(
        refusal("IEA*1*000100001~", ""),
        "[malformed_envelope] (segment ISA #31) the interchange has no IEA trailer"
    );
}

/// Rebuilds a document from nothing but its parsed tree.
fn rebuilt(interchange: &Interchange) -> Result<String, Error> {
    let isa = &interchange.isa;
    let number = |text: &str| text.parse().unwrap_or_default();
    let first = interchange.groups.first();
    let partner = |at: usize, application_id: Option<&String>| TradingPartner {
        qualifier: isa.simple(at).to_owned(),
        id: isa.simple(at + 1).trim_end().to_owned(),
        application_id: application_id.cloned().unwrap_or_default(),
    };
    let options = EnvelopeOptions {
        sender: partner(5, first.map(|group| &group.application_sender)),
        receiver: partner(7, first.map(|group| &group.application_receiver)),
        usage: UsageIndicator::Test,
        control_numbers: ControlNumbers {
            interchange: number(&interchange.control_number),
            group: first.map_or(0, |group| number(&group.control_number)),
            transaction_start: first
                .and_then(|group| group.transactions.first())
                .map_or(0, |transaction| number(&transaction.control_number)),
        },
        delimiters: interchange.delimiters,
    };
    write_interchange(&InterchangeDraft {
        options: &options,
        created: instant("2026-03-16T14:05:00Z"),
        groups: interchange
            .groups
            .iter()
            .map(|group| FunctionalGroupDraft {
                functional_identifier: group.functional_identifier.clone(),
                version: group.version.clone(),
                transactions: group
                    .transactions
                    .iter()
                    .map(|transaction| TransactionDraft {
                        set_identifier: transaction.set_identifier.clone(),
                        implementation_convention: transaction.implementation_convention.clone(),
                        segments: transaction.segments.clone(),
                    })
                    .collect(),
            })
            .collect(),
    })
}

#[test]
fn writes_every_document_back_byte_for_byte() -> Outcome {
    for (name, _) in WELL_FORMED {
        let raw = fixture(name);
        assert_eq!(rebuilt(&read_interchange(&raw)?)?, raw, "{name}");

        let delimiters = Delimiters::default();
        let segments = read_segments(&raw, delimiters);
        let written = segments
            .iter()
            .map(|segment| write_segment(segment, delimiters));
        assert_eq!(written.collect::<String>(), raw, "{name}");
    }
    Ok(())
}
