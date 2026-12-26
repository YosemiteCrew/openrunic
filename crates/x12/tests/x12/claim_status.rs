//! What matters most here is the derived answer, `accepted`: a decision the lifecycle acts on, computed
//! from a code list rather than reported by the sender.

use openrunic_x12::claim_status::{ClaimStatus, Entity, Status, StatusReport, decode};
use openrunic_x12::{Error, ServiceDates};

use crate::{Outcome, day, edit, fixture, invalid, kind_of, refused, resize};

fn some(text: &str) -> Option<String> {
    Some(text.into())
}

fn entity(name: &str, identifier: &str) -> Option<Entity> {
    Some(Entity {
        name: name.into(),
        identifier: some(identifier),
    })
}

#[test]
fn reads_an_accepted_claim_whole() -> Outcome {
    let report = decode(&fixture("277-accepted"))?;
    let received = Status {
        category_code: "A1".into(),
        status_code: "19".into(),
        entity_code: some("PR"),
        effective_date: Some(day("2026-03-17")),
        action_code: some("WQ"),
        amount: Some(14_800),
        paid: None,
        free_text: None,
    };

    assert_eq!(
        report,
        StatusReport {
            transaction_purpose: "08".into(),
            reference_identification: "ACK20260317001".into(),
            created: Some(day("2026-03-17")),
            information_source: entity("NORTHWIND MUTUAL HEALTH", "NWMH1"),
            information_receiver: entity("CEDAR HOLLOW BILLING", "CHB0001"),
            billing_provider: entity("CEDAR HOLLOW FAMILY PRACTICE", "1902874651"),
            batch_statuses: vec![received.clone(), received.clone()],
            claims: vec![ClaimStatus {
                patient_control_number: "CLM00000001".into(),
                patient_name: some("PATIENTSSON, TESTINA"),
                payer_control_number: some("NWMH20260317551"),
                statuses: vec![Status {
                    category_code: "A2".into(),
                    status_code: "20".into(),
                    paid: Some(0),
                    ..received
                }],
                service_dates: Some(ServiceDates {
                    from: day("2026-03-12"),
                    to: Some(day("2026-03-12")),
                }),
            }],
            control_numbers: report.control_numbers.clone(),
        }
    );
    assert_eq!(report.control_numbers.interchange, "000300001");
    for claim in &report.claims {
        assert!(claim.accepted());
        assert_eq!(claim.rejection(), None);
    }
    Ok(())
}

/// Not everybody has two names, and a sender may put the one there is in either place.
#[test]
fn reads_a_patient_who_goes_by_one_name() -> Outcome {
    let base = fixture("277-accepted");
    for (written, read) in [("*PATIENTSSON**", "PATIENTSSON"), ("**TESTINA*", "TESTINA")] {
        let report = decode(&edit(&base, "*PATIENTSSON*TESTINA*", written))?;
        for claim in report.claims {
            assert_eq!(claim.patient_name.as_deref(), Some(read));
        }
    }
    Ok(())
}

#[test]
fn says_a_rejected_claim_did_not_advance_and_why() -> Outcome {
    let report = decode(&fixture("277-rejected"))?;

    let batch: Vec<_> = report
        .batch_statuses
        .iter()
        .map(|status| status.category_code.as_str())
        .collect();
    assert_eq!(batch.first(), Some(&"A3"));
    assert_eq!(report.claims.len(), 1);
    for claim in &report.claims {
        assert!(!claim.accepted());
        assert_eq!(claim.payer_control_number, None);
        // A single date is a start with no end.
        assert_eq!(
            claim.service_dates,
            Some(ServiceDates {
                from: day("2026-03-12"),
                to: None
            })
        );
        let reason = claim.rejection().map(|status| {
            (
                status.category_code.as_str(),
                status.status_code.as_str(),
                status.entity_code.as_deref(),
                status.action_code.as_deref(),
                status.free_text.as_deref(),
            )
        });
        assert_eq!(
            reason,
            Some((
                "A7",
                "453",
                Some("85"),
                Some("U"),
                Some("BILLING PROVIDER TAXONOMY CODE IS MISSING OR INVALID")
            ))
        );
    }
    Ok(())
}

/// The first says that something is missing. What is missing stands in the other two.
#[test]
fn reads_all_three_statuses_of_a_segment() -> Outcome {
    let base = fixture("277-accepted");
    let status = "STC*A2:20:PR*20260317*WQ*148*0~";
    let of = |to: &str| -> Result<Vec<Vec<Status>>, Error> {
        let claims = decode(&edit(&base, status, to))?.claims;
        Ok(claims.into_iter().map(|claim| claim.statuses).collect())
    };
    let because = |status_code: &str, entity_code: Option<&str>| Status {
        category_code: "A6".into(),
        status_code: status_code.into(),
        entity_code: entity_code.map(Into::into),
        effective_date: Some(day("2026-03-17")),
        action_code: some("U"),
        amount: Some(14_800),
        paid: None,
        free_text: some("SEND AGAIN"),
    };

    assert_eq!(
        of("STC*A6:21*20260317*U*148******A6:187*A6:562:85*SEND AGAIN~")?,
        [[
            because("21", None),
            because("187", None),
            because("562", Some("85")),
        ]]
    );
    // One of them is enough to send a claim back.
    let mixed = decode(&edit(
        &base,
        status,
        "STC*A2:20*20260317*WQ*148******A7:187~",
    ))?;
    let refused: Vec<_> = mixed
        .claims
        .iter()
        .filter_map(ClaimStatus::rejection)
        .collect();
    let refused: Vec<_> = refused.iter().map(|status| &status.status_code).collect();
    assert_eq!(refused, ["187"]);
    Ok(())
}

/// A payer that explains a line repeats its date below the claim's own.
#[test]
fn keeps_the_dates_of_the_claim_when_a_line_has_its_own() -> Outcome {
    let base = fixture("277-accepted");
    let own = "DTP*472*RD8*20260312-20260312~";
    let line = "SVC*HC:99213*148*0~STC*A2:20*20260317~DTP*472*D8*20260301~";
    let dates = |document: &str| -> Result<Vec<_>, Error> {
        let claims = decode(document)?.claims;
        Ok(claims
            .into_iter()
            .map(|claim| claim.service_dates)
            .collect())
    };

    assert_eq!(
        dates(&resize(&base, own, &format!("{own}{line}")))?,
        dates(&base)?
    );
    Ok(())
}

/// Stalling a claim on a code nobody knows would be worse than letting the next status correct it.
#[test]
fn stalls_a_claim_only_on_the_codes_that_mean_send_it_again() -> Outcome {
    let base = fixture("277-accepted");
    for (code, advances) in [
        ("A1", true),
        ("A2", true),
        ("A3", false),
        ("A4", false),
        ("A5", true),
        ("A6", false),
        ("A7", false),
        ("A8", false),
        ("ZZ", true),
    ] {
        let report = decode(&edit(&base, "STC*A2:", &format!("STC*{code}:")))?;
        let accepted: Vec<bool> = report.claims.iter().map(ClaimStatus::accepted).collect();
        assert_eq!(accepted, [advances], "{code}");
    }
    Ok(())
}

#[test]
fn names_the_element_it_could_not_read() {
    let base = fixture("277-accepted");
    let status = "STC*A2:20:PR*20260317*WQ*148*0~";
    for (from, to, expected) in [
        ("*20260317*0930*", "*NOPE*0930*", refused("BHT", 4, "NOPE")),
        (
            status,
            "STC*A2:20:PR*NOPE*WQ*148*0~",
            refused("STC", 2, "NOPE"),
        ),
        (
            status,
            "STC*A2:20:PR*20260317*WQ*LOTS*0~",
            refused("STC", 4, "LOTS"),
        ),
        (
            status,
            "STC*A2:20:PR*20260317*WQ*148*LOTS~",
            refused("STC", 5, "LOTS"),
        ),
        (
            "RD8*20260312-20260312",
            "RD8*NOPE-20260312",
            refused("DTP", 3, "NOPE"),
        ),
        (
            "RD8*20260312-20260312",
            "RD8*20260312-NOPE",
            refused("DTP", 3, "NOPE"),
        ),
        (
            "RD8*20260312-20260312",
            "RD8*20260312",
            refused("DTP", 3, ""),
        ),
        (
            "RD8*20260312-20260312",
            "D8*NOPE",
            refused("DTP", 3, "NOPE"),
        ),
    ] {
        assert_eq!(invalid(decode(&edit(&base, from, to))), expected, "{to}");
    }
    assert_eq!(
        kind_of(decode(&fixture("999-accepted"))),
        "unsupported_transaction"
    );
}

#[test]
fn passes_over_a_level_the_profile_does_not_define_and_a_missing_date() -> Outcome {
    let base = fixture("277-accepted");

    let unknown = decode(&edit(&base, "HL*3*2*19*1~", "HL*3*2*XX*1~"))?;
    assert_eq!(unknown.billing_provider, None);
    assert_eq!(unknown.claims.len(), 1);

    let undated = decode(&edit(&base, "*20260317*0930*", "**0930*"))?;
    assert_eq!(undated.created, None);

    // Neither a reference nor a date of another kind belongs on the claim.
    let other = edit(&base, "REF*1K*", "REF*ZZ*");
    let other = decode(&edit(&other, "DTP*472*", "DTP*050*"))?;
    for claim in &other.claims {
        assert_eq!(claim.payer_control_number, None);
        assert_eq!(claim.service_dates, None);
    }
    Ok(())
}
