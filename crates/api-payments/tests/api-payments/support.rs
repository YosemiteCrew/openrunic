//! What the tests start from: patients, bills, money, and the people who deal with them.

use jiff::SignedDuration;
use openrunic_api_core::{
    Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_api_payments::routes;
use openrunic_database::{
    Filter, Practice,
    tables::{
        Table,
        clinical::Encounter,
        financial::{ChargeItem, Claim, ClaimLine, Payment, Statement},
        practice::Facility,
        records::AuditEvent,
        registration::Patient,
        scheduling::Appointment,
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

/// Where something can be done with one payment or one statement: the functions of `path`.
pub type Step = fn(Uuid) -> String;

/// The routes on a copy of the demo practice.
pub async fn practice() -> Demo {
    Demo::new(routes()).await.unwrap()
}

/// So many days before now, or after it when there are less than none.
pub fn days_ago(days: i64) -> Instant {
    (*Instant::now() - SignedDuration::from_hours(24 * days)).into()
}

/// Whether this is when something was done just now. The server and the database each have a clock, and
/// the two need not agree to the second.
pub fn just_now(at: Instant) -> bool {
    at > days_ago(1) && at < days_ago(-1)
}

/// What opens the page where a bill can be paid. No two are alike in all practices together, and the
/// tests share a database that is kept, so every one of them needs a new one.
pub fn link() -> String {
    Uuid::now_v7().simple().to_string()
}

/// The first object, with everything the second one says in its place.
pub fn with(mut first: Value, second: &Value) -> Value {
    let second = second.as_object().unwrap().clone();
    first.as_object_mut().unwrap().extend(second);
    first
}

/// Somebody who is registered and with whom nobody has had anything to do yet.
pub async fn newcomer(practice: &Practice) -> Uuid {
    let new = json!({
        "mrn": Uuid::new_v4(),
        "givenName": "Testina",
        "familyName": "Newcomer",
        "birthDate": "1990-02-03",
    });
    practice.insert::<Patient>(&new).await.unwrap().id
}

/// Somebody who is registered and with whom nobody has had anything to do yet.
pub async fn stranger(demo: &Demo) -> Uuid {
    let practice = demo.open().await.unwrap();
    let patient = newcomer(&practice).await;
    practice.commit().await.unwrap();
    patient
}

/// Books somebody at a site for today. From then on everybody who works there looks after them.
pub async fn book(demo: &Demo, patient: Uuid, site: &str) {
    let booking = json!({
        "facilityId": demo.id_of::<Facility>("code", site).await.unwrap(),
        "patientId": patient,
        "providerId": demo.principal("clinician").subject,
        "typeCode": "TEST",
        "typeDisplay": "Test visit",
        "start": days_ago(0),
        "end": days_ago(-1),
        "durationMinutes": 1440,
    });
    demo.insert::<Appointment>(&booking).await.unwrap();
}

/// Somebody the biller of the main site looks after.
pub async fn patient(demo: &Demo) -> Uuid {
    let patient = stranger(demo).await;
    book(demo, patient, "SPR").await;
    patient
}

/// The biller, with this site and no other.
pub async fn biller_at<'a>(demo: &'a Demo, site: &str) -> Person<'a> {
    demo.signed_in(Principal {
        facilities: vec![demo.id_of::<Facility>("code", site).await.unwrap()],
        ..demo.principal("biller")
    })
}

/// This patient, in the portal.
pub fn in_the_portal(demo: &Demo, patient: Uuid) -> Person<'_> {
    demo.signed_in(Principal {
        subject: patient.to_string(),
        own_chart: Some(patient),
        ..demo.principal("patient-portal")
    })
}

/// Fifty dollars from the patient, unless this says something else.
pub fn fifty_dollars(from: Uuid, except: &Value) -> Value {
    let payment = json!({
        "patientId": from, "source": "PATIENT", "method": "CARD", "amountCents": 5_000,
    });
    with(payment, except)
}

/// The same, written down behind the back of the API.
pub async fn payment(demo: &Demo, from: Uuid, except: Value) -> Payment {
    demo.insert(&fifty_dollars(from, &except)).await.unwrap()
}

/// A bill of 25 dollars, unless this says something else.
pub fn bill(to: Uuid, except: &Value) -> Value {
    with(json!({ "patientId": to, "balanceCents": 2_500 }), except)
}

/// The same, written down behind the back of the API.
pub async fn statement(demo: &Demo, to: Uuid, except: Value) -> Statement {
    demo.insert(&bill(to, &except)).await.unwrap()
}

/// A bill the patient has had for so many days, and one notice about it as long ago.
pub async fn sent(demo: &Demo, to: Uuid, days: i64, except: Value) -> Statement {
    let sent = json!({
        "status": "SENT",
        "dunningCycle": 1,
        "deliveredVia": "EMAIL",
        "deliveredAt": days_ago(days),
        "lastNoticeAt": days_ago(days),
    });
    statement(demo, to, with(sent, &except)).await
}

/// The only row with this identifier, as it is now.
pub async fn row<T: Table>(demo: &Demo, id: Uuid) -> T {
    let mut rows = demo
        .rows::<T>(&Filter::default().is("id", id))
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    rows.remove(0)
}

/// Changes a row behind the back of the API.
pub async fn alter<T: Table>(demo: &Demo, filter: &Filter, change: Value) {
    let practice = demo.open().await.unwrap();
    practice.update::<T>(filter, &change).await.unwrap();
    practice.commit().await.unwrap();
}

/// A claim of the demo practice, for something to be applied to.
pub async fn claim(demo: &Demo) -> Uuid {
    demo.rows::<Claim>(&Filter::default()).await.unwrap()[0].id
}

/// A claim about a visit of this patient to the main site. Both are otherwise like the first ones of the
/// demo practice.
pub async fn claim_about(demo: &Demo, patient: Uuid) -> Uuid {
    let first: Claim = row(demo, claim(demo).await).await;
    let theirs = json!({
        "id": Uuid::now_v7(),
        "patientId": patient,
        "facilityId": demo.id_of::<Facility>("code", "SPR").await.unwrap(),
        "appointmentId": null,
    });
    let visit = row::<Encounter>(demo, first.encounter_id).await;
    let visit: Encounter = demo.insert(&with(json!(visit), &theirs)).await.unwrap();
    let theirs = json!({ "id": Uuid::now_v7(), "patientId": patient, "encounterId": visit.id });
    let about: Claim = demo.insert(&with(json!(first), &theirs)).await.unwrap();
    about.id
}

/// A charge of the demo practice, for something to be applied to.
pub async fn charge(demo: &Demo) -> Uuid {
    demo.rows::<ChargeItem>(&Filter::default()).await.unwrap()[0].id
}

/// A line of a claim of the demo practice, for something to be applied to.
pub async fn line(demo: &Demo) -> Uuid {
    demo.rows::<ClaimLine>(&Filter::default()).await.unwrap()[0].id
}

/// A charge for a visit of this patient, and otherwise like the first one of the demo practice.
pub async fn charge_about(demo: &Demo, patient: Uuid) -> Uuid {
    let first: ChargeItem = row(demo, charge(demo).await).await;
    let visit = row::<Claim>(demo, claim_about(demo, patient).await).await;
    let theirs = json!({
        "id": Uuid::now_v7(), "patientId": patient, "encounterId": visit.encounter_id,
    });
    let about: ChargeItem = demo.insert(&with(json!(first), &theirs)).await.unwrap();
    about.id
}

/// Every entry in the audit trail with this action.
pub async fn entries(demo: &Demo, action: &str) -> Vec<AuditEvent> {
    let mut trail = demo.trail().await.unwrap();
    trail.retain(|entry| entry.action == action);
    trail
}

/// What an entry says besides which request it is about.
pub fn noted(entry: &AuditEvent) -> Value {
    let mut noted = entry.metadata.clone().unwrap();
    for of_the_request in ["requestId", "method", "path"] {
        noted
            .as_object_mut()
            .unwrap()
            .remove(of_the_request)
            .unwrap();
    }
    noted
}

/// The status, the sentence, and what is wrong with which field.
pub fn refusal(answer: &Answered) -> (u16, String, Vec<(String, String)>) {
    let problem = answer.problem().unwrap();
    let issues = problem
        .errors
        .into_iter()
        .map(|issue| (issue.path, issue.message));
    (answer.status, problem.detail, issues.collect())
}
