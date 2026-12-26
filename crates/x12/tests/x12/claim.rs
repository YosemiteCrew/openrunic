//! Every case is held twice: byte for byte against a golden file, because the payer sees bytes, and
//! then on the segments that carry the meaning of that fixture, because a byte comparison says
//! something changed but not whether the change was right.

use openrunic_x12::claim::{
    Assignment, Claim, DependentPatient, ReleaseOfInformation, ServiceLine, UnitBasis, encode,
};
use openrunic_x12::{ClaimFrequency, Error, Gender, ServiceDates, SubscriberRelationship};

use crate::inputs::{
    address, adjustment, claim_options, corrected, dependent_patient, full_provider_loops,
    multiple_lines, name, secondary_coverage, single_line, voided,
};
use crate::{Outcome, body, column, components, day, error_of, fixture, path_of, tagged};

/// The baseline claim with one change.
fn encoded(change: impl FnOnce(&mut Claim)) -> Result<String, Error> {
    let mut claim = single_line();
    change(&mut claim);
    encode(&claim, &claim_options())
}

#[test]
fn encodes_every_golden_claim_byte_for_byte() -> Outcome {
    for (name, claim) in [
        ("837p-single-line", single_line()),
        ("837p-multiple-lines", multiple_lines()),
        ("837p-dependent-patient", dependent_patient()),
        ("837p-secondary-coverage", secondary_coverage()),
        ("837p-corrected-claim", corrected()),
        ("837p-voided-claim", voided()),
        ("837p-full-provider-loops", full_provider_loops()),
    ] {
        assert_eq!(encode(&claim, &claim_options())?, fixture(name), "{name}");
    }
    Ok(())
}

#[test]
fn assigns_the_principal_diagnosis_and_points_each_line_at_its_own() -> Outcome {
    let claim = body(&fixture("837p-multiple-lines"), "837")?;

    let hi = tagged(&claim, "HI");
    let qualifiers: Vec<&str> = hi
        .iter()
        .flat_map(|hi| (1..=3).map(|position| hi.component(position, 1)))
        .collect();
    assert_eq!(qualifiers, ["ABK", "ABF", "ABF"]);
    assert_eq!(components(&claim, "HI", 1, 2), ["M25511"]);
    assert_eq!(components(&claim, "SV1", 7, 3), ["3", "", "", ""]);
    Ok(())
}

/// A chart writes `M25.511`, and a letterhead the rest. A payer reads the punctuation as part of the
/// value and does not know it.
#[test]
fn leaves_out_what_people_write_in_a_code_or_a_number() -> Outcome {
    let as_people_write = encoded(|claim| {
        claim.header.diagnosis_codes = vec!["M25.511".into()];
        claim.submitter.contact_phone = "(508) 555-0137".into();
        claim.billing_provider.tax_id = "86-1234567".into();
        claim.billing_provider.address.postal_code = "05452-0114".into();
    })?;
    assert_eq!(as_people_write, fixture("837p-single-line"));

    let abroad = encoded(|claim| claim.billing_provider.address.postal_code = "K1A 0B1".into())?;
    assert!(abroad.contains("N4*WESTFORD MILLS*VT*K1A0B1~"));
    Ok(())
}

#[test]
fn writes_one_numbered_loop_per_service_line() -> Outcome {
    let claim = body(&fixture("837p-multiple-lines"), "837")?;

    assert_eq!(column(&claim, "LX", 1), ["1", "2", "3", "4"]);
    assert_eq!(
        components(&claim, "SV1", 1, 2),
        ["99214", "20610", "36415", "96372"]
    );
    assert_eq!(components(&claim, "SV1", 1, 3), ["25", "RT", "", ""]);
    assert_eq!(components(&claim, "SV1", 1, 4), ["", "59", "", ""]);
    Ok(())
}

#[test]
fn writes_a_date_range_only_when_a_service_spans_days() -> Outcome {
    let claim = body(&fixture("837p-multiple-lines"), "837")?;
    // The first is the onset date.
    assert_eq!(column(&claim, "DTP", 2), ["D8", "D8", "D8", "D8", "RD8"]);
    assert_eq!(column(&claim, "DTP", 3).last(), Some(&"20260312-20260314"));

    let same_day = encoded(|claim| {
        for line in &mut claim.lines {
            line.service_dates = ServiceDates {
                from: day("2026-03-12"),
                to: Some(day("2026-03-12")),
            };
        }
    })?;
    assert_eq!(same_day, fixture("837p-single-line"));
    Ok(())
}

#[test]
fn adds_a_loop_when_the_patient_is_not_the_subscriber() -> Outcome {
    let own = body(&fixture("837p-single-line"), "837")?;
    assert_eq!(column(&own, "HL", 4), ["1", "0"]);
    assert_eq!(column(&own, "SBR", 2), ["18"]);

    let dependent = body(&fixture("837p-dependent-patient"), "837")?;
    assert_eq!(column(&dependent, "HL", 3), ["20", "22", "23"]);
    assert_eq!(column(&dependent, "HL", 4), ["1", "1", "0"]);
    assert_eq!(column(&dependent, "SBR", 2), [""]);
    assert_eq!(column(&dependent, "PAT", 1), ["19"]);
    Ok(())
}

/// The address, the birth date and the gender in a claim are the patient's. Whoever holds the policy is
/// known by name and number.
#[test]
fn describes_the_patient_and_not_whoever_holds_the_policy() -> Outcome {
    let mut claim = dependent_patient();
    claim.subscriber.birth_date = Some(day("1984-03-11"));
    claim.subscriber.gender = Some(Gender::Female);
    claim.subscriber.address = Some(address("1 ELSEWHERE", "GRANITE FALLS", "056010120"));
    assert_eq!(
        encode(&claim, &claim_options())?,
        fixture("837p-dependent-patient")
    );
    Ok(())
}

#[test]
fn carries_what_the_primary_payer_already_did() -> Outcome {
    let claim = body(&fixture("837p-secondary-coverage"), "837")?;

    assert_eq!(column(&claim, "SBR", 1), ["S", "P"]);
    assert_eq!(column(&claim, "AMT", 1), ["D"]);
    assert_eq!(column(&claim, "AMT", 2), ["92.4"]);
    assert_eq!(column(&claim, "OI", 3), ["Y"]);
    assert_eq!(column(&claim, "OI", 6), ["Y"]);
    assert_eq!(column(&claim, "SVD", 1), ["NWMH1"]);
    assert_eq!(column(&claim, "SVD", 2), ["92.4"]);
    // Claim level, then line level.
    assert_eq!(column(&claim, "CAS", 1), ["CO", "PR", "CO", "PR"]);
    assert_eq!(column(&claim, "CAS", 2), ["45", "2", "45", "2"]);
    Ok(())
}

/// The day the first payer decided is given with the lines it decided about, and with the claim only
/// when it decided about none of them. A payer refuses a claim that says it in both places.
#[test]
fn says_once_when_the_primary_payer_decided() -> Outcome {
    // Whether it is said with the claim, and whether with its line.
    let said = |change: fn(&mut Claim)| -> Result<(bool, bool), Error> {
        let mut claim = secondary_coverage();
        change(&mut claim);
        let written = encode(&claim, &claim_options())?;
        let after = |segment: &str| written.contains(&format!("{segment}~DTP*573*D8*20260330~"));
        Ok((after("*PI*NWMH1"), after("CAS*PR*2*23.1")))
    };

    assert_eq!(said(|_| {})?, (false, true));
    let about_no_line = said(|claim| {
        for line in &mut claim.lines {
            line.prior_adjudication = None;
        }
    })?;
    assert_eq!(about_no_line, (true, false));
    let by_somebody_else = said(|claim| {
        for line in &mut claim.lines {
            if let Some(prior) = &mut line.prior_adjudication {
                prior.other_payer_identifier = "FGBT9".into();
            }
        }
    })?;
    assert_eq!(by_somebody_else, (true, true));
    Ok(())
}

#[test]
fn names_the_claim_a_replacement_or_a_void_acts_on() -> Outcome {
    for (name, frequency) in [("837p-corrected-claim", "7"), ("837p-voided-claim", "8")] {
        let claim = body(&fixture(name), "837")?;
        assert_eq!(components(&claim, "CLM", 5, 3), [frequency]);
        assert!(column(&claim, "REF", 2).contains(&"NWMH20260318004417"));
    }
    Ok(())
}

#[test]
fn writes_the_provider_loops_in_the_order_5010_requires() -> Outcome {
    let claim = body(&fixture("837p-full-provider-loops"), "837")?;
    assert_eq!(
        column(&claim, "NM1", 1),
        ["41", "40", "85", "IL", "PR", "82", "77", "DQ"]
    );
    Ok(())
}

#[test]
fn writes_optional_details_only_when_they_are_known() -> Outcome {
    let full = encoded(|claim| {
        claim.submitter.contact_email = Some("billing@example.invalid".into());
        claim.billing_provider.address.line2 = Some("FLOOR 2".into());
        claim.billing_provider.address.country_code = Some("CA".into());
        claim.subscriber.group_number = None;
        claim.subscriber.group_name = Some("CEDAR HOLLOW STAFF".into());
        claim.subscriber.name.suffix = Some("JR".into());
    })?;
    for expected in [
        "PER*IC*ROSALIND FENWORTH*TE*5085550137*EM*billing@example.invalid~",
        "N3*412 LANTERN WAY*FLOOR 2~",
        "N4*WESTFORD MILLS*VT*054520114*CA~",
        "SBR*P*18**CEDAR HOLLOW STAFF*****CI~",
        "NM1*IL*1*PATIENTSSON*TESTINA*R**JR*MI*NWMH445566~",
    ] {
        assert!(full.contains(expected), "{expected}");
    }

    let sparse = encoded(|claim| {
        claim.billing_provider.taxonomy_code = None;
        if let Some(rendering) = &mut claim.rendering_provider {
            rendering.taxonomy_code = None;
        }
    })?;
    assert!(!sparse.contains("PRV*"));

    // The name of a group that has a number goes without saying, and so does the country payers are in.
    let said = encoded(|claim| {
        claim.subscriber.group_name = Some("CEDAR HOLLOW STAFF".into());
        claim.billing_provider.address.country_code = Some("US".into());
    })?;
    assert_eq!(said, fixture("837p-single-line"));
    Ok(())
}

#[test]
fn leaves_out_the_identifier_of_a_facility_that_has_none() -> Outcome {
    let mut claim = full_provider_loops();
    if let Some(facility) = &mut claim.service_facility {
        facility.npi = None;
    }
    let written = encode(&claim, &claim_options())?;
    assert!(written.contains("NM1*77*2*CEDAR HOLLOW CLINIC NORTH~"));
    Ok(())
}

#[test]
fn writes_each_code_a_claim_can_carry() -> Outcome {
    let written = encoded(|claim| {
        claim.header.provider_signature_on_file = false;
        claim.header.assignment = Assignment::NotAssigned;
        claim.header.benefits_assigned = false;
        claim.header.release_of_information = ReleaseOfInformation::InformedConsent;
        for line in &mut claim.lines {
            line.unit_basis = UnitBasis::Minutes;
            line.units = 22.5;
        }
    })?;
    assert!(written.contains("CLM*CLM00000001*148***11:B:1*N*C*N*I~"));
    assert!(written.contains("SV1*HC:99213*148*MJ*22.5***1~"));

    let laboratory = encoded(|claim| claim.header.assignment = Assignment::LaboratoryOnly)?;
    assert!(laboratory.contains("*Y*B*Y*Y~"));
    Ok(())
}

/// One segment holds six reasons. Dropping the seventh would send a claim whose adjustments no longer
/// explain what the first payer did not pay.
#[test]
fn starts_a_new_segment_for_a_seventh_adjustment() -> Outcome {
    let mut claim = secondary_coverage();
    let reasons = ["1", "2", "3", "4", "5", "6", "7"].map(|reason| (reason, 100));
    let mut group = adjustment("CO", &reasons);
    if let Some(first) = group.details.first_mut() {
        first.quantity = Some(2.0);
    }
    for other in &mut claim.other_coverage {
        other.adjustments = vec![group.clone()];
    }
    let written = encode(&claim, &claim_options())?;

    assert!(written.contains("CAS*CO*1*1*2*2*1**3*1**4*1**5*1**6*1~CAS*CO*7*1~AMT*D*92.4~"));
    Ok(())
}

/// Each corresponds to an edit a real payer applies.
#[test]
fn refuses_an_unpayable_claim_and_points_at_the_reason() {
    let path = |change: fn(&mut Claim)| path_of(encoded(change));
    let child = |claim: &mut Claim| {
        claim.patient = Some(DependentPatient {
            name: name("A", "B"),
            birth_date: day("2016-07-02"),
            gender: Gender::Male,
            address: address("9 HAWTHORN LANE", "WESTFORD MILLS", "054520221"),
        });
    };

    assert_eq!(path(|claim| claim.lines.clear()), "lines");
    assert_eq!(
        path(|claim| claim.header.diagnosis_codes.clear()),
        "header.diagnosis_codes"
    );
    assert_eq!(
        path(|claim| claim.header.diagnosis_codes = vec!["Z00".into(); 13]),
        "header.diagnosis_codes"
    );
    assert!(encoded(|claim| claim.header.diagnosis_codes = vec!["Z00".into(); 12]).is_ok());
    assert_eq!(
        path(|claim| claim.header.frequency = ClaimFrequency::Replacement),
        "header.prior_payer_claim_control_number"
    );
    assert_eq!(
        path(|claim| claim.header.frequency = ClaimFrequency::Void),
        "header.prior_payer_claim_control_number"
    );
    // A blank number names no claim either.
    assert_eq!(
        path(|claim| {
            claim.header.frequency = ClaimFrequency::Void;
            claim.header.prior_payer_claim_control_number = Some(String::new());
        }),
        "header.prior_payer_claim_control_number"
    );
    assert_eq!(path_of(encoded(child)), "patient");
    assert_eq!(
        path(|claim| claim.subscriber.relationship = SubscriberRelationship::Child),
        "patient"
    );
    assert_eq!(
        path(|claim| claim.subscriber.birth_date = None),
        "subscriber.birth_date"
    );
    assert_eq!(
        path(|claim| claim.subscriber.gender = None),
        "subscriber.birth_date"
    );
    assert_eq!(
        path(|claim| claim.subscriber.address = None),
        "subscriber.address"
    );
    for npi in ["19028746", "ABCDEFGHIJ", "19028746512"] {
        let result = encoded(|claim| claim.billing_provider.npi = npi.into());
        assert_eq!(path_of(result), "billing_provider.npi");
    }
    assert_eq!(
        path(|claim| {
            if let Some(rendering) = &mut claim.rendering_provider {
                rendering.npi.clear();
            }
        }),
        "rendering_provider.npi"
    );

    let mut claim = full_provider_loops();
    if let Some(supervising) = &mut claim.supervising_provider {
        supervising.npi = "161029384".into();
    }
    let refused = path_of(encode(&claim, &claim_options()));
    assert_eq!(refused, "supervising_provider.npi");
    claim.supervising_provider = None;
    if let Some(facility) = &mut claim.service_facility {
        facility.npi = Some("171029384X".into());
    }
    let refused = path_of(encode(&claim, &claim_options()));
    assert_eq!(refused, "service_facility.npi");
}

/// Fifty lines are as many as one claim holds. A fifty-first needs a claim of its own.
#[test]
fn carries_fifty_service_lines_and_no_more() -> Outcome {
    let of = |count: usize| {
        encoded(|claim| {
            let line = claim.lines.first().cloned();
            claim.lines = (1..=count)
                .zip(std::iter::repeat(line).flatten())
                .map(|(sequence, line)| ServiceLine { sequence, ..line })
                .collect();
            claim.header.total_charge = claim.lines.iter().map(|line| line.charge).sum();
        })
    };
    assert_eq!(tagged(&body(&of(50)?, "837")?, "LX").len(), 50);
    assert_eq!(
        error_of(of(51)),
        "[encode_precondition] a claim carries at most 50 service lines, received 51"
    );
    Ok(())
}

#[test]
fn refuses_a_service_line_no_payer_would_read() {
    let field = |change: fn(&mut ServiceLine)| {
        path_of(encoded(|claim| claim.lines.iter_mut().for_each(change)))
    };

    assert_eq!(field(|line| line.sequence = 2), "lines.0.sequence");
    assert_eq!(
        field(|line| line.modifiers = vec!["25".into(); 5]),
        "lines.0.modifiers"
    );
    for pointers in [vec![], vec![1; 5], vec![2], vec![0], vec![1, 4]] {
        let result = encoded(|claim| {
            for line in &mut claim.lines {
                line.diagnosis_pointers.clone_from(&pointers);
            }
        });
        assert_eq!(
            path_of(result),
            "lines.0.diagnosis_pointers",
            "{pointers:?}"
        );
    }
    assert_eq!(field(|line| line.units = 0.0), "lines.0.units");
    assert_eq!(field(|line| line.units = f64::NAN), "lines.0.units");
    assert!(
        encoded(|claim| {
            for line in &mut claim.lines {
                line.modifiers = vec!["25".into(); 4];
                line.diagnosis_pointers = vec![1; 4];
            }
        })
        .is_ok()
    );
}

/// The standard wants no zero in front of the point, for money and for counts alike.
#[test]
fn writes_no_zero_in_front_of_a_decimal_point() -> Outcome {
    let mut adjustment = adjustment("CO", &[("45", -7)]);
    for detail in &mut adjustment.details {
        detail.quantity = Some(-0.5);
    }
    let mut claim = secondary_coverage();
    for line in &mut claim.lines {
        line.units = 0.5;
        if let Some(prior) = &mut line.prior_adjudication {
            prior.paid = 1;
            prior.paid_units = 0.25;
            prior.adjustments = vec![adjustment.clone()];
        }
    }
    let document = encode(&claim, &claim_options())?;

    for segment in [
        "SV1*HC:99213*148*UN*.5***1",
        "SVD*NWMH1*.01*HC:99213**.25",
        "CAS*CO*45*-.07*-.5",
    ] {
        assert!(document.contains(&format!("~{segment}~")), "{document}");
    }

    // The first payer paid for no part of the line. Here the zero is the number.
    for line in &mut claim.lines {
        if let Some(prior) = &mut line.prior_adjudication {
            prior.paid = 0;
            prior.paid_units = 0.0;
        }
    }
    let document = encode(&claim, &claim_options())?;
    assert!(document.contains("~SVD*NWMH1*0*HC:99213**0~"), "{document}");
    Ok(())
}

#[test]
fn refuses_a_total_that_is_not_the_sum_of_its_lines() {
    let result = encoded(|claim| claim.header.total_charge = 19_900);

    assert_eq!(path_of(result.clone()), "header.total_charge");
    assert_eq!(
        error_of(result),
        "[encode_precondition] the claim total of 19900 does not equal the sum of its lines, 14800"
    );

    // Charges that no total could hold are refused as well, instead of wrapping around to one that fits.
    let mut claim = multiple_lines();
    for line in &mut claim.lines {
        line.charge = i64::MAX;
    }
    claim.header.total_charge = -4;
    let refused = path_of(encode(&claim, &claim_options()));
    assert_eq!(refused, "header.total_charge");
}

#[test]
fn passes_on_what_the_envelope_refuses() {
    let mut options = claim_options();
    options.sender.id = "THIS-ID-IS-FAR-TOO-LONG".into();
    assert_eq!(path_of(encode(&single_line(), &options)), "sender.id");
}
