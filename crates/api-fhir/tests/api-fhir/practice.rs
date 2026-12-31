//! The demo practice with something in every table that a resource is made of.
//!
//! The tests in `every_resource.rs` ask for each kind of resource and each of its parameters. They can only
//! tell a parameter that narrows a search from one that does not when there are rows that differ in what it
//! looks at, so there are at least two of everything here.

use openrunic_api_core::testing::Demo;
use openrunic_database::{
    Filter,
    tables::{
        Table,
        care::{CarePlan, CareTeam, CareTeamParticipant, Device, Goal},
        clinical::{Observation, Procedure},
        financial::Claim,
        forms::FormDefinition,
        orders::ImagingStudy,
        registration::{Document, Patient},
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{copy, demo};

/// The practice, in which the clinician looks after everybody.
pub async fn practice() -> Demo {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician").user;
    let patients: Vec<Patient> = demo.rows(&Filter::default()).await.unwrap();
    for patient in &patients {
        let team = json!({ "patientId": patient.id, "status": "ACTIVE", "name": "Everybody" });
        let team: CareTeam = demo.insert(&team).await.unwrap();
        let member = json!({
            "careTeamId": team.id,
            "patientId": patient.id,
            "memberType": "USER",
            "memberUserId": clinician,
            "roleCode": "17561000",
            "roleSystem": "http://snomed.info/sct",
        });
        demo.insert::<CareTeamParticipant>(&member).await.unwrap();
    }
    let [first, second] = [patients[0].id, patients[1].id];
    care(&demo, first, second).await;
    findings(&demo, first, second).await;
    states(&demo).await;
    forms(&demo).await;
    demo
}

/// One row for the first patient and one for the second, which differ in everything that is given.
async fn both<T: Table>(demo: &Demo, first: Value, second: Value) {
    for row in [first, second] {
        demo.insert::<T>(&row).await.unwrap();
    }
}

async fn care(demo: &Demo, first: Uuid, second: Uuid) {
    let ended = json!({ "patientId": first, "status": "INACTIVE", "name": "Those before" });
    demo.insert::<CareTeam>(&ended).await.unwrap();
    both::<CarePlan>(
        demo,
        json!({ "patientId": first, "status": "ACTIVE", "intent": "PLAN", "narrative": "Walk more" }),
        json!({ "patientId": second, "status": "COMPLETED", "intent": "PLAN", "narrative": "Rest" }),
    )
    .await;
    both::<Goal>(
        demo,
        json!({
            "patientId": first,
            "lifecycleStatus": "ACTIVE",
            "description": "Walk to the shop",
            "dueDate": "2026-11-30",
        }),
        json!({
            "patientId": second,
            "lifecycleStatus": "COMPLETED",
            "description": "Sleep through the night",
            "dueDate": "2026-12-24",
        }),
    )
    .await;
    both::<Device>(
        demo,
        json!({
            "patientId": first,
            "status": "ACTIVE",
            "typeText": "Demonstration pacemaker",
            "deviceIdentifier": "00000000000017",
        }),
        json!({
            "patientId": second,
            "status": "INACTIVE",
            "typeText": "Demonstration lens",
            "deviceIdentifier": "00000000000024",
        }),
    )
    .await;
}

async fn findings(demo: &Demo, first: Uuid, second: Uuid) {
    both::<Procedure>(
        demo,
        json!({
            "patientId": first,
            "code": "DEMO-1",
            "codeSystem": "http://example.org/procedures",
            "display": "Demonstration dressing",
            "status": "COMPLETED",
            "performedStart": "2026-08-10T09:00:00.000Z",
            "recordedAt": "2026-08-10T09:30:00.000Z",
        }),
        json!({
            "patientId": second,
            "code": "DEMO-2",
            "codeSystem": "http://example.org/procedures",
            "display": "Demonstration cast",
            "status": "NOT_DONE",
            "performedStart": "2026-08-11T09:00:00.000Z",
            "recordedAt": "2026-08-11T09:30:00.000Z",
        }),
    )
    .await;
    both::<ImagingStudy>(
        demo,
        json!({
            "patientId": first,
            "studyInstanceUid": "2.25.1",
            "accessionNumber": "DEMO-IMG-1",
            "modalities": ["CT"],
            "status": "AVAILABLE",
            "startedAt": "2026-08-10T10:00:00.000Z",
        }),
        json!({
            "patientId": second,
            "studyInstanceUid": "2.25.2",
            "accessionNumber": "DEMO-IMG-2",
            "modalities": ["MR"],
            "status": "REGISTERED",
            "startedAt": "2026-08-11T10:00:00.000Z",
        }),
    )
    .await;
}

/// One more of what the practice has already, because all of those are alike in what they are searched by.
async fn states(demo: &Demo) {
    let measured = demo.rows::<Observation>(&Filter::default()).await.unwrap();
    copy(demo, &measured[0], json!({ "status": "PRELIMINARY" })).await;
    let billed = demo.rows::<Claim>(&Filter::default()).await.unwrap();
    copy(demo, &billed[0], json!({ "status": "VOID" })).await;
    let filed = demo.rows::<Document>(&Filter::default()).await.unwrap();
    copy(demo, &filed[0], json!({ "category": "demonstration" })).await;
}

/// A second form that is published, and one that nobody has published yet.
async fn forms(demo: &Demo) {
    let published = Filter::default().is("status", "PUBLISHED");
    let form = demo.rows::<FormDefinition>(&published).await.unwrap();
    for (key, status) in [("demo-second", "PUBLISHED"), ("demo-draft", "DRAFT")] {
        let changes = json!({ "key": key, "title": key, "status": status });
        copy(demo, &form[0], changes).await;
    }
}
