//! The answer has to be usable at a front desk: is the policy live, what will the patient owe today,
//! and did the payer actually answer or merely refuse the question. "We cannot find this member" and
//! "this member is not covered" look similar on a screen and are completely different facts.

use openrunic_x12::SubscriberRelationship::{Child, Myself, Other, Spouse};
use openrunic_x12::eligibility::{
    Benefit, CoverageSummary, Dependent, Inquiry, Party, Rejection, Response, decode, encode,
};
use openrunic_x12::{Cents, Error, Gender};

use crate::inputs::{
    dependent_inquiry, dependent_inquiry_options, inquiry, inquiry_options, juniper,
};
use crate::{Outcome, day, edit, fixture, invalid, kind_of, path_of, refused, resize};

fn some(text: &str) -> Option<String> {
    Some(text.into())
}

fn encoded(change: impl FnOnce(&mut Inquiry)) -> Result<String, Error> {
    let mut inquiry = inquiry();
    change(&mut inquiry);
    encode(&inquiry, &inquiry_options())
}

#[test]
fn encodes_both_golden_inquiries_byte_for_byte() -> Outcome {
    let subscriber = encode(&inquiry(), &inquiry_options())?;
    assert_eq!(subscriber, fixture("270-coverage-inquiry"));
    assert!(subscriber.contains("HL*3*2*22*0~"));
    assert!(subscriber.ends_with("EQ*30~SE*13*0001~GE*1*2~IEA*1*000100002~"));

    let dependent = encode(&dependent_inquiry(), &dependent_inquiry_options())?;
    assert_eq!(dependent, fixture("270-dependent-inquiry"));
    assert!(dependent.contains("HL*3*2*22*1~"));
    assert!(dependent.contains("INS*N*19~"));
    assert!(dependent.contains("EQ*30~EQ*98~"));
    Ok(())
}

#[test]
fn leaves_out_what_is_not_known() -> Outcome {
    let sparse = encoded(|inquiry| {
        inquiry.service_date = None;
        inquiry.subscriber.birth_date = None;
    })?;
    assert!(!sparse.contains("DMG*"));
    assert!(!sparse.contains("DTP*"));
    Ok(())
}

/// An inquiry has no code for an unknown gender, and one of its own for a relationship that is neither
/// spouse nor child.
#[test]
fn writes_the_codes_an_inquiry_has() -> Outcome {
    for (gender, relationship, expected) in [
        (Gender::Female, Spouse, "DMG*D8*20160702*F~INS*N*01~"),
        (Gender::Male, Child, "DMG*D8*20160702*M~INS*N*19~"),
        (Gender::Unknown, Other, "DMG*D8*20160702~INS*N*34~"),
    ] {
        let written = encoded(|inquiry| {
            inquiry.dependent = Some(Dependent {
                gender,
                relationship,
                ..juniper()
            });
        })?;
        assert!(written.contains(expected), "{expected}");
    }
    let member = encoded(|inquiry| inquiry.subscriber.gender = Some(Gender::Unknown))?;
    assert!(member.contains("~DMG*D8*19840311~"));
    Ok(())
}

#[test]
fn refuses_an_inquiry_the_payer_could_not_answer() {
    assert_eq!(
        path_of(encoded(|inquiry| inquiry.provider.npi = "19028".into())),
        "provider.npi"
    );
    assert_eq!(
        path_of(encoded(|inquiry| inquiry.subscriber.member_id.clear())),
        "subscriber.member_id"
    );
    let twice = encoded(|inquiry| {
        inquiry.dependent = Some(Dependent {
            relationship: Myself,
            ..juniper()
        });
    });
    assert_eq!(path_of(twice), "dependent.relationship");
    let mut options = inquiry_options();
    options.receiver.qualifier = "Z".into();
    assert_eq!(path_of(encode(&inquiry(), &options)), "receiver.qualifier");
}

fn party(name: &str, identifier: &str) -> Party {
    Party {
        name: name.into(),
        identifier: some(identifier),
        ..Party::default()
    }
}

/// A benefit of the plan every fixture quotes.
fn benefit(code: &str, service_types: &[&str]) -> Benefit {
    Benefit {
        eligibility_code: code.into(),
        coverage_level_code: some("IND"),
        service_type_codes: service_types
            .iter()
            .map(|code| (*code).to_owned())
            .collect(),
        insurance_type_code: some("PP"),
        plan_description: some("NORTHWIND PREFERRED 2000"),
        time_qualifier_code: None,
        amount: None,
        percent: None,
        quantity: None,
        authorization_required: None,
        in_plan_network: None,
        messages: vec![],
    }
}

fn amount(code: &str, service_type: &str, time: &str, amount: Cents) -> Benefit {
    Benefit {
        time_qualifier_code: some(time),
        amount: Some(amount),
        ..benefit(code, &[service_type])
    }
}

#[test]
fn keeps_the_whole_benefit_stack() -> Outcome {
    let response = decode(&fixture("271-active-coverage"))?;

    assert_eq!(response.payer, party("NORTHWIND MUTUAL HEALTH", "NWMH1"));
    assert_eq!(
        response.provider,
        party("CEDAR HOLLOW FAMILY PRACTICE", "1902874651")
    );
    assert_eq!(
        response.subscriber,
        Party {
            birth_date: Some(day("1984-03-11")),
            gender: some("F"),
            ..party("PATIENTSSON, TESTINA", "NWMH445566")
        }
    );
    assert_eq!(response.dependent, None);
    assert_eq!(response.trace_number, some("ELG000000042"));
    let dates: Vec<_> = response
        .dates
        .iter()
        .map(|found| (found.qualifier.as_str(), found.date))
        .collect();
    assert_eq!(dates, [("346", day("2026-01-01"))]);
    assert_eq!(
        response.benefits,
        [
            benefit("1", &["30", "33", "35"]),
            amount("C", "30", "23", 200_000),
            amount("C", "30", "29", 45_000),
            Benefit {
                in_plan_network: some("Y"),
                ..amount("B", "98", "27", 3_500)
            },
            Benefit {
                percent: Some(0.2),
                in_plan_network: some("Y"),
                messages: vec!["COINSURANCE APPLIES AFTER THE DEDUCTIBLE IS MET".into()],
                ..benefit("A", &["30"])
            },
        ]
    );
    assert!(response.rejections.is_empty());
    Ok(())
}

#[test]
fn reduces_the_stack_to_what_a_check_in_screen_shows() -> Outcome {
    assert_eq!(
        decode(&fixture("271-active-coverage"))?.summary(),
        CoverageSummary {
            active: true,
            plan_description: some("NORTHWIND PREFERRED 2000"),
            copay: Some(3_500),
            deductible: Some(200_000),
            rejection: None,
        }
    );

    let inactive = decode(&fixture("271-inactive-coverage"))?;
    assert_eq!(
        inactive.summary(),
        CoverageSummary {
            active: false,
            plan_description: None,
            copay: None,
            deductible: None,
            rejection: Some(Rejection {
                valid_request: "Y".into(),
                reason_code: "75".into(),
                follow_up_action_code: some("C"),
            }),
        }
    );
    assert_eq!(inactive.rejections.len(), 1);
    let codes: Vec<_> = inactive
        .benefits
        .iter()
        .map(|b| b.eligibility_code.as_str())
        .collect();
    assert_eq!(codes.first(), Some(&"6"));
    let dates: Vec<_> = inactive
        .dates
        .iter()
        .map(|found| (found.qualifier.as_str(), found.date))
        .collect();
    assert_eq!(dates, [("347", day("2026-01-31"))]);
    Ok(())
}

/// Coverage a payer has capitated or is looking into is coverage all the same.
#[test]
fn reads_coverage_as_live_only_on_the_codes_that_say_so() -> Outcome {
    let base = fixture("271-active-coverage");
    for (code, live) in [
        ("1", true),
        ("2", true),
        ("3", true),
        ("4", true),
        ("5", true),
        ("6", false),
        ("7", false),
        ("8", false),
    ] {
        let response = decode(&edit(&base, "EB*1*", &format!("EB*{code}*")))?;
        assert_eq!(response.active(), live, "{code}");
    }
    Ok(())
}

const DEMOGRAPHICS: &str = "DMG*D8*19840311*F~";

/// The active response with extra segments after the subscriber's demographics.
fn with_dependent_level(extra: &str) -> Result<Response, Error> {
    let grown = format!("{DEMOGRAPHICS}HL*4*3*23*0~{extra}");
    decode(&resize(
        &fixture("271-active-coverage"),
        DEMOGRAPHICS,
        &grown,
    ))
}

#[test]
fn keeps_a_dependents_demographics_off_the_subscriber() -> Outcome {
    let response = with_dependent_level("NM1*03*1*PATIENTSSON*JUNIPER~DMG*D8*20160702*M~")?;
    assert_eq!(
        response.dependent,
        Some(Party {
            name: "PATIENTSSON, JUNIPER".into(),
            identifier: None,
            birth_date: Some(day("2016-07-02")),
            gender: some("M"),
        })
    );
    assert_eq!(response.subscriber.birth_date, Some(day("1984-03-11")));

    // Back at the member's own level, they are the member's again.
    let returned = "NM1*03*1*PATIENTSSON*JUNIPER~HL*5*2*22*0~DMG*D8*19850412*F~";
    let returned = with_dependent_level(returned)?;
    assert_eq!(returned.dependent.and_then(|found| found.birth_date), None);
    assert_eq!(returned.subscriber.birth_date, Some(day("1985-04-12")));

    // With no name to attach them to, they can only be about the member.
    let orphaned = with_dependent_level("DMG*D8*20160702*M~")?;
    assert_eq!(orphaned.dependent, None);
    assert_eq!(orphaned.subscriber.birth_date, Some(day("2016-07-02")));
    Ok(())
}

/// A benefit can name somebody of its own: another payer, or the doctor who has to refer.
#[test]
fn keeps_the_member_when_a_benefit_names_somebody_else() -> Outcome {
    let base = fixture("271-active-coverage");
    let message = "MSG*COINSURANCE APPLIES AFTER THE DEDUCTIBLE IS MET~";
    let nested = format!(
        "{message}LS*2120~NM1*PR*2*FOXGLOVE BENEFIT TRUST*****PI*FGBT9~NM1*P3*1*QUINTERO*MARISOL~LE*2120~"
    );
    let response = decode(&resize(&base, message, &nested))?;
    assert_eq!(response, decode(&base)?);
    Ok(())
}

/// A payer may put a number of its own beside the one it was asked under.
#[test]
fn matches_an_answer_by_the_number_it_was_asked_under() -> Outcome {
    let base = fixture("271-active-coverage");
    let ours = "TRN*2*ELG000000042*9861234567~";
    let theirs = format!("{ours}TRN*1*NW20260316001*1861234567~");
    let response = decode(&resize(&base, ours, &theirs))?;
    assert_eq!(response.trace_number, some("ELG000000042"));
    Ok(())
}

#[test]
fn passes_over_an_unknown_level_and_a_message_about_nothing() -> Outcome {
    let base = fixture("271-active-coverage");

    let unknown = decode(&edit(&base, "HL*2*1*21*1~", "HL*2*1*XX*1~"))?;
    assert_eq!(unknown.provider, Party::default());
    assert!(unknown.active());

    let early = decode(&resize(&base, "HL*1**20*1~", "HL*1**20*1~MSG*STRAY TEXT~"))?;
    assert_eq!(early.benefits, decode(&base)?.benefits);
    Ok(())
}

#[test]
fn reads_a_quantity_an_authorisation_flag_and_a_bare_benefit() -> Outcome {
    let base = fixture("271-active-coverage");
    let last = |document: &str| Ok::<_, Error>(decode(document)?.benefits.pop());

    let counted = last(&edit(&base, "***.2****Y~", "***.2**6*N*Y~"))?;
    assert_eq!(
        counted.map(|benefit| (benefit.quantity, benefit.authorization_required)),
        Some((Some(6.0), some("N")))
    );

    let plan = "EB*1*IND*30^33^35*PP*NORTHWIND PREFERRED 2000~";
    let bare = decode(&edit(&base, plan, "EB*1*IND~"))?;
    assert!(bare.active());
    assert_eq!(bare.summary().plan_description, None);
    assert_eq!(
        bare.benefits
            .first()
            .map(|benefit| benefit.service_type_codes.len()),
        Some(0)
    );
    Ok(())
}

/// Plan periods arrive as ranges, and only the start is useful here.
#[test]
fn keeps_the_start_of_a_range_and_tolerates_a_blank() -> Outcome {
    let base = fixture("271-active-coverage");
    let plan = "DTP*346*D8*20260101~";

    let range = decode(&edit(&base, plan, "DTP*346*RD8*20260201-20261231~"))?;
    let starts: Vec<_> = range.dates.iter().map(|found| found.date).collect();
    assert_eq!(starts, [day("2026-02-01")]);

    let blank = edit(&base, plan, "DTP*346*D8~");
    let blank = decode(&edit(&blank, DEMOGRAPHICS, "DMG*D8~"))?;
    assert!(blank.dates.is_empty());
    assert_eq!(blank.subscriber.birth_date, None);
    Ok(())
}

#[test]
fn names_the_element_it_could_not_read() {
    let base = fixture("271-active-coverage");
    for (from, to, expected) in [
        (DEMOGRAPHICS, "DMG*D8*NOPE*F~", refused("DMG", 2, "NOPE")),
        ("*23*2000~", "*23*LOTS~", refused("EB", 7, "LOTS")),
        ("***.2****Y~", "***MANY****Y~", refused("EB", 8, "MANY")),
        ("***.2****Y~", "***.2**MANY**Y~", refused("EB", 10, "MANY")),
        (
            "DTP*346*D8*20260101~",
            "DTP*346*D8*NOPE~",
            refused("DTP", 3, "NOPE"),
        ),
    ] {
        assert_eq!(invalid(decode(&edit(&base, from, to))), expected, "{to}");
    }
    assert_eq!(
        kind_of(decode(&fixture("270-coverage-inquiry"))),
        "unsupported_transaction"
    );
}
