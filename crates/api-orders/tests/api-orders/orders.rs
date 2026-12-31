//! Orders, from the draft until nothing more can come of them.

use openrunic_api_core::{Kind, Page};
use openrunic_api_orders::{orders::OrderAnswer, path, results::ReportAnswer};
use openrunic_database::tables::orders::{DiagnosticReport, ServiceRequest, ServiceRequestStatus};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Clinic, changes_only, finds, just, refused, says, told, with, wrong};

/// The address of a step that is taken on an order with this id.
type Step = fn(Uuid) -> String;

const STATES: [ServiceRequestStatus; 9] = [
    ServiceRequestStatus::Draft,
    ServiceRequestStatus::Pended,
    ServiceRequestStatus::Signed,
    ServiceRequestStatus::Transmitted,
    ServiceRequestStatus::InProgress,
    ServiceRequestStatus::Resulted,
    ServiceRequestStatus::Completed,
    ServiceRequestStatus::Cancelled,
    ServiceRequestStatus::EnteredInError,
];

/// An order for Testina in this state.
async fn order_in(clinic: &Clinic, status: ServiceRequestStatus) -> ServiceRequest {
    let status = json!({ "status": status });
    clinic.add(clinic.testina.new_order(), status).await
}

#[tokio::test]
async fn an_order_gets_the_usual_where_nothing_is_said() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let new = clinic.testina.new_order();
    let answer = doctor.post(path::ORDERS, &new).await;
    let order: OrderAnswer = told(&answer, 201);
    // Nobody has said when it was asked for, so it was now. That is by the clock of the database.
    assert_eq!((*order.created_at - *order.requested_at).as_mins(), 0);
    let address = path::order(order.id);
    assert_eq!(answer.header("location"), address);

    let usual = json!({
        "id": order.id,
        "encounterId": null,
        "category": "LAB",
        "status": "DRAFT",
        "intent": "ORDER",
        "priority": "ROUTINE",
        "specimenTypeCode": null,
        "reasonCodes": [],
        "aoeAnswers": null,
        "note": null,
        "requisitionNumber": null,
        "performingLabName": null,
        "labRef": null,
        "requestedAt": order.requested_at,
        "scheduledFor": null,
        "transmittedAt": null,
        "createdAt": order.created_at,
        "updatedAt": order.updated_at,
    });
    assert_eq!(told::<Value>(&answer, 201), with(new, usual));
    assert_eq!(told::<OrderAnswer>(&doctor.get(&address).await, 200), order);
}

#[tokio::test]
async fn everything_that_is_said_about_an_order_is_kept() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let all = json!({
        "encounterId": clinic.testina.visit,
        "category": "IMAGING",
        "status": "PENDED",
        "intent": "PLAN",
        "priority": "STAT",
        "specimenTypeCode": "119297000",
        "reasonCodes": ["R50.9"],
        "aoeAnswers": { "fasting": true, "medicines": ["none"] },
        "note": "Patient has fasted.",
        "requisitionNumber": "REQ-000114",
        "performingLabName": "Testville Reference Lab",
        "scheduledFor": "2026-08-14T09:00:00.000Z",
    });
    let all = with(clinic.testina.new_order(), all);
    let answer = doctor.post(path::ORDERS, &all).await;
    says(&answer, 201, &all);
    says(&doctor.get(answer.header("location")).await, 200, &all);
}

/// Another program can send a name of nothing but blanks. Everybody who is told of it would have to look for that.
#[tokio::test]
async fn a_laboratory_whose_name_is_blank_has_none() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    for name in ["", " ", "\t \u{a0}\n"] {
        let blank = json!({ "performingLabName": name });
        let order: ServiceRequest = clinic.add(clinic.testina.new_order(), blank.clone()).await;
        let answer = doctor.get(&path::order(order.id)).await;
        assert_eq!(told::<OrderAnswer>(&answer, 200).performing_lab_name, None);
        let report: DiagnosticReport = clinic.add(clinic.testina.new_report(), blank).await;
        let answer = doctor.get(&path::result(report.id)).await;
        assert_eq!(told::<ReportAnswer>(&answer, 200).performing_lab_name, None);
    }
}

#[tokio::test]
async fn a_correction_of_an_order_changes_what_it_names_and_nothing_else() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let order = path::order(order_in(&clinic, ServiceRequestStatus::Signed).await.id);
    for change in [
        json!({
            "priority": "ASAP",
            "specimenTypeCode": "119297000",
            "reasonCodes": ["R50.9", "D64.9"],
            "aoeAnswers": { "fasting": false },
            "note": "Patient ate breakfast.",
            "requisitionNumber": "REQ-000115",
            "performingLabName": "Testville Reference Lab",
            "scheduledFor": "2026-08-15T09:00:00.000Z",
        }),
        json!({ "priority": "URGENT" }),
        json!({ "note": "Patient ate lunch as well." }),
        json!({ "reasonCodes": [] }),
    ] {
        changes_only(&doctor, &order, &change).await;
    }
}

#[tokio::test]
async fn the_state_of_an_order_and_what_it_is_for_cannot_be_corrected() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let order = order_in(&clinic, ServiceRequestStatus::Draft).await;
    for change in [
        json!({ "status": "TRANSMITTED" }),
        json!({ "transmittedAt": "2026-08-15T09:00:00.000Z" }),
        json!({ "code": "718-7" }),
        json!({ "patientId": clinic.dummonde.patient }),
        json!({ "labRef": "LAB-1" }),
    ] {
        let named = with(json!({ "note": "And something else." }), change.clone());
        let answer = doctor.patch(&path::order(order.id), &named).await;
        assert_eq!(refused(&answer, 422).errors.len(), 1, "{change}: {answer}");
    }
    let nothing = doctor.patch(&path::order(order.id), &json!({})).await;
    assert_eq!(
        wrong(&nothing),
        [": the patch must change at least one field"]
    );
    assert_eq!(clinic.row::<ServiceRequest>(order.id).await, order);
}

#[tokio::test]
async fn orders_are_found_by_what_they_are_and_when_they_were_made() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let nurse = clinic.colleague_at("SPR").await.user;
    let first = json!({
        "encounterId": clinic.testina.visit,
        "requestedAt": "2026-08-12T09:00:00.000Z",
        "createdAt": "2026-08-20T09:00:00.000Z",
    });
    let first: ServiceRequest = clinic.add(clinic.testina.new_order(), first).await;
    let second = json!({
        "encounterId": clinic.dummonde.visit,
        "orderedById": nurse,
        "status": "SIGNED",
        "category": "IMAGING",
        "priority": "STAT",
        "requestedAt": "2026-08-18T09:00:00.000Z",
        "scheduledFor": "2026-08-14T09:00:00.000Z",
        "createdAt": "2026-08-19T09:00:00.000Z",
    });
    let second: ServiceRequest = clinic.add(clinic.dummonde.new_order(), second).await;
    let (one, two) = (first.id, second.id);
    let of_testina = format!("patientId={}", clinic.testina.patient);
    let of_the_visit = format!("encounterId={}", clinic.dummonde.visit);
    let of_the_doctor = format!("orderedById={}", clinic.testina.doctor);
    let questions: [(&str, &[Uuid]); 18] = [
        ("", &[one, two]),
        (&of_testina, &[one]),
        (&of_the_visit, &[two]),
        (&of_the_doctor, &[one]),
        ("status=SIGNED", &[two]),
        ("status=PENDED", &[]),
        ("category=LAB", &[one]),
        ("priority=STAT", &[two]),
        // From the first moment on, and up to the last one without it.
        ("from=2026-08-18T09:00:00.000Z", &[two]),
        ("to=2026-08-18T09:00:00.000Z", &[one]),
        (
            "from=2026-08-12T09:00:00.000Z&to=2026-08-18T09:00:00.001Z",
            &[one, two],
        ),
        ("order=desc", &[two, one]),
        ("sort=requestedAt", &[one, two]),
        ("sort=requestedAt&order=desc", &[two, one]),
        ("sort=createdAt", &[two, one]),
        ("sort=createdAt&order=desc", &[one, two]),
        // One that nobody has planned yet comes after all that are, and the other way round before them.
        ("sort=scheduledFor", &[two, one]),
        ("sort=scheduledFor&order=desc", &[one, two]),
    ];
    finds(&doctor, path::ORDERS, &[one, two], &questions).await;
}

#[tokio::test]
async fn a_list_of_orders_comes_in_pages_without_a_gap_or_a_repetition() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let practice = clinic.demo.open().await.unwrap();
    // All of them at the same moment, so nothing but their identifiers says which one is next.
    let at = json!({ "status": "PENDED", "requestedAt": "2026-08-12T09:00:00.000Z" });
    let new = with(clinic.testina.new_order(), at);
    let mut all = Vec::new();
    for _ in 0..5 {
        all.push(practice.insert::<ServiceRequest>(&new).await.unwrap().id);
    }
    practice.commit().await.unwrap();
    all.sort_unstable();
    for order in ["asc", "desc"] {
        let mut read = Vec::new();
        for (number, rows) in [(1, 2), (2, 2), (3, 1), (4, 0)] {
            let query = format!("status=PENDED&order={order}&pageSize=2&page={number}");
            let answer = doctor.get(&format!("{}?{query}", path::ORDERS)).await;
            let page: Page<OrderAnswer> = told(&answer, 200);
            assert_eq!(page.data.len(), rows, "{query}");
            let pages = json!({ "page": number, "pageSize": 2, "total": 5, "totalPages": 3 });
            assert_eq!(json!(page.page), pages);
            read.extend(page.data.into_iter().map(|order| order.id));
        }
        assert_eq!(read, all, "{order}");
    }
}

#[tokio::test]
async fn an_order_goes_only_where_it_can_go() {
    use ServiceRequestStatus::{Cancelled, Draft, InProgress, Pended, Signed, Transmitted};
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let steps: [(Step, _, &[_]); 3] = [
        (path::sign_order, Signed, &[Draft, Pended]),
        (path::transmit_order, Transmitted, &[Signed]),
        (
            path::cancel_order,
            Cancelled,
            &[Draft, Pended, Signed, Transmitted, InProgress],
        ),
    ];
    for (step, to, may_come_from) in steps {
        for from in STATES {
            let order = order_in(&clinic, from).await;
            let answer = doctor.post(&step(order.id), &json!({})).await;
            let now: ServiceRequest = clinic.row(order.id).await;
            if may_come_from.contains(&from) {
                assert_eq!(told::<OrderAnswer>(&answer, 200), now.clone().into());
                assert_eq!(now.status, to, "from {from:?}");
            } else {
                let problem = refused(&answer, 409);
                assert_eq!(problem.kind, Kind::InvalidTransition);
                let (from, to) = (json!(from), json!(to));
                let (from, to) = (from.as_str().unwrap(), to.as_str().unwrap());
                let start = format!("A order in {from} cannot move to {to}. It can move to: ");
                assert!(problem.detail.starts_with(&start), "{answer}");
                assert_eq!(now, order, "{answer}");
            }
        }
    }
}

#[tokio::test]
async fn whoever_cannot_take_a_step_is_told_what_they_can_do() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    for (status, address, refusal) in [
        (
            ServiceRequestStatus::Draft,
            path::transmit_order as Step,
            "A order in DRAFT cannot move to TRANSMITTED. It can move to: CANCELLED, \
             ENTERED_IN_ERROR, PENDED, SIGNED.",
        ),
        (
            ServiceRequestStatus::Resulted,
            path::cancel_order,
            "A order in RESULTED cannot move to CANCELLED. It can move to: COMPLETED, \
             ENTERED_IN_ERROR.",
        ),
        (
            ServiceRequestStatus::Completed,
            path::cancel_order,
            "A order in COMPLETED cannot move to CANCELLED. It can move to: ENTERED_IN_ERROR.",
        ),
    ] {
        let order = order_in(&clinic, status).await.id;
        let answer = doctor.post(&address(order), &json!({})).await;
        assert_eq!(refused(&answer, 409).detail, refusal);
    }
}

#[tokio::test]
async fn an_order_says_when_it_was_sent_and_not_when_it_was_signed_or_called_off() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let id = order_in(&clinic, ServiceRequestStatus::Pended).await.id;
    let take = async |step: String| told::<OrderAnswer>(&just(&doctor, &step).await, 200);
    assert_eq!(take(path::sign_order(id)).await.transmitted_at, None);
    let before = Instant::now();
    let sent = take(path::transmit_order(id)).await.transmitted_at;
    assert!(
        sent >= Some(before) && sent <= Some(Instant::now()),
        "{sent:?}"
    );
    assert_eq!(take(path::cancel_order(id)).await.transmitted_at, sent);
}

#[tokio::test]
async fn a_step_needs_no_body_and_does_not_take_one_that_says_something() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let order = order_in(&clinic, ServiceRequestStatus::Draft).await;
    let step = path::sign_order(order.id);
    let answer = doctor.post(&step, &json!({ "status": "COMPLETED" })).await;
    assert_eq!(wrong(&answer).len(), 1, "{answer}");
    assert_eq!(clinic.row::<ServiceRequest>(order.id).await, order);
    assert_eq!(
        told::<OrderAnswer>(&just(&doctor, &step).await, 200).id,
        order.id
    );
}

#[tokio::test]
async fn an_order_is_signed_once_when_two_people_sign_it_at_the_same_time() {
    let clinic = Clinic::open().await;
    let (doctor, colleague) = (clinic.doctor(), clinic.colleague_at("SPR").await);
    for _ in 0..5 {
        let step = path::sign_order(order_in(&clinic, ServiceRequestStatus::Draft).await.id);
        let (one, other) = tokio::join!(just(&doctor, &step), just(&colleague, &step));
        let mut statuses = [one.status, other.status];
        statuses.sort_unstable();
        assert_eq!(statuses, [200, 409], "{one} {other}");
    }
}
