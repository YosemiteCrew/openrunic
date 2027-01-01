//! What comes first when everything of a kind is listed, and what is found for a day.

use openrunic_api_core::testing::Demo;
use openrunic_database::{
    Filter,
    tables::{
        Table,
        care::{CarePlan, CareTeam, Device},
        clinical::{
            AllergyIntolerance, Condition, Encounter, Immunization, MedicationRequest,
            MedicationStatement, Observation, Procedure,
        },
        financial::Claim,
        forms::FormSubmission,
        inbox::Task,
        orders::{DiagnosticReport, ImagingStudy, ServiceRequest, Specimen},
        records::AuditEvent,
        registration::{Document, Patient, RelatedPerson},
        scheduling::Appointment,
        stock::{StockMovement, StockPosting},
    },
};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    practice::practice,
    support::{copy, demo, get, ids, somebody_with_every_role},
};

/// Three days on which nothing else happened, the last one first.
const DAYS: [&str; 3] = ["2019-03-03", "2019-03-02", "2019-03-01"];

/// Writes three things down and expects a search to have them from the first to the last. The one in the middle is
/// written down first, so that neither the order they were written in nor the other way round will do.
async fn in_order(demo: &Demo, kind: &str, write: impl AsyncFn(usize) -> Uuid) -> [String; 3] {
    let mut expected = [const { String::new() }; 3];
    for place in [1, 0, 2] {
        expected[place] = write(place).await.to_string();
    }
    let person = demo.signed_in(somebody_with_every_role(demo));
    let mut found = ids(&get(&person, &format!("/fhir/{kind}?_count=100")).await);
    found.retain(|id| expected.contains(id));
    assert_eq!(found, expected, "{kind}");
    expected
}

/// Writes down one more like the first that the practice has.
async fn another<T: Serialize + Table>(demo: &Demo, changes: Value) -> Uuid {
    let known: T = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let row = serde_json::to_value(copy(demo, &known, changes).await).unwrap();
    serde_json::from_value(row["id"].clone()).unwrap()
}

/// Expects the last of what happened on three days to come first. Where there is a parameter for the day, each is
/// found by its own.
async fn newest_first<T: Serialize + Table>(
    demo: &Demo,
    kind: &str,
    (column, parameter): (&str, Option<&str>),
    besides: impl Fn(usize) -> Value,
) {
    let expected = in_order(demo, kind, async |place| {
        let mut changes = besides(place);
        changes[column] = json!(format!("{}T09:00:00.000Z", DAYS[place]));
        another::<T>(demo, changes).await
    });
    let expected = expected.await;
    let Some(parameter) = parameter else { return };
    let person = demo.signed_in(somebody_with_every_role(demo));
    for (day, id) in DAYS.iter().zip(expected) {
        let page = get(&person, &format!("/fhir/{kind}?{parameter}={day}")).await;
        assert_eq!(ids(&page), [id], "{kind} of {day}");
    }
}

/// Many read no more than the first page. What was written down last must not be taken for what happened last,
/// and in the demo practice it often is the same.
#[tokio::test]
async fn the_newest_comes_first_and_is_found_by_its_day() {
    let demo = practice().await;
    let demo = &demo;
    let alike = |_| json!({});
    let recorded = ("recordedAt", None);
    newest_first::<AllergyIntolerance>(demo, "AllergyIntolerance", recorded, alike).await;
    newest_first::<Condition>(demo, "Condition", recorded, alike).await;
    let created = ("createdAt", None);
    newest_first::<CarePlan>(demo, "CarePlan", created, alike).await;
    newest_first::<CareTeam>(demo, "CareTeam", created, alike).await;
    newest_first::<Device>(demo, "Device", created, alike).await;
    let billed = ("createdAt", Some("created"));
    newest_first::<Claim>(demo, "Claim", billed, alike).await;
    // Which day a report is found by has a test of its own.
    newest_first::<DiagnosticReport>(demo, "DiagnosticReport", ("issuedAt", None), alike).await;
    let received = ("receivedAt", Some("date"));
    newest_first::<Document>(demo, "DocumentReference", received, alike).await;
    let still_here = |_| json!({ "endedAt": null, "appointmentId": null });
    newest_first::<Encounter>(demo, "Encounter", ("startedAt", Some("date")), still_here).await;
    let study = |place| {
        let uid = format!("2.25.9{place}");
        json!({ "studyInstanceUid": uid, "accessionNumber": null })
    };
    newest_first::<ImagingStudy>(demo, "ImagingStudy", ("startedAt", Some("date")), study).await;
    let given = ("administeredAt", Some("date"));
    newest_first::<Immunization>(demo, "Immunization", given, alike).await;
    newest_first::<MedicationRequest>(demo, "MedicationRequest", ("writtenAt", None), alike).await;
    let reported = ("reportedAt", None);
    newest_first::<MedicationStatement>(demo, "MedicationStatement", reported, alike).await;
    let effective = ("effectiveAt", Some("date"));
    newest_first::<Observation>(demo, "Observation", effective, alike).await;
    let performed = ("performedStart", Some("date"));
    newest_first::<Procedure>(demo, "Procedure", performed, alike).await;
    let answered = ("effectiveAt", None);
    newest_first::<FormSubmission>(demo, "QuestionnaireResponse", answered, alike).await;
    let requested = ("requestedAt", Some("authored"));
    newest_first::<ServiceRequest>(demo, "ServiceRequest", requested, alike).await;
    let sample = |_| json!({ "accessionNumber": null });
    newest_first::<Specimen>(demo, "Specimen", ("collectedAt", None), sample).await;

    let handed = Filter::default()
        .is("kind", "DISPENSE")
        .is_set("patientId", true);
    let handed: StockPosting = demo.rows(&handed).await.unwrap().remove(0);
    let line = Filter::default().is("postingId", handed.id);
    let line: StockMovement = demo.rows(&line).await.unwrap().remove(0);
    let dispense = async |place: usize| {
        let posting = copy(demo, &handed, json!({ "occurredOn": DAYS[place] })).await;
        let changes = json!({ "postingId": posting.id, "lotSeq": 1000 + place });
        copy(demo, &line, changes).await;
        posting.id
    };
    in_order(demo, "MedicationDispense", dispense).await;
}

/// Every request adds to the trail, so what it began with is soon on no first page any more.
#[tokio::test]
async fn the_last_entry_of_the_trail_comes_first() {
    let demo = demo().await;
    let entry = |place| json!({ "seq": 1_000_000 + place, "hash": format!("DEMO-HASH-{place}") });
    let recorded = ("occurredAt", Some("recorded"));
    newest_first::<AuditEvent>(&demo, "Provenance", recorded, entry).await;
}

/// What is due or booked next, and somebody by their name.
#[tokio::test]
async fn what_somebody_looks_for_first_comes_first() {
    let demo = practice().await;
    let due = async |place: usize| {
        let at = format!("{}T09:00:00.000Z", DAYS[2 - place]);
        another::<Task>(&demo, json!({ "dueAt": at, "sourceEventId": null })).await
    };
    in_order(&demo, "Task", due).await;
    let booked = async |place: usize| {
        let [start, end] = ["09:00", "09:20"].map(|at| format!("{}T{at}:00.000Z", DAYS[2 - place]));
        another::<Appointment>(&demo, json!({ "start": start, "end": end })).await
    };
    in_order(&demo, "Appointment", booked).await;
    let called = async |place: usize| {
        let name = ["Exampla", "Newcomer", "Testfall"][place];
        another::<RelatedPerson>(&demo, json!({ "familyName": name })).await
    };
    in_order(&demo, "RelatedPerson", called).await;
    let called = async |place: usize| {
        let family = ["Newcomer", "Newcomer", "Testfall"][place];
        let given = ["Exampla", "Testina", "Exampla"][place];
        let number = format!("DEMO-{place}");
        let changes = json!({ "mrn": number, "familyName": family, "givenName": given });
        another::<Patient>(&demo, changes).await
    };
    in_order(&demo, "Patient", called).await;
}
