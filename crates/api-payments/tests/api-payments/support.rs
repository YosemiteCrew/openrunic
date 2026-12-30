//! What the tests start from: patients, bills, money, and the people who deal with them.

use jiff::SignedDuration;
use openrunic_api_core::{
    Page, Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_api_payments::{lines::StatementLineAnswer, path, routes};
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
pub async fn claim_line(demo: &Demo) -> Uuid {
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

/// The demo practice in the middle of a clinic day. Its patients have had bills for a while then. Its fee sheet and its visits
/// are there as well, because what somebody changes on them can change what a bill says.
pub async fn clinic_day() -> Demo {
    let mut all = routes();
    all.extend(openrunic_api_claims::routes());
    all.extend(openrunic_api_clinical::routes());
    Demo::on(Instant::now().day(), all).await.unwrap()
}

/// What a statement is made of, as this person sees it.
pub async fn lines(person: &Person<'_>, statement: Uuid) -> Vec<StatementLineAnswer> {
    let answer = person.get(&path::statement_lines(statement)).await;
    assert_eq!(answer.status, 200, "{answer}");
    answer.json::<Page<_>>().unwrap().data
}

/// The only line of a statement, as the biller sees it.
pub async fn line(demo: &Demo, statement: &Statement) -> StatementLineAnswer {
    let mut lines = lines(&demo.signed_in_as("biller"), statement.id).await;
    assert_eq!(lines.len(), 1, "{lines:?}");
    lines.remove(0)
}

/// The statement of the demo practice about which so much is still owed.
pub async fn owed(demo: &Demo, balance: i32) -> Statement {
    let filter = Filter::default().is("balanceCents", balance);
    demo.rows::<Statement>(&filter).await.unwrap().remove(0)
}

/// The claim about the only visit of a statement.
pub async fn claim_of(demo: &Demo, statement: &Statement) -> Claim {
    let visit = line(demo, statement).await.encounter_id;
    let filter = Filter::default().is("encounterId", visit);
    demo.rows::<Claim>(&filter).await.unwrap().remove(0)
}

/// The charges of a visit, in the order in which a line has them.
pub async fn charges_of(demo: &Demo, visit: Uuid) -> Vec<ChargeItem> {
    let filter = Filter::default().is("encounterId", visit);
    let mut charges = demo.rows::<ChargeItem>(&filter).await.unwrap();
    charges.sort_by_key(|charge| (charge.service_date, charge.id));
    charges
}

/// Another claim about the same charges, which says this besides.
pub async fn claimed_again(demo: &Demo, claim: &Claim, besides: Value) -> Uuid {
    let own = with(besides, &json!({ "id": Uuid::now_v7() }));
    let again: Claim = demo.insert(&with(json!(claim), &own)).await.unwrap();
    let lines = Filter::default().is("claimId", claim.id);
    for line in demo.rows::<ClaimLine>(&lines).await.unwrap() {
        let own = json!({ "id": Uuid::now_v7(), "claimId": again.id });
        let line = with(json!(line), &own);
        demo.insert::<ClaimLine>(&line).await.unwrap();
    }
    again.id
}

/// Changes a claim behind the back of the API.
pub async fn becomes(demo: &Demo, claim: Uuid, change: Value) {
    alter::<Claim>(demo, &Filter::default().is("id", claim), change).await;
}

/// So much for one charge on a statement, the way an app sends it, unless this says something else.
pub fn paid_towards(statement: &Statement, charge: Uuid, cents: i32, except: &Value) -> Value {
    let part = json!({
        "patientId": statement.patient_id, "chargeItemId": charge, "amountCents": cents,
    });
    let payment = json!({
        "id": Uuid::now_v7(), "patientId": statement.patient_id, "source": "PATIENT",
        "method": "CASH", "status": "POSTED", "amountCents": cents, "allocations": [part],
        "settles": true,
    });
    with(payment, except)
}

/// The statement about 25 dollars, and the charge on it that is open.
pub async fn twenty_five_dollars(demo: &Demo) -> (Statement, Uuid) {
    let statement = owed(demo, 2_500).await;
    let open = line(demo, &statement).await.open;
    (statement, open[0].charge_item_id.unwrap())
}
