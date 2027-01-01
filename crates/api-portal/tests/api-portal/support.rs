//! What several of these tests start from.

use jiff::SignedDuration;
use openrunic_api_core::{
    Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_database::tables::{
    Table,
    clinical::{
        AllergyIntolerance, Condition, Encounter, Immunization, MedicationStatement, Observation,
    },
    financial::{ChargeItem, Payment, PaymentAllocation, Statement},
    forms::{FormDefinition, FormSubmission},
    inbox::{Message, MessageThread},
    practice::{Facility, User},
    records::AuditEvent,
    registration::{Document, Patient},
    scheduling::Appointment,
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

/// So long from now, or before it. A test never relies on the days in the demo practice.
pub fn moment(from_now: SignedDuration) -> Instant {
    Instant::from(*Instant::now() + from_now)
}

/// The session of this patient in the portal.
pub fn portal(demo: &Demo, patient: Uuid) -> Principal {
    Principal {
        subject: patient.to_string(),
        own_chart: Some(patient),
        ..demo.principal("patient-portal")
    }
}

/// A patient who may use the portal and has nothing in their chart, and them signed in.
pub async fn patient(demo: &Demo) -> (Uuid, Person<'_>) {
    let row = json!({
        "mrn": Uuid::new_v4().simple(),
        "givenName": "Exampla",
        "familyName": "Newcomer",
        "birthDate": "1990-02-03",
        "portalEnabled": true,
    });
    let id = demo.insert::<Patient>(&row).await.unwrap().id;
    (id, demo.signed_in(portal(demo, id)))
}

/// Adds a row to somebody's chart.
pub async fn add<T: Table>(demo: &Demo, patient: Uuid, mut row: Value) -> T {
    row["patientId"] = json!(patient);
    demo.insert(&row).await.unwrap()
}

/// An appointment at the first site, so long from now, with whatever else is said about it.
pub async fn book(
    demo: &Demo,
    patient: Uuid,
    from_now: SignedDuration,
    more: Value,
) -> Appointment {
    let start = moment(from_now);
    let mut row = json!({
        "facilityId": demo.id_of::<Facility>("code", "SPR").await.unwrap(),
        "providerId": demo.id_of::<User>("email", "a.okafor@demo.invalid").await.unwrap(),
        "typeCode": "check-up",
        "typeDisplay": "Check-up",
        "start": start,
        "end": Instant::from(*start + SignedDuration::from_mins(30)),
        "durationMinutes": 30,
    });
    let more = more.as_object().cloned().unwrap_or_default();
    row.as_object_mut().unwrap().extend(more);
    add(demo, patient, row).await
}

/// A conversation of this kind, with the last message so many minutes ago.
pub async fn thread(demo: &Demo, patient: Uuid, kind: &str, minutes_ago: i64) -> MessageThread {
    let row = json!({
        "kind": kind,
        "subject": "Question about my results",
        "lastMessageAt": moment(SignedDuration::from_mins(-minutes_ago)),
    });
    add(demo, patient, row).await
}

/// Something the practice said in a conversation.
pub async fn said(demo: &Demo, thread: &MessageThread, read: bool) -> Message {
    let row = json!({
        "threadId": thread.id,
        "senderType": "USER",
        "body": "Your results are ready to discuss.",
        "sentAt": thread.last_message_at,
        "readAt": read.then(|| moment(SignedDuration::ZERO)),
    });
    add(demo, thread.patient_id.unwrap(), row).await
}

/// A statement in this state with so many cents left on it.
pub async fn statement(demo: &Demo, patient: Uuid, status: &str, cents: i32) -> Statement {
    let row = json!({ "status": status, "balanceCents": cents, "currency": "EUR" });
    add(demo, patient, row).await
}

/// A visit of so many days ago with one charge of so many cents, entered an hour ago.
pub async fn charged(demo: &Demo, patient: Uuid, days_ago: i64, cents: i32) -> ChargeItem {
    let facility = demo.id_of::<Facility>("code", "SPR").await.unwrap();
    let provider = demo.id_of::<User>("email", "a.okafor@demo.invalid");
    let provider = provider.await.unwrap();
    let visit = json!({
        "facilityId": facility,
        "providerId": provider,
        "class": "AMBULATORY",
        "status": "COMPLETED",
        "startedAt": moment(SignedDuration::from_hours(-24 * days_ago)),
        "createdAt": moment(SignedDuration::from_hours(-1)),
    });
    let visit: Encounter = add(demo, patient, visit).await;
    let charge = json!({
        "facilityId": facility,
        "encounterId": visit.id,
        "code": "99213",
        "display": "Office visit",
        "unitPriceCents": cents,
        "totalPriceCents": cents,
        "renderingProviderId": provider,
        "serviceDate": visit.started_at.day(),
        "createdAt": visit.created_at,
    });
    add(demo, patient, charge).await
}

/// A payment for this charge that no statement has heard of.
pub async fn paid_for(demo: &Demo, charge: &ChargeItem, cents: i32) {
    let payment = json!({
        "source": "PATIENT",
        "method": "CASH",
        "status": "POSTED",
        "amountCents": cents,
        "receivedAt": moment(SignedDuration::ZERO),
        "postedAt": moment(SignedDuration::ZERO),
    });
    let payment: Payment = add(demo, charge.patient_id, payment).await;
    let part = json!({
        "paymentId": payment.id,
        "chargeItemId": charge.id,
        "amountCents": cents,
    });
    add::<PaymentAllocation>(demo, charge.patient_id, part).await;
}

/// A form, which somebody has begun to fill in.
pub async fn form(demo: &Demo, patient: Uuid, values: Value) -> FormSubmission {
    let row = json!({
        "key": Uuid::new_v4().simple(),
        "version": 1,
        "title": "Patient intake",
        "description": "Information for your care team.",
    });
    let form: FormDefinition = demo.insert(&row).await.unwrap();
    let row = json!({
        "formDefinitionId": form.id,
        "status": "IN_PROGRESS",
        "values": values,
    });
    add(demo, patient, row).await
}

/// One of everything the portal shows.
pub async fn fill(demo: &Demo, patient: Uuid) -> MessageThread {
    book(demo, patient, SignedDuration::from_hours(1), json!({})).await;
    let row = json!({ "code": "J45.909", "display": "Unspecified asthma, uncomplicated" });
    add::<Condition>(demo, patient, row).await;
    let row = json!({ "display": "Metformin 500 mg oral tablet" });
    add::<MedicationStatement>(demo, patient, row).await;
    let row = json!({ "substanceDisplay": "Penicillin V" });
    add::<AllergyIntolerance>(demo, patient, row).await;
    let given = moment(SignedDuration::from_hours(-24));
    let row = json!({ "cvxCode": "150", "display": "Influenza vaccine", "administeredAt": given });
    add::<Immunization>(demo, patient, row).await;
    add::<Document>(demo, patient, document()).await;
    add::<Observation>(demo, patient, haemoglobin()).await;
    form(demo, patient, json!({ "consent": true })).await;
    statement(demo, patient, "SENT", 2_500).await;
    let thread = thread(demo, patient, "PATIENT", 5).await;
    said(demo, &thread, false).await;
    thread
}

/// A document that was filed.
pub fn document() -> Value {
    json!({
        "category": "11488-4",
        "title": "Consult note",
        "storageKey": "documents/consult-note.pdf",
        "contentType": "application/pdf",
        "sha256": "a".repeat(64),
        "byteSize": 20_480,
        "status": "FILED",
        "receivedAt": "2026-03-04T05:06:07.000Z",
        "filedAt": "2026-03-05T05:06:07.000Z",
    })
}

/// A value that is too low.
pub fn haemoglobin() -> Value {
    json!({
        "code": "718-7",
        "display": "Haemoglobin",
        "status": "FINAL",
        "valueNumber": 11.2,
        "unit": "g/dL",
        "referenceLow": 12,
        "referenceHigh": 16,
        "effectiveAt": "2026-03-04T05:06:07.000Z",
    })
}

/// What is wrong with a request, as `path: message`.
pub fn complaints(answer: &Answered) -> Vec<String> {
    let issues = answer.problem().unwrap().errors.into_iter();
    issues
        .map(|issue| format!("{}: {}", issue.path, issue.message))
        .collect()
}

/// What was written down since there were this many entries.
pub async fn trail_since(demo: &Demo, before: usize) -> Vec<AuditEvent> {
    demo.trail().await.unwrap().split_off(before)
}
