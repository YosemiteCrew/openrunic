//! Everything that is sent and answered, as the apps and the server read and write it.

use std::collections::BTreeMap;

use openrunic_api_core::{
    openapi,
    testing::{query_there_and_back, there_and_back},
};
use openrunic_api_exchange::{
    arrival::ArrivedDocument,
    path,
    referrals::{
        Attendance, Booking, NewReferral, ReferralQuery, ReferralSort, Refusal, Report, Sending,
    },
    routes,
    visits::{Participant, VisitEnd, VisitQuery},
};
use serde_json::{Value, json};
use uuid::Uuid;

#[test]
fn an_app_and_the_server_mean_the_same_by_everything_they_send() {
    let id = Uuid::now_v7();
    let at = "2026-09-01T09:00:00.000Z";
    let smallest = json!({
        "patientId": id,
        "referredById": id,
        "specialtyCode": "394579002",
        "specialtyDisplay": "Cardiology",
        "receivingPractice": "Example Cardiology Associates",
    });
    let mut full = smallest.clone();
    let more = json!({
        "encounterId": id,
        "priority": "ASAP",
        "receivingNpi": "1234567890",
        "receivingPhone": "+1 555 0123",
        "reasonCodes": ["I25.10"],
        "reasonText": "Chest pain on exertion",
        "note": "Speaks Spanish",
        "authorisationNumber": "AUTH-1",
    });
    full.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    there_and_back::<NewReferral>(&smallest).unwrap();
    there_and_back::<NewReferral>(&full).unwrap();
    there_and_back::<Sending>(&json!({})).unwrap();
    let sending = json!({ "receivingPractice": "Another Practice", "authorisationNumber": "A" });
    there_and_back::<Sending>(&sending).unwrap();
    there_and_back::<Refusal>(&json!({ "reason": "Closed list" })).unwrap();
    there_and_back::<Booking>(&json!({ "scheduledFor": at })).unwrap();
    there_and_back::<Attendance>(&json!({ "seenAt": at })).unwrap();
    there_and_back::<Report>(&json!({ "reportReceivedAt": at })).unwrap();
    let report = json!({ "reportReceivedAt": at, "reportDocumentId": id });
    there_and_back::<Report>(&report).unwrap();
    there_and_back::<ArrivedDocument>(&json!({ "document": "<x/>" })).unwrap();
    let guest = json!({ "participantId": id, "role": "guest", "ttlSeconds": 60 });
    there_and_back::<Participant>(&guest).unwrap();
    there_and_back::<VisitEnd>(&json!({})).unwrap();
    there_and_back::<VisitEnd>(&json!({ "reasonCode": "completed" })).unwrap();

    let who = format!("patientId={id}&encounterId={id}&referredById={id}&status=SENT");
    let what = "priority=URGENT&specialtyCode=394579002&openOnly=true&sort=sentAt&order=asc";
    let query = format!("page=2&pageSize=200&{who}&{what}");
    query_there_and_back::<ReferralQuery>(&query).unwrap();
    let when = "from=2026-08-17T00:00:00.000Z&to=2026-08-18T00:00:00.000Z&page=2&pageSize=5";
    let query = format!("{when}&appointmentId={id}&status=OPEN&sort=createdAt&order=desc");
    query_there_and_back::<VisitQuery>(&query).unwrap();
}

/// An app that asks for nothing in particular asks for the same as one that says nothing.
#[test]
fn what_is_left_out_is_what_an_app_begins_with() {
    let said: ReferralQuery = query_there_and_back("").unwrap();
    assert_eq!(said, ReferralQuery::default());
    assert_eq!(said.sort, ReferralSort::CreatedAt);
    let said: VisitQuery = query_there_and_back("").unwrap();
    assert_eq!(said, VisitQuery::default());
    let guest = json!({ "participantId": Uuid::now_v7(), "role": "guest" });
    assert_eq!(
        there_and_back::<Participant>(&guest).unwrap().ttl_seconds,
        900
    );
}

#[test]
fn every_route_is_published_with_who_may_use_it_and_what_it_answers() {
    let document: Value = openapi::document(&routes()).unwrap();
    let mut found = BTreeMap::new();
    for (address, methods) in document["paths"].as_object().unwrap() {
        for (method, operation) in methods.as_object().unwrap() {
            let answers = operation["responses"].as_object().unwrap().keys();
            let said = format!(
                "{} {}",
                operation["x-openrunic-permission"].as_str().unwrap(),
                answers.cloned().collect::<Vec<_>>().join(" ")
            );
            let name = operation["operationId"].as_str().unwrap().to_owned();
            assert!(!operation["summary"].as_str().unwrap().is_empty(), "{name}");
            assert!(
                !operation["description"].as_str().unwrap().is_empty(),
                "{name}"
            );
            found.insert(name, format!("{method} {address} {said}"));
        }
    }
    let id = "{id}";
    let step = |address: String| format!("post {address} order.write 200 400 401 403 404 409 422");
    let bare_step = |address: String| format!("post {address} order.write 200 400 401 403 404 409");
    let expected = [
        (
            "getPatientCcd",
            format!(
                "get {} patient.read 200 400 401 403 404",
                path::chart_summary(id)
            ),
        ),
        (
            "importCcd",
            format!(
                "post {} document.write 200 400 401 403 409 422",
                path::READ_SUMMARY
            ),
        ),
        (
            "listReferrals",
            format!("get {} order.read 200 400 401 403", path::REFERRALS),
        ),
        (
            "getReferral",
            format!("get {} order.read 200 400 401 403 404", path::referral(id)),
        ),
        (
            "createReferral",
            format!(
                "post {} order.write 201 400 401 403 404 409 422",
                path::REFERRALS
            ),
        ),
        ("sendReferral", step(path::send_referral(id))),
        ("acceptReferral", bare_step(path::accept_referral(id))),
        ("declineReferral", step(path::decline_referral(id))),
        ("scheduleReferral", step(path::schedule_referral(id))),
        ("markReferralSeen", step(path::see_referral(id))),
        ("closeReferral", step(path::report_referral(id))),
        ("cancelReferral", bare_step(path::cancel_referral(id))),
        (
            "openTelehealthVisit",
            format!(
                "post {} appointment.write 201 400 401 403 404 409 501 502",
                path::open_visit(id)
            ),
        ),
        (
            "issueTelehealthJoinToken",
            format!(
                "post {} telehealth.join 200 400 401 403 404 409 422 501 502",
                path::join_visit(id)
            ),
        ),
        (
            "endTelehealthVisit",
            format!(
                "post {} appointment.write 200 400 401 403 404 409 422 501 502",
                path::end_visit(id)
            ),
        ),
        (
            "getTelehealthVisit",
            format!(
                "get {} appointment.read 200 400 401 403 404",
                path::visit(id)
            ),
        ),
        (
            "listTelehealthVisits",
            format!("get {} appointment.read 200 400 401 403", path::VISITS),
        ),
    ];
    let expected: BTreeMap<_, _> = expected
        .into_iter()
        .map(|(name, said)| (name.to_owned(), said))
        .collect();
    assert_eq!(found, expected);
    // CDS Hooks describes itself.
    assert_eq!(routes().len(), expected.len() + 2);
}
