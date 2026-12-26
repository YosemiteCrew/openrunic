//! The decision semantics carry more weight here than the segment layout. A system that reads one of
//! the answers wrongly either re-submits an authorisation it already holds or schedules against one
//! that never arrived.

use openrunic_x12::authorisation::{
    CertificationType, Decision, QuantityUnit, Request, RequestCategory, Response, Service, decode,
    encode,
};
use openrunic_x12::eligibility::{Provider, Subscriber};
use openrunic_x12::{
    Delimiters, EnvelopeOptions, Error, Gender, NamedParty, ServiceDates, read_segments,
};

use crate::inputs::{claim_options, juniper, name};
use crate::{Outcome, column, day, error_of, instant, path_of};

/// Only what the standard requires: a practice asking whether a specialist opinion is covered supplies
/// a member id, a category and very little else.
fn minimal() -> Request {
    Request {
        payer: NamedParty {
            name: "Example Health Plan".into(),
            identifier: "EHP001".into(),
            address: None,
        },
        requester: Provider {
            name: "Example Family Practice".into(),
            npi: "1234567893".into(),
        },
        subscriber: Subscriber {
            member_id: "MEM00042".into(),
            name: name("Patientsson", "Testina"),
            birth_date: None,
            gender: None,
        },
        dependent: None,
        service_provider: None,
        service: Service {
            certification_type: CertificationType::default(),
            request_category: RequestCategory::HealthServices,
            service_type_code: None,
            procedure_code: None,
            diagnosis_codes: vec![],
            quantity: None,
            quantity_unit: None,
            service_dates: None,
        },
        trace_number: "TRACE-0001".into(),
        originator_company_id: "1234567893".into(),
        originator_transaction_id: "AUTH-0001".into(),
        created: instant("2026-08-14T09:30:00Z"),
    }
}

fn full(request: &mut Request) {
    request.subscriber.birth_date = Some(day("1994-03-02"));
    request.subscriber.gender = Some(Gender::Female);
    request.service = Service {
        certification_type: CertificationType::Initial,
        request_category: RequestCategory::SpecialtyCare,
        service_type_code: None,
        procedure_code: Some("45378".into()),
        diagnosis_codes: vec!["K92.2".into(), "D12.6".into()],
        quantity: Some(1.0),
        quantity_unit: Some(QuantityUnit::Visits),
        service_dates: Some(ServiceDates {
            from: day("2026-09-01"),
            to: None,
        }),
    };
}

fn try_encode(change: impl FnOnce(&mut Request)) -> Result<String, Error> {
    let mut request = minimal();
    change(&mut request);
    let options: EnvelopeOptions = claim_options();
    encode(&request, &options)
}

/// What was written between the envelope's own header and trailer.
fn body_of(change: impl FnOnce(&mut Request)) -> Result<String, Error> {
    let raw = try_encode(change)?;
    let body = raw
        .split_once("*005010X217~BHT")
        .and_then(|(_, rest)| rest.split_once("~SE*"));
    Ok(body.map_or(raw.clone(), |(body, _)| format!("BHT{body}~")))
}

#[test]
fn writes_only_what_it_has() -> Outcome {
    assert_eq!(
        body_of(|_| {})?,
        concat!(
            // `13` is what says request rather than response.
            "BHT*0007*13*AUTH-0001*20260814*0930~",
            "HL*1**20*1~NM1*X3*2*Example Health Plan*****PI*EHP001~",
            "HL*2*1*21*1~NM1*1P*2*Example Family Practice*****XX*1234567893~",
            "HL*3*2*22*0~NM1*IL*1*Patientsson*Testina****MI*MEM00042~",
            "HL*4*3*SS*0~TRN*1*TRACE-0001*1234567893~UM*HS*I~",
        )
    );
    let raw = try_encode(|_| {})?;
    assert!(raw.contains("GS*HI*"));
    assert!(raw.contains("ST*278*0001*005010X217~"));
    // DMG carries a date and a sex, or it carries a claim about neither.
    let half = body_of(|request| request.subscriber.birth_date = Some(day("1994-03-02")))?;
    assert!(!half.contains("DMG"));
    Ok(())
}

/// Sending every diagnosis as principal reads as several unrelated conditions.
#[test]
fn writes_everything_a_full_request_carries() -> Outcome {
    let written = body_of(|request| {
        full(request);
        request.service_provider = Some(Provider {
            name: "Example Endoscopy Centre".into(),
            npi: "9876543210".into(),
        });
    })?;

    assert!(written.contains("DMG*D8*19940302*F~"));
    assert!(written.ends_with(concat!(
        "TRN*1*TRACE-0001*1234567893~UM*SC*I~HI*ABK:K92.2~HI*ABF:D12.6~DTP*472*D8*20260901~",
        "SV1*HC:45378**UN*1~HSD*VS*1~NM1*SJ*2*Example Endoscopy Centre*****XX*9876543210~"
    )));
    Ok(())
}

#[test]
fn writes_a_span_as_a_range_and_a_procedure_without_a_count_as_one() -> Outcome {
    let written = body_of(|request| {
        full(request);
        request.service.quantity = None;
        request.service.service_dates = Some(ServiceDates {
            from: day("2026-09-01"),
            to: Some(day("2026-09-30")),
        });
    })?;
    assert!(written.ends_with("DTP*472*RD8*20260901-20260930~SV1*HC:45378**UN*1~"));
    Ok(())
}

#[test]
fn adds_a_level_when_the_patient_is_not_the_member() -> Outcome {
    let raw = try_encode(|request| request.dependent = Some(juniper()))?;
    let segments = read_segments(&raw, Delimiters::default());

    assert_eq!(column(&segments, "HL", 1), ["1", "2", "3", "4", "5"]);
    assert_eq!(column(&segments, "HL", 2), ["", "1", "2", "3", "4"]);
    assert_eq!(column(&segments, "HL", 4), ["1", "1", "1", "0", "0"]);
    assert!(raw.contains("NM1*03*1*PATIENTSSON*JUNIPER~DMG*D8*20160702*M~INS*N*19~"));
    Ok(())
}

#[test]
fn writes_each_code_a_request_can_carry() -> Outcome {
    use CertificationType::{Initial, Renewal, Revised};
    use QuantityUnit::{Days, Units, Visits};
    use RequestCategory::{Admission, HealthServices, Individual, SpecialtyCare};

    for (category, certification, unit, expected) in [
        (HealthServices, Initial, Visits, "UM*HS*I*2~HSD*VS*3.5~"),
        (SpecialtyCare, Renewal, Units, "UM*SC*R*2~HSD*UN*3.5~"),
        (Admission, Revised, Days, "UM*AR*S*2~HSD*DA*3.5~"),
        (Individual, Initial, Visits, "UM*IN*I*2~HSD*VS*3.5~"),
    ] {
        let written = body_of(|request| {
            request.service.request_category = category;
            request.service.certification_type = certification;
            request.service.service_type_code = Some("2".into());
            request.service.quantity = Some(3.5);
            request.service.quantity_unit = Some(unit);
        })?;
        assert!(written.ends_with(expected), "{written}");
    }
    Ok(())
}

#[test]
fn refuses_a_request_whose_answer_could_not_be_used() {
    assert_eq!(
        path_of(try_encode(|request| request.requester.npi = "123".into())),
        "requester.npi"
    );
    assert_eq!(
        path_of(try_encode(|request| request.subscriber.member_id.clear())),
        "subscriber.member_id"
    );
    assert_eq!(
        path_of(try_encode(|request| request.trace_number.clear())),
        "trace_number"
    );
}

fn answers(raw: &str) -> Result<Vec<Response>, Error> {
    decode(&read_segments(raw, Delimiters::default()))
}

fn answer(trace_number: &str, decision: Decision) -> Response {
    Response {
        trace_number: trace_number.into(),
        decision,
        authorisation_number: None,
        reason_code: None,
        certified_quantity: None,
        certified_unit: None,
        effective: None,
        message: None,
    }
}

#[test]
fn reads_a_certification_with_everything_attached() -> Outcome {
    let raw = "TRN*2*TRACE-1*1~HCR*A1*AUTH-XYZ~REF*BB*AUTH-XYZ-9~REF*ZZ*other~HSD*VS*3~DTP*007*RD8*20260901-20261130~DTP*472*D8*20260101~MSG*Approved for three visits~";

    assert_eq!(
        answers(raw)?,
        [Response {
            authorisation_number: Some("AUTH-XYZ-9".into()),
            certified_quantity: Some(3.0),
            certified_unit: Some("VS".into()),
            effective: Some(ServiceDates {
                from: day("2026-09-01"),
                to: Some(day("2026-11-30")),
            }),
            message: Some("Approved for three visits".into()),
            ..answer("TRACE-1", Decision::Certified)
        }]
    );
    Ok(())
}

/// Folding several decisions together would leave one entry wearing the last payer's fields.
#[test]
fn separates_several_decisions() -> Outcome {
    let raw = "REF*BB*ORPHAN~TRN*2*TRACE-A*1~HCR*A1~REF*BB*AUTH-A~TRN*2*TRACE-B*1~HCR*A3*!*E4~";

    assert_eq!(
        answers(raw)?,
        [
            Response {
                authorisation_number: Some("AUTH-A".into()),
                ..answer("TRACE-A", Decision::Certified)
            },
            Response {
                reason_code: Some("E4".into()),
                ..answer("TRACE-B", Decision::Denied)
            },
        ]
    );
    assert_eq!(answers("TRN*2*TRACE-A*1~")?, []);
    Ok(())
}

/// Handing a decision the trace of the one before it would post a denial or an authorisation number
/// against a different patient. A refusal is only a missing answer; that is a wrong one.
#[test]
fn refuses_a_decision_that_carries_no_trace_of_its_own() {
    for raw in [
        "HCR*A1~",
        "TRN*2**1~HCR*A1~",
        "TRN*2*TRACE-A*1~HCR*A1~REF*BB*AUTH-A~HCR*A3*!*E4~",
    ] {
        assert!(
            error_of(answers(raw)).contains("no TRN of its own"),
            "{raw}"
        );
    }
}

#[test]
fn reads_every_action_code_and_refuses_one_it_does_not_know() -> Outcome {
    // Whether the practice may go ahead, and whether the payer has yet to decide.
    for (code, decision, authorised, pending) in [
        ("A1", Decision::Certified, true, false),
        ("A2", Decision::CertifiedPartial, true, false),
        ("A3", Decision::Denied, false, false),
        ("A4", Decision::Pended, false, true),
        ("A6", Decision::Modified, true, false),
        ("CT", Decision::Cancelled, false, false),
    ] {
        let raw = format!("TRN*2*TRACE-1*1~HCR*{code}~");
        assert_eq!(answers(&raw)?, [answer("TRACE-1", decision)], "{code}");
        assert_eq!(decision.is_authorised(), authorised, "{code}");
        assert_eq!(decision.is_pending(), pending, "{code}");
    }
    assert_eq!(
        error_of(answers("TRN*2*TRACE-1*1~HCR*ZZ~")),
        "[invalid_element] (01 of segment HCR #1) HCR01 carried \"ZZ\", which is not an action code this decoder knows"
    );
    Ok(())
}

#[test]
fn leaves_out_a_span_or_a_count_it_cannot_read() -> Outcome {
    let open = |from| {
        Some(ServiceDates {
            from: day(from),
            to: None,
        })
    };
    for (span, effective) in [
        ("D8*20260901", open("2026-09-01")),
        ("RD8*20260901-", open("2026-09-01")),
        ("RD8*20260901", open("2026-09-01")),
        ("D8*not-a-date", None),
        ("RD8*nope-20260901", None),
        ("XX*20260901", None),
    ] {
        let raw = format!("TRN*2*TRACE-1*1~HCR*A1~DTP*007*{span}~");
        let expected = Response {
            effective,
            ..answer("TRACE-1", Decision::Certified)
        };
        assert_eq!(answers(&raw)?, [expected], "{span}");
    }
    for count in ["not-a-number", "3oops", ""] {
        let raw = format!("TRN*2*TRACE-1*1~HCR*A1~HSD*VS*{count}~");
        let expected = Response {
            certified_unit: Some("VS".into()),
            ..answer("TRACE-1", Decision::Certified)
        };
        assert_eq!(answers(&raw)?, [expected], "{count}");
    }
    Ok(())
}
