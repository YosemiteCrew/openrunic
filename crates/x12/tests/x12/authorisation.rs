//! The decision semantics carry more weight here than the segment layout. A system that reads one of
//! the answers wrongly either re-submits an authorisation it already holds or schedules against one
//! that never arrived.

use openrunic_x12::authorisation::{
    self, Answer, CertificationType, Decision, IMPLEMENTATION, QuantityUnit, Request,
    RequestCategory, Response, Service, encode,
};
use openrunic_x12::eligibility::{Provider, Rejection, Subscriber};
use openrunic_x12::{
    Delimiters, Error, NamedParty, ServiceDates, SubscriberRelationship, Transaction,
    read_interchange, read_segments,
};

use crate::inputs::{authorisation_options, authorisation_request, juniper, name};
use crate::{Outcome, column, day, error_of, fixture, instant, path_of};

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

fn try_encode(change: impl FnOnce(&mut Request)) -> Result<String, Error> {
    let mut request = minimal();
    change(&mut request);
    encode(&request, &authorisation_options())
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
            "HL*3*2*22*1~NM1*IL*1*Patientsson*Testina****MI*MEM00042~",
            "HL*4*3*EV*0~TRN*1*TRACE-0001*1234567893~UM*HS*I~",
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

/// The event, what it is about and who would do it, then the procedure under it. Every diagnosis sits
/// in one segment with one of them principal, without the point a chart writes.
#[test]
fn encodes_the_golden_request_byte_for_byte() -> Outcome {
    assert_eq!(
        encode(&authorisation_request(), &authorisation_options())?,
        fixture("278-authorisation-request")
    );
    Ok(())
}

/// Only a reservation says in its header that it is one.
#[test]
fn marks_a_reservation_of_a_service_as_one() -> Outcome {
    let header = |category| -> Result<String, Error> {
        let body = body_of(|request| request.service.request_category = category)?;
        Ok(body.split('~').next().unwrap_or_default().to_owned())
    };
    assert_eq!(
        header(RequestCategory::Individual)?,
        "BHT*0007*13*AUTH-0001*20260814*0930*RU"
    );
    assert_eq!(
        header(RequestCategory::Admission)?,
        "BHT*0007*13*AUTH-0001*20260814*0930"
    );
    Ok(())
}

/// The part of a request that asks for something, from the patient's event on.
fn event_of(change: impl FnOnce(&mut Service)) -> Result<String, Error> {
    let body = body_of(|request| change(&mut request.service))?;
    let event = body.split_once("~UM*").map(|(_, rest)| rest.to_owned());
    Ok(event.unwrap_or(body))
}

#[test]
fn puts_the_count_beside_the_procedure_or_on_the_event() -> Outcome {
    let visits = |service: &mut Service| {
        service.quantity = Some(3.0);
        service.quantity_unit = Some(QuantityUnit::Visits);
    };
    assert_eq!(event_of(visits)?, "HS*I~HSD*VS*3~");
    let of_a_procedure = event_of(|service| {
        visits(service);
        service.procedure_code = Some("45378".into());
    })?;
    assert_eq!(
        of_a_procedure,
        "HS*I~HL*5*4*SS*0~SV1*HC:45378**UN*3~HSD*VS*3~"
    );
    Ok(())
}

#[test]
fn writes_a_span_as_a_range_and_a_procedure_without_a_count_as_one() -> Outcome {
    let on = |to| {
        event_of(move |service| {
            service.procedure_code = Some("45378".into());
            service.service_dates = Some(ServiceDates {
                from: day("2026-09-01"),
                to,
            });
        })
    };
    assert_eq!(
        on(None)?,
        "HS*I~DTP*AAH*D8*20260901~HL*5*4*SS*0~DTP*472*D8*20260901~SV1*HC:45378**UN*1~"
    );
    assert_eq!(
        on(Some(day("2026-09-30")))?,
        "HS*I~DTP*AAH*RD8*20260901-20260930~HL*5*4*SS*0~DTP*472*RD8*20260901-20260930~SV1*HC:45378**UN*1~"
    );
    Ok(())
}

#[test]
fn adds_a_level_when_the_patient_is_not_the_member() -> Outcome {
    let raw = try_encode(|request| request.dependent = Some(juniper()))?;
    let segments = read_segments(&raw, Delimiters::default());

    assert_eq!(column(&segments, "HL", 1), ["1", "2", "3", "4", "5"]);
    assert_eq!(column(&segments, "HL", 2), ["", "1", "2", "3", "4"]);
    assert_eq!(column(&segments, "HL", 3), ["20", "21", "22", "23", "EV"]);
    assert_eq!(column(&segments, "HL", 4), ["1", "1", "1", "1", "0"]);
    assert!(raw.contains("NM1*QC*1*PATIENTSSON*JUNIPER~DMG*D8*20160702*M~INS*N*19~"));
    Ok(())
}

#[test]
fn writes_each_code_a_request_can_carry() -> Outcome {
    use CertificationType::{Initial, Renewal, Revised};
    use QuantityUnit::{Days, Units, Visits};
    use RequestCategory::{Admission, HealthServices, Individual, SpecialtyCare};

    // An admission has a kind of date of its own.
    for (category, certification, unit, expected) in [
        (
            HealthServices,
            Initial,
            Visits,
            "HS*I*2~DTP*AAH*D8*20260901~HSD*VS*3.5~",
        ),
        (
            SpecialtyCare,
            Renewal,
            Units,
            "SC*R*2~DTP*AAH*D8*20260901~HSD*FL*3.5~",
        ),
        (
            Admission,
            Revised,
            Days,
            "AR*S*2~DTP*435*D8*20260901~HSD*DY*3.5~",
        ),
        (
            Individual,
            Initial,
            Visits,
            "IN*I*2~DTP*AAH*D8*20260901~HSD*VS*3.5~",
        ),
    ] {
        let written = event_of(|service| {
            service.request_category = category;
            service.certification_type = certification;
            service.service_type_code = Some("2".into());
            service.quantity = Some(3.5);
            service.quantity_unit = Some(unit);
            service.service_dates = Some(ServiceDates {
                from: day("2026-09-01"),
                to: None,
            });
        })?;
        assert_eq!(written, expected);
    }
    Ok(())
}

#[test]
fn refuses_a_request_whose_answer_could_not_be_used() {
    let path = |change: fn(&mut Request)| path_of(try_encode(change));

    assert_eq!(
        path(|request| request.requester.npi = "123".into()),
        "requester.npi"
    );
    assert_eq!(
        path(|request| {
            request.service_provider = Some(Provider {
                name: "Example Endoscopy Centre".into(),
                npi: "98765".into(),
            });
        }),
        "service_provider.npi"
    );
    assert_eq!(
        path(|request| request.subscriber.member_id.clear()),
        "subscriber.member_id"
    );
    assert_eq!(
        path(|request| {
            let mut dependent = juniper();
            dependent.relationship = SubscriberRelationship::Myself;
            request.dependent = Some(dependent);
        }),
        "dependent.relationship"
    );
    assert_eq!(path(|request| request.trace_number.clear()), "trace_number");
    assert_eq!(
        path(|request| request.service.diagnosis_codes = vec!["I10".into(); 13]),
        "service.diagnosis_codes"
    );
    assert_eq!(
        path(|request| request.service.quantity = Some(0.0)),
        "service.quantity"
    );
    for count in [-1.0, f64::NAN, f64::INFINITY] {
        let uncountable = try_encode(|request| request.service.quantity = Some(count));
        assert_eq!(path_of(uncountable), "service.quantity", "{count}");
    }
}

#[test]
fn carries_twelve_diagnoses_in_one_segment() -> Outcome {
    let written = event_of(|service| service.diagnosis_codes = vec!["I10".into(); 12])?;
    assert_eq!(
        written,
        format!("HS*I~HI*ABK:I10{}~", "*ABF:I10".repeat(11))
    );
    Ok(())
}

/// Reads the body of an answer.
fn answer_to(raw: &str) -> Result<Answer, Error> {
    authorisation::decode(&Transaction {
        set_identifier: "278".into(),
        control_number: "0001".into(),
        implementation_convention: IMPLEMENTATION.into(),
        segments: read_segments(raw, Delimiters::default()),
        start_index: 2,
    })
}

fn decisions(raw: &str) -> Result<Vec<Response>, Error> {
    Ok(answer_to(raw)?.decisions)
}

fn decided(trace_number: &str, decision: Decision) -> Response {
    Response {
        trace_number: trace_number.into(),
        decision,
        authorisation_number: None,
        reason_code: None,
        certified_quantity: None,
        certified_unit: None,
        effective_from: None,
        effective_to: None,
        message: None,
    }
}

/// The payer decides about the event and then about the service in it, and sends the last day the
/// authorisation is valid before the first.
#[test]
fn reads_a_whole_answer() -> Outcome {
    let interchange = read_interchange(&fixture("278-authorisation-response"))?;
    let answer = authorisation::decode(interchange.transaction("278")?)?;

    assert_eq!(
        answer.decisions,
        [
            Response {
                authorisation_number: Some("NWAUTH0099".into()),
                effective_from: Some(day("2026-04-01")),
                effective_to: Some(day("2026-05-31")),
                ..decided("AUT000000042", Decision::Modified)
            },
            Response {
                authorisation_number: Some("NWAUTH0099".into()),
                reason_code: Some("E4".into()),
                certified_quantity: Some(2.0),
                certified_unit: Some("VS".into()),
                message: Some("TWO VISITS APPROVED".into()),
                ..decided("AUT000000042", Decision::CertifiedPartial)
            },
        ]
    );
    assert!(answer.rejections.is_empty());
    Ok(())
}

#[test]
fn reads_a_certification_with_everything_attached() -> Outcome {
    let raw = "TRN*2*TRACE-1*1~HCR*A1*AUTH-XYZ~REF*BB*AUTH-OLD~REF*ZZ*other~HSD*VS*3~DTP*007*RD8*20260901-20261130~DTP*472*D8*20260101~MSG*Approved for three visits~";

    assert_eq!(
        decisions(raw)?,
        [Response {
            authorisation_number: Some("AUTH-XYZ".into()),
            certified_quantity: Some(3.0),
            certified_unit: Some("VS".into()),
            effective_from: Some(day("2026-09-01")),
            effective_to: Some(day("2026-11-30")),
            message: Some("Approved for three visits".into()),
            ..decided("TRACE-1", Decision::Certified)
        }]
    );
    Ok(())
}

/// The new number, or the one of the authorisation this renews when the payer repeats no new one. The
/// second element of a refusal is a reference to it, and quoting that on a claim would be a mistake.
#[test]
fn quotes_a_number_only_for_what_was_authorised() -> Outcome {
    for (answer, number) in [
        ("HCR*A1*NEW~REF*BB*OLD~", Some("NEW")),
        ("HCR*A1~REF*BB*OLD~", Some("OLD")),
        ("HCR*A1~REF*NT*OTHER~", None),
        ("HCR*A3*REFUSAL*E4~REF*BB*OLD~", None),
        ("HCR*A4*PENDING~REF*BB*OLD~", None),
    ] {
        let found = decisions(&format!("TRN*2*TRACE-1*1~{answer}"))?;
        let numbers: Vec<_> = found
            .iter()
            .map(|response| response.authorisation_number.as_deref())
            .collect();
        assert_eq!(numbers, [number], "{answer}");
    }
    Ok(())
}

/// Folding several decisions together would leave one entry wearing the last payer's fields.
#[test]
fn separates_several_decisions() -> Outcome {
    let raw = "REF*BB*ORPHAN~TRN*2*TRACE-A*1~HCR*A1~REF*BB*AUTH-A~TRN*2*TRACE-B*1~HCR*A3*!*E4~";

    assert_eq!(
        decisions(raw)?,
        [
            Response {
                authorisation_number: Some("AUTH-A".into()),
                ..decided("TRACE-A", Decision::Certified)
            },
            Response {
                reason_code: Some("E4".into()),
                ..decided("TRACE-B", Decision::Denied)
            },
        ]
    );
    assert_eq!(answer_to("TRN*2*TRACE-A*1~")?, Answer::default());
    Ok(())
}

/// A request is traced once, at the event, and a payer may decide about each service in it.
#[test]
fn matches_a_service_by_the_trace_of_its_event() -> Outcome {
    let raw = concat!(
        "HL*4*3*EV*1~TRN*2*TRACE-A*1~HCR*A6*AUTH-A~",
        "HL*5*4*SS*0~HCR*A1*AUTH-A~HL*6*4*SS*0~TRN*2*SERVICE-2*1~HCR*A3~HL*7*4*SS*0~HCR*A4~",
    );
    let traces: Vec<_> = decisions(raw)?
        .into_iter()
        .map(|response| (response.trace_number, response.decision))
        .collect();
    assert_eq!(
        traces,
        [
            ("TRACE-A".into(), Decision::Modified),
            ("TRACE-A".into(), Decision::Certified),
            ("SERVICE-2".into(), Decision::Denied),
            ("TRACE-A".into(), Decision::Pended),
        ]
    );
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
        // The number the payer gave its own answer says nothing about which request it answers.
        "TRN*1*PAYER-1*1~HCR*A1~",
        // Another patient, and then a service of theirs.
        "HL*4*3*EV*0~TRN*2*TRACE-A*1~HCR*A1~HL*5*2*22*1~HL*6*5*EV*0~HCR*A3~",
        "HL*4*3*EV*0~TRN*2*TRACE-A*1~HL*5*3*EV*1~HL*6*5*SS*0~HCR*A3~",
    ] {
        assert!(
            error_of(answer_to(raw)).contains("no TRN of its own"),
            "{raw}"
        );
    }
}

/// What the payer says about the next patient is not part of the decision before it.
#[test]
fn leaves_what_belongs_to_the_next_event_off_the_last_decision() -> Outcome {
    let raw = concat!(
        "HL*4*3*EV*0~TRN*2*TRACE-A*1~HCR*A1*AUTH-A~",
        "HL*5*3*EV*0~TRN*2*TRACE-B*1~AAA*N**33*C~HSD*VS*9~DTP*007*D8*20260901~MSG*Resubmit~",
    );
    assert_eq!(
        answer_to(raw)?,
        Answer {
            decisions: vec![Response {
                authorisation_number: Some("AUTH-A".into()),
                ..decided("TRACE-A", Decision::Certified)
            }],
            rejections: vec![Rejection {
                valid_request: "N".into(),
                reason_code: "33".into(),
                follow_up_action_code: Some("C".into()),
            }],
        }
    );
    Ok(())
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
        ("C", Decision::Cancelled, false, false),
        ("CT", Decision::ContactPayer, false, false),
        ("NA", Decision::NotRequired, false, false),
    ] {
        let raw = format!("TRN*2*TRACE-1*1~HCR*{code}~");
        assert_eq!(decisions(&raw)?, [decided("TRACE-1", decision)], "{code}");
        assert_eq!(decision.is_authorised(), authorised, "{code}");
        assert_eq!(decision.is_pending(), pending, "{code}");
    }
    // The place counts from the start of the document, like that of every other error.
    assert_eq!(
        error_of(answer_to("TRN*2*TRACE-1*1~HCR*ZZ~")),
        "[invalid_element] (01 of segment HCR #4) HCR01 carried \"ZZ\", which is not an action code this decoder knows"
    );
    Ok(())
}

#[test]
fn reads_the_days_an_authorisation_is_valid_in_either_order() -> Outcome {
    for (dates, from, to) in [
        ("DTP*007*D8*20260901~", Some("2026-09-01"), None),
        (
            "DTP*007*D8*20260901~DTP*036*D8*20261130~",
            Some("2026-09-01"),
            Some("2026-11-30"),
        ),
        (
            "DTP*036*D8*20261130~DTP*007*D8*20260901~",
            Some("2026-09-01"),
            Some("2026-11-30"),
        ),
        ("DTP*036*D8*20261130~", None, Some("2026-11-30")),
        ("DTP*007*RD8*20260901-~", Some("2026-09-01"), None),
        ("DTP*007*RD8*20260901~", Some("2026-09-01"), None),
        ("DTP*007*D8*not-a-date~", None, None),
        ("DTP*007*RD8*nope-20260901~", None, None),
        ("DTP*007*XX*20260901~", None, None),
        ("DTP*102*D8*20260901~", None, None),
    ] {
        let expected = Response {
            effective_from: from.map(day),
            effective_to: to.map(day),
            ..decided("TRACE-1", Decision::Certified)
        };
        assert_eq!(
            decisions(&format!("TRN*2*TRACE-1*1~HCR*A1~{dates}"))?,
            [expected],
            "{dates}"
        );
    }
    Ok(())
}

#[test]
fn leaves_out_a_count_it_cannot_read() -> Outcome {
    for count in ["not-a-number", "3oops", ""] {
        let raw = format!("TRN*2*TRACE-1*1~HCR*A1~HSD*VS*{count}~");
        let expected = Response {
            certified_unit: Some("VS".into()),
            ..decided("TRACE-1", Decision::Certified)
        };
        assert_eq!(decisions(&raw)?, [expected], "{count}");
    }
    Ok(())
}
