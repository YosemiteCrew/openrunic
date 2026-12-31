//! What happens to rows that are written: what the database gets, what comes back, what the audit trail
//! says about it, and what is undone.

use std::{slice, sync::Arc, time::Duration};

use axum::extract::Path;
use openrunic_api_core::{
    AnyJson, Caller, Held, Id, Json, Method, Outside, Page, Paging, Principal, Problem, Query,
    Route, Shared, signed_in,
    testing::{Answered, Demo},
};
use openrunic_database::{
    Filter, Order, Practice,
    tables::{
        care::{CarePlan, CareTeam},
        clinical::{ClinicalNote, Encounter, NoteAddendum},
        financial::{ChargeItem, Claim, ClaimLine},
        forms::FormDefinition,
        inbox::Task,
        orders::{DiagnosticReport, ResultObservation, ServiceRequest},
        registration::{Document, Patient, PatientIdentifier, Payer, RelatedPerson},
        scheduling::Appointment,
    },
};
use serde_json::{Value, json};
use tokio::sync::Notify;
use uuid::Uuid;

use crate::tables::{
    Somewhere, actions, all, newcomer, noted, one, over, patient, rows, told, trail_since, with,
};

/// Something in the post of the practice that nobody has looked at yet, so it is in no chart.
fn fax(title: &str) -> Value {
    json!({
        "category": "FAX",
        "title": title,
        "storageKey": "faxes/1",
        "contentType": "application/pdf",
        "sha256": "0".repeat(64),
        "byteSize": 0,
    })
}

/// Somebody whom everybody at the first site may look after.
async fn known(demo: &Demo, there: &Somewhere) -> Uuid {
    let practice = demo.open().await.unwrap();
    let patient = newcomer(&practice).await;
    practice
        .insert::<Encounter>(&there.visit(patient))
        .await
        .unwrap();
    practice.commit().await.unwrap();
    patient
}

#[tokio::test]
async fn a_new_row_comes_back_the_way_the_database_has_it() {
    let demo = Demo::new(over::<CareTeam>()).await.unwrap();
    let patient = known(&demo, &Somewhere::of(&demo).await).await;
    let before = demo.trail().await.unwrap().len();
    let clinician = demo.signed_in_as("clinician");
    let new = json!({ "patientId": patient, "name": "Diabetes", "status": null });
    let team = clinician
        .post(&all::<CareTeam>(), &new)
        .await
        .json::<CareTeam>()
        .unwrap();
    assert_eq!(
        (team.patient_id, team.name.as_deref()),
        (patient, Some("Diabetes"))
    );
    // What was left out, and what was given as nothing, has what the table has for it.
    assert_eq!(serde_json::to_value(team.status).unwrap(), "ACTIVE");
    let stored = demo.rows::<CareTeam>(&Filter::default()).await.unwrap();
    assert_eq!(stored, slice::from_ref(&team));

    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["careTeam.created"]);
    let entry = &entries[0];
    assert_eq!(
        (entry.target_type.as_str(), &entry.target_id),
        ("CareTeam", &Some(team.id.to_string()))
    );
    assert_eq!(
        (entry.patient_id, entry.outcome.as_str()),
        (Some(patient), "success")
    );
    // Those that every table fills in by itself say nothing about what was done.
    let mut columns: Vec<String> = Vec::new();
    for (name, _) in serde_json::to_value(&team).unwrap().as_object().unwrap() {
        if !["id", "tenantId", "createdAt", "updatedAt"].contains(&name.as_str()) {
            columns.push(name.clone());
        }
    }
    assert_eq!(noted(entry, "fields"), &json!(columns));
}

async fn without_a_name(caller: &mut Caller, Id(id): Id) -> Result<Json<Value>, Problem> {
    let team = caller.hold::<CareTeam>(id).await?.emptying("name");
    told(
        caller
            .update(team, &json!({ "status": "INACTIVE" }))
            .await?,
    )
}

#[tokio::test]
async fn a_change_touches_what_it_mentions_and_nothing_else() {
    let mut routes = over::<CareTeam>();
    let path = "/CareTeam/{id}/without-a-name";
    routes.push(Route::unlisted(
        Method::POST,
        path,
        signed_in(without_a_name),
    ));
    let demo = Demo::new(routes).await.unwrap();
    let patient = known(&demo, &Somewhere::of(&demo).await).await;
    let team = json!({ "patientId": patient, "name": "Diabetes" });
    let team = demo.insert::<CareTeam>(&team).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let before = demo.trail().await.unwrap().len();

    let change = json!({ "status": "SUSPENDED", "name": null });
    let changed = clinician.patch(&one::<CareTeam>(team.id), &change).await;
    let changed: CareTeam = changed.json().unwrap();
    let expected = CareTeam {
        status: changed.status,
        updated_at: changed.updated_at,
        ..team.clone()
    };
    assert_eq!(changed, expected);
    assert_eq!(serde_json::to_value(changed.status).unwrap(), "SUSPENDED");
    assert!(changed.updated_at > team.updated_at);
    let path = path.replace("{id}", &team.id.to_string());
    let nameless = clinician.post(&path, &()).await.json::<CareTeam>().unwrap();
    assert_eq!(nameless.name, None);
    assert_eq!(
        demo.rows::<CareTeam>(&Filter::default()).await.unwrap(),
        [nameless]
    );

    let entries = trail_since(&demo, before).await;
    let told: Vec<_> = entries
        .iter()
        .filter(|entry| entry.action == "careTeam.updated")
        .collect();
    assert_eq!(noted(told[0], "fields"), &json!(["status"]));
    assert_eq!(noted(told[1], "fields"), &json!(["status", "name"]));
}

#[tokio::test]
async fn whoever_is_close_to_a_patient_may_do_nothing_for_them_until_somebody_says_so() {
    let demo = Demo::new(over::<RelatedPerson>()).await.unwrap();
    let patient = known(&demo, &Somewhere::of(&demo).await).await;
    let clinician = demo.signed_in_as("clinician");
    let mother = json!({
        "patientId": patient,
        "relationshipCode": "MTH",
        "givenName": "Motherina",
        "familyName": "Newcomer",
    });
    let mother = clinician.post(&all::<RelatedPerson>(), &mother).await;
    let mother: RelatedPerson = mother.json().unwrap();
    let may = |person: &RelatedPerson| {
        [
            person.is_guardian,
            person.is_emergency_contact,
            person.is_portal_proxy,
        ]
    };
    assert_eq!(may(&mother), [false; 3]);
    assert_eq!((mother.active, mother.country.as_str()), (true, "US"));
    assert_eq!(
        (&mother.relationship_text, &mother.phone, &mother.email),
        (&None, &None, &None)
    );

    let path = one::<RelatedPerson>(mother.id);
    let change = json!({ "isGuardian": true, "isPortalProxy": true });
    let guardian = clinician
        .patch(&path, &change)
        .await
        .json::<RelatedPerson>()
        .unwrap();
    assert_eq!(may(&guardian), [true, false, true]);
    // That somebody may not is something that was said, and not something that was left out.
    let change = json!({ "isGuardian": false });
    let no_longer = clinician
        .patch(&path, &change)
        .await
        .json::<RelatedPerson>()
        .unwrap();
    assert_eq!(may(&no_longer), [false, false, true]);
    let same = RelatedPerson {
        is_portal_proxy: false,
        updated_at: mother.updated_at,
        ..no_longer
    };
    assert_eq!(same, mother);
}

#[tokio::test]
async fn an_entry_says_from_where_to_where_something_moved() {
    let demo = Demo::new(over::<Appointment>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let patient = known(&demo, &there).await;
    let clinician = demo.signed_in_as("clinician");
    let before = demo.trail().await.unwrap().len();
    let booking = there.booking(Some(patient));
    let booked = clinician.post(&all::<Appointment>(), &booking).await;
    let booked: Appointment = booked.json().unwrap();
    let path = one::<Appointment>(booked.id);
    for change in [
        json!({ "status": "ARRIVED" }),
        json!({ "status": "ARRIVED", "room": "2" }),
    ] {
        assert_eq!(clinician.patch(&path, &change).await.status, 200);
    }
    let entries = trail_since(&demo, before).await;
    let changes: Vec<_> = entries
        .iter()
        .filter(|entry| entry.target_type == "Appointment")
        .collect();
    assert!(
        changes
            .iter()
            .all(|entry| entry.facility_id == Some(there.here))
    );
    let created = changes[0];
    assert_eq!(
        (created.action.as_str(), noted(created, "status")),
        ("appointment.created", &json!("BOOKED"))
    );
    assert_eq!(noted(created, "start"), &booking["start"]);
    assert_eq!(
        (
            noted(changes[1], "statusFrom"),
            noted(changes[1], "statusTo")
        ),
        (&json!("BOOKED"), &json!("ARRIVED")),
    );
    // It stayed where it was the second time, although the change mentioned it.
    assert_eq!(noted(changes[2], "statusTo"), &Value::Null);
    assert_eq!(noted(changes[2], "fields"), &json!(["status", "room"]));
}

/// Keeps what a colleague has changed, once a request has begun that has to wait for it.
async fn keep_when(begun: &Notify, colleague: Practice) {
    begun.notified().await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    colleague.commit().await.unwrap();
}

/// Makes a document one byte longer, and thinks about it in between.
async fn grow(caller: &mut Caller, Id(id): Id) -> Result<Json<Value>, Problem> {
    let document = caller.hold::<Document>(id).await?;
    let longer = document.byte_size + 1;
    tokio::time::sleep(Duration::from_millis(20)).await;
    told(
        caller
            .update(document, &json!({ "byteSize": longer }))
            .await?,
    )
}

/// The same for everything with this title.
async fn grow_all(caller: &mut Caller, begun: Shared<Notify>) -> Result<Json<Value>, Problem> {
    begun.notify_one();
    let growing = Filter::default().is("title", "Growing");
    let mut longer = Vec::new();
    for document in caller.hold_all::<Document>(&growing).await? {
        let size = document.byte_size + 1;
        longer.push(
            caller
                .update(document, &json!({ "byteSize": size }))
                .await?
                .id,
        );
    }
    told(longer)
}

#[tokio::test]
async fn a_row_that_is_held_is_changed_by_one_after_the_other() {
    let one_by_one = "/grow/{id}";
    let begun = Arc::new(Notify::new());
    let demo = Demo::new(vec![
        Route::unlisted(Method::POST, one_by_one, signed_in(grow)),
        Route::unlisted(Method::POST, "/grow", signed_in(grow_all)).with(Arc::clone(&begun)),
    ])
    .await
    .unwrap();
    let practice = demo.open().await.unwrap();
    let mut documents = Vec::new();
    for title in ["Growing", "Growing", "Growing", "Growing up"] {
        documents.push(practice.insert::<Document>(&fax(title)).await.unwrap().id);
    }
    practice.commit().await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let sizes = async || {
        let faxes = Filter::default().is("category", "FAX");
        let documents = demo.rows::<Document>(&faxes).await.unwrap();
        documents
            .iter()
            .map(|document| document.byte_size)
            .collect::<Vec<_>>()
    };

    let path = one_by_one.replace("{id}", &documents[0].to_string());
    let grow = || clinician.post(&path, &());
    let answers = tokio::join!(grow(), grow(), grow(), grow());
    let answers = [answers.0, answers.1, answers.2, answers.3];
    assert!(
        answers.iter().all(|answer| answer.status == 200),
        "{answers:?}"
    );
    assert_eq!(sizes().await, [4, 0, 0, 0]);

    let grow_all = || clinician.post("/grow", &());
    let answers = tokio::join!(grow_all(), grow_all(), grow_all());
    for answer in [answers.0, answers.1, answers.2] {
        assert_eq!(
            answer.json::<Vec<Uuid>>().unwrap(),
            documents[..3],
            "{answer}"
        );
    }
    assert_eq!(sizes().await, [7, 3, 3, 0]);

    // Somebody files one of them while it is waited for. It is no longer one of those that were meant.
    let practice = demo.open().await.unwrap();
    let this = Filter::default().is("id", documents[1]);
    let filed = json!({ "title": "Filed" });
    practice.update::<Document>(&this, &filed).await.unwrap();
    begun.notified().await;
    let (answer, ()) = tokio::join!(grow_all(), keep_when(&begun, practice));
    assert_eq!(
        answer.json::<Vec<Uuid>>().unwrap(),
        [documents[0], documents[2]]
    );
    assert_eq!(sizes().await, [8, 3, 4, 0]);
}

/// Renames every care team that is called like this.
async fn rename_all(caller: &mut Caller, begun: Shared<Notify>) -> Result<Json<Value>, Problem> {
    begun.notify_one();
    let moving = Filter::default().is("name", "Moving");
    for team in caller.hold_all::<CareTeam>(&moving).await? {
        caller.update(team, &json!({ "name": "Moved" })).await?;
    }
    told("done")
}

#[tokio::test]
async fn a_row_that_is_put_into_another_chart_while_it_is_waited_for_is_out_of_reach() {
    let begun = Arc::new(Notify::new());
    let route = Route::unlisted(Method::POST, "/rename", signed_in(rename_all));
    let demo = Demo::new(vec![route.with(Arc::clone(&begun))])
        .await
        .unwrap();
    let patient = known(&demo, &Somewhere::of(&demo).await).await;
    let team = json!({ "patientId": patient, "name": "Moving" });
    let team = demo.insert::<CareTeam>(&team).await.unwrap().id;
    let clinician = demo.signed_in_as("clinician");

    let practice = demo.open().await.unwrap();
    let stranger = newcomer(&practice).await;
    let this = Filter::default().is("id", team);
    let into = json!({ "patientId": stranger });
    practice.update::<CareTeam>(&this, &into).await.unwrap();
    let put = keep_when(&begun, practice);
    let (answer, ()) = tokio::join!(clinician.post("/rename", &()), put);
    assert_eq!(answer.status, 404, "{answer}");
    let team = demo.rows::<CareTeam>(&this).await.unwrap().pop().unwrap();
    assert_eq!(
        (team.name.as_deref(), team.patient_id),
        (Some("Moving"), stranger)
    );
}

/// Holds what is moving, and only says how much that is.
async fn look_at_all(caller: &mut Caller, begun: Shared<Notify>) -> Result<Json<Value>, Problem> {
    begun.notify_one();
    let teams = Filter::default().is("name", "Moving");
    let bookings = Filter::default().is("reasonText", "Moving");
    let teams = caller.hold_all::<CareTeam>(&teams).await?.len();
    let bookings = caller.hold_all::<Appointment>(&bookings).await?.len();
    told((teams, bookings))
}

#[tokio::test]
async fn what_is_moved_out_of_reach_while_it_is_waited_for_is_not_handed_out() {
    let begun = Arc::new(Notify::new());
    let route = Route::unlisted(Method::POST, "/look", signed_in(look_at_all));
    let demo = Demo::new(vec![route.with(Arc::clone(&begun))])
        .await
        .unwrap();
    let there = Somewhere::of(&demo).await;
    let patient = known(&demo, &there).await;
    let booking = with(
        there.booking(Some(patient)),
        json!({ "reasonText": "Moving" }),
    );
    let booking = demo.insert::<Appointment>(&booking).await.unwrap().id;
    let team = json!({ "patientId": patient, "name": "Moving" });
    let team = demo.insert::<CareTeam>(&team).await.unwrap().id;
    let clinician = demo.signed_in(Principal {
        facilities: vec![there.here],
        ..demo.principal("clinician")
    });
    let look = async || clinician.post("/look", &()).await;
    assert_eq!(look().await.json::<Value>().unwrap(), json!([1, 1]));
    begun.notified().await;

    // At another site it is none of theirs any more.
    let practice = demo.open().await.unwrap();
    let (this, away) = (
        Filter::default().is("id", booking),
        json!({ "facilityId": there.elsewhere }),
    );
    practice.update::<Appointment>(&this, &away).await.unwrap();
    let (answer, ()) = tokio::join!(look(), keep_when(&begun, practice));
    assert_eq!(answer.json::<Value>().unwrap(), json!([1, 0]), "{answer}");

    // In the chart of a stranger it is not said that there is one.
    let practice = demo.open().await.unwrap();
    let (this, stranger) = (
        Filter::default().is("id", team),
        json!({ "patientId": newcomer(&practice).await }),
    );
    practice.update::<CareTeam>(&this, &stranger).await.unwrap();
    let (answer, ()) = tokio::join!(look(), keep_when(&begun, practice));
    assert_eq!(answer.status, 404, "{answer}");
}

/// Adds a care team, and then finds that it should not have.
async fn regret(caller: &mut Caller, AnyJson(row): AnyJson) -> Result<Json<Value>, Problem> {
    caller.insert::<CareTeam>(&row).await?;
    Err(Problem::conflict("Not today."))
}

/// Does not care whether anything it does works.
async fn careless(caller: &mut Caller, AnyJson(row): AnyJson) -> Result<Json<Value>, Problem> {
    let _ = caller.insert::<CareTeam>(&row).await;
    let _ = caller.insert::<Patient>(&patient("OR-100482")).await;
    let _ = caller.insert::<CareTeam>(&row).await;
    told("done")
}

#[tokio::test]
async fn a_request_does_everything_or_nothing() {
    let demo = Demo::new(vec![
        Route::unlisted(Method::POST, "/regret", signed_in(regret)),
        Route::unlisted(Method::POST, "/careless", signed_in(careless)),
    ])
    .await
    .unwrap();
    let patient = known(&demo, &Somewhere::of(&demo).await).await;
    let clinician = demo.signed_in_as("clinician");
    let before = demo.trail().await.unwrap().len();
    let team = json!({ "patientId": patient });
    let regretted = clinician.post("/regret", &team).await;
    assert_eq!(
        (regretted.status, &*regretted.problem().unwrap().detail),
        (409, "Not today.")
    );
    // Whoever ignores that something failed is not told that it worked.
    assert_eq!(clinician.post("/careless", &team).await.status, 500);
    assert_eq!(demo.rows::<CareTeam>(&Filter::default()).await.unwrap(), []);
    assert_eq!(trail_since(&demo, before).await, []);
}

#[tokio::test]
async fn a_second_one_like_it_is_a_conflict() {
    let mut routes = over::<Patient>();
    routes.extend(over::<Payer>());
    let demo = Demo::new(routes).await.unwrap();
    let admin = demo.signed_in_as("admin");
    let mrn = "A patient with MRN OR-100483 already exists.";
    let taken = admin.post(&all::<Patient>(), &patient("OR-100483")).await;
    assert_eq!(
        (taken.status, &*taken.problem().unwrap().detail),
        (409, mrn)
    );
    let other = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let taken = admin
        .patch(&one::<Patient>(other), &json!({ "mrn": "OR-100483" }))
        .await;
    assert_eq!(
        (taken.status, &*taken.problem().unwrap().detail),
        (409, mrn)
    );

    // Not every table has a sentence of its own.
    let payer = json!({ "name": "Testland Mutual" });
    assert_eq!(admin.post(&all::<Payer>(), &payer).await.status, 200);
    let taken = admin.post(&all::<Payer>(), &payer).await;
    let problem = taken.problem().unwrap();
    assert_eq!(
        (problem.status, &*problem.detail),
        (409, "There is one like it already.")
    );
    assert_eq!(problem.title, "Conflict");
}

/// The sentence names what there is one of already, also where the change does not mention all of it.
#[tokio::test]
async fn a_change_that_makes_a_second_one_is_told_which_one_that_is() {
    let demo = Demo::new(over::<FormDefinition>()).await.unwrap();
    let form = |key: &str| {
        json!({
            "key": key, "version": 3, "title": "Intake", "bindTo": "PATIENT", "definition": {},
        })
    };
    let admin = demo.signed_in_as("admin");
    let path = all::<FormDefinition>();
    assert_eq!(admin.post(&path, &form("intake")).await.status, 200);
    let other: FormDefinition = admin.post(&path, &form("consent")).await.json().unwrap();
    let change = json!({ "key": "intake" });
    let taken = admin.patch(&one::<FormDefinition>(other.id), &change).await;
    assert_eq!(
        (taken.status, &*taken.problem().unwrap().detail),
        (409, "Version 3 of the form intake already exists.")
    );
}

/// Nothing is wrong here, and nothing with what was sent.
#[tokio::test]
async fn whoever_waits_too_long_for_a_row_is_told_that_somebody_is_busy_with_it() {
    let demo = Demo::new(over::<CareTeam>()).await.unwrap();
    let patient = known(&demo, &Somewhere::of(&demo).await).await;
    let team = json!({ "patientId": patient, "name": "Diabetes" });
    let team = demo.insert::<CareTeam>(&team).await.unwrap();
    let this = Filter::default().is("id", team.id);
    let colleague = demo.open().await.unwrap();
    colleague.hold::<CareTeam>(&this).await.unwrap();

    let clinician = demo.signed_in_as("clinician");
    let (path, change) = (one::<CareTeam>(team.id), json!({ "name": "Asthma" }));
    let answer = clinician.patch(&path, &change).await;
    let told = "Somebody is busy with this already. Look at it again in a minute.";
    assert_eq!(
        (answer.status, &*answer.problem().unwrap().detail),
        (409, told)
    );
    let reason = "due to lock timeout (55P03)";
    assert!(
        demo.log().iter().any(|line| line.ends_with(reason)),
        "{:?}",
        demo.log()
    );
    assert_eq!(demo.rows::<CareTeam>(&this).await.unwrap(), [team]);
    // A program that speaks FHIR knows by the code that it can try again.
    let waiting = demo.open().await.unwrap();
    let refused = waiting.hold::<CareTeam>(&this).await.unwrap_err();
    let outcome = Problem::from(refused).operation_outcome("1");
    assert_eq!(outcome["issue"][0]["code"], "lock-error");
}

fn complaints(answer: &Answered) -> Vec<(String, String)> {
    let issues = answer.problem().unwrap().errors.into_iter();
    issues.map(|issue| (issue.path, issue.message)).collect()
}

#[tokio::test]
async fn what_points_at_nothing_is_named() {
    let demo = Demo::new(over::<Appointment>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let admin = demo.signed_in_as("admin");
    let nowhere = json!({ "facilityId": Uuid::now_v7(), "providerId": Uuid::now_v7() });
    let nobody = json!({ "providerId": Uuid::now_v7() });
    let missing = |column: &str| (column.to_owned(), "there is no such record".to_owned());
    let detail = "The request refers to something that is not there.";

    let refused = admin
        .post(&all::<Appointment>(), &with(there.booking(None), nowhere))
        .await;
    assert_eq!(
        (refused.status, &*refused.problem().unwrap().detail),
        (422, detail)
    );
    let mut both = complaints(&refused);
    both.sort();
    assert_eq!(both, [missing("facilityId"), missing("providerId")]);

    let booking = demo
        .insert::<Appointment>(&there.booking(None))
        .await
        .unwrap();
    let refused = admin.patch(&one::<Appointment>(booking.id), &nobody).await;
    assert_eq!(
        (refused.status, complaints(&refused)),
        (422, vec![missing("providerId")])
    );
    let this = Filter::default().is("id", booking.id);
    assert_eq!(demo.rows::<Appointment>(&this).await.unwrap(), [booking]);
}

/// A note about one patient and the visit of another would be two charts that disagree.
#[tokio::test]
async fn what_points_into_the_chart_of_somebody_else_is_named_as_if_it_was_not_there() {
    let routes = [
        over::<ClinicalNote>(),
        over::<Encounter>(),
        over::<Task>(),
        over::<Document>(),
    ];
    let demo = Demo::new(routes.into_iter().flatten().collect())
        .await
        .unwrap();
    let there = Somewhere::of(&demo).await;
    let (patient, other) = (known(&demo, &there).await, known(&demo, &there).await);
    let of = |patient: Uuid| Filter::default().is("patientId", patient);
    let visit = async |patient| demo.rows::<Encounter>(&of(patient)).await.unwrap()[0].id;
    let (visit, theirs) = (visit(patient).await, visit(other).await);
    let clinician = demo.signed_in_as("clinician");
    let is_refused = |answer: Answered| {
        let detail = "The request refers to something that is not there.";
        assert_eq!(answer.status, 422, "{answer}");
        assert_eq!(answer.problem().unwrap().detail, detail);
        let issue = ("encounterId", "there is no such record");
        let issue = (issue.0.to_owned(), issue.1.to_owned());
        assert_eq!(complaints(&answer), [issue]);
    };

    let before = demo.trail().await.unwrap().len();
    let notes = all::<ClinicalNote>();
    let note = json!({ "patientId": patient, "authorId": there.me, "title": "Progress" });
    let new = with(note.clone(), json!({ "encounterId": theirs }));
    is_refused(clinician.post(&notes, &new).await);
    assert_eq!(demo.rows::<ClinicalNote>(&of(patient)).await.unwrap(), []);

    let new = with(note, json!({ "encounterId": visit }));
    let note: ClinicalNote = clinician.post(&notes, &new).await.json().unwrap();
    let address = one::<ClinicalNote>(note.id);
    let change = json!({ "title": "Another", "encounterId": theirs });
    is_refused(clinician.patch(&address, &change).await);
    let kept = demo.rows::<ClinicalNote>(&of(patient)).await.unwrap();
    assert_eq!(kept, [note]);
    let entries = trail_since(&demo, before).await;
    let about_notes = |action: &&str| action.starts_with("note.");
    let written: Vec<_> = actions(&entries).into_iter().filter(about_notes).collect();
    assert_eq!(written, ["note.created"]);

    // What counts is the chart that it is in afterwards.
    let moved = json!({ "patientId": other, "encounterId": theirs });
    let moved = clinician.patch(&address, &moved).await;
    assert_eq!(moved.status, 200, "{moved}");

    // A time that nobody has taken yet is in no chart, and neither is a task that names no patient.
    let free: Appointment = demo.insert(&there.booking(None)).await.unwrap();
    let seen = with(there.visit(patient), json!({ "appointmentId": free.id }));
    let seen = clinician.post(&all::<Encounter>(), &seen).await;
    assert_eq!(seen.status, 200, "{seen}");
    let task = json!({
        "title": "Look at this",
        "assigneeType": "TEAM",
        "assigneeTeamKey": "laboratory",
        "encounterId": theirs,
    });
    let task = clinician.post(&all::<Task>(), &task).await;
    assert_eq!(task.status, 200, "{task}");

    // The newer version of a letter can have come to somebody else, which is why it was sent again.
    let letter = async |patient: Uuid, digit: &str| {
        let letter = json!({ "patientId": patient, "sha256": digit.repeat(64) });
        demo.insert::<Document>(&with(fax("Letter"), letter)).await
    };
    let (old, new) = (letter(patient, "1").await, letter(other, "2").await);
    let newer = json!({ "supersededById": new.unwrap().id });
    let address = one::<Document>(old.unwrap().id);
    let replaced = clinician.patch(&address, &newer).await;
    assert_eq!(replaced.status, 200, "{replaced}");
}

/// A program sends back what it has read, with the one thing in it that it corrects. If that was refused, nothing
/// about an old row could be corrected in this way.
#[tokio::test]
async fn an_old_row_that_names_the_visit_of_somebody_else_can_be_sent_back_as_it_was_read() {
    let demo = Demo::new(over::<ClinicalNote>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let (patient, other) = (known(&demo, &there).await, known(&demo, &there).await);
    let visit = async |patient: Uuid| {
        let theirs = Filter::default().is("patientId", patient);
        demo.rows::<Encounter>(&theirs).await.unwrap()[0].id
    };
    let theirs = visit(other).await;
    let read = json!({
        "patientId": patient,
        "encounterId": theirs,
        "authorId": there.me,
        "title": "Progress",
    });
    let note: ClinicalNote = demo.insert(&read).await.unwrap();
    let address = one::<ClinicalNote>(note.id);
    let clinician = demo.signed_in_as("clinician");
    let corrected = with(read.clone(), json!({ "title": "Another" }));
    let corrected = clinician.patch(&address, &corrected).await;
    assert_eq!(corrected.status, 200, "{corrected}");
    let corrected: ClinicalNote = corrected.json().unwrap();
    assert_eq!(corrected.title, "Another");
    assert_eq!(corrected.encounter_id, theirs);

    // With another visit it says something new, and so it does in the chart of another patient.
    let third = known(&demo, &there).await;
    for new in [
        json!({ "encounterId": visit(third).await }),
        json!({ "patientId": third }),
    ] {
        let refused = clinician.patch(&address, &with(read.clone(), new)).await;
        assert_eq!(refused.status, 422, "{refused}");
        assert_eq!(complaints(&refused)[0].0, "encounterId");
    }
    let this = Filter::default().is("id", note.id);
    assert_eq!(demo.rows::<ClinicalNote>(&this).await.unwrap(), [corrected]);
}

/// Nothing in the database holds these columns to a colleague, so a row from before can name somebody who is not there.
#[tokio::test]
async fn an_old_row_that_names_nobody_can_be_sent_back_as_it_was_read() {
    let demo = Demo::new(over::<ClinicalNote>()).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let patient = known(&demo, &there).await;
    let visits = Filter::default().is("patientId", patient);
    let visit = demo.rows::<Encounter>(&visits).await.unwrap()[0].id;
    let read = json!({
        "patientId": patient,
        "encounterId": visit,
        "authorId": there.me,
        "title": "Progress",
    });
    let note: ClinicalNote = demo.insert(&read).await.unwrap();
    let nobody = json!({ "cosignerId": Uuid::now_v7() });
    let practice = demo.open().await.unwrap();
    let this = Filter::default().is("id", note.id);
    let old = practice.update_in_chart::<ClinicalNote>(&this, &nobody, None, &[], &["cosignerId"]);
    let old = old.await.unwrap().remove(0);
    practice.commit().await.unwrap();

    let address = one::<ClinicalNote>(note.id);
    let clinician = demo.signed_in_as("clinician");
    let read = with(read, nobody);
    let corrected = with(read.clone(), json!({ "title": "Another" }));
    let corrected = clinician.patch(&address, &corrected).await;
    assert_eq!(corrected.status, 200, "{corrected}");
    let corrected: ClinicalNote = corrected.json().unwrap();
    assert_eq!(corrected.title, "Another");
    assert_eq!(corrected.cosigner_id, old.cosigner_id);

    let other = with(read, json!({ "cosignerId": Uuid::now_v7() }));
    let refused = clinician.patch(&address, &other).await;
    assert_eq!(refused.status, 422, "{refused}");
    assert_eq!(complaints(&refused)[0].0, "cosignerId");
}

/// Records a claim with its line, which does not say itself whose it is.
async fn bill(caller: &mut Caller, AnyJson(mut claim): AnyJson) -> Result<Json<Value>, Problem> {
    let line = claim["line"].take();
    claim.as_object_mut().unwrap().remove("line");
    let claim: Claim = caller.insert(&claim).await?;
    told(caller.insert_parts::<_, ClaimLine>(&claim, [line]).await?)
}

#[tokio::test]
async fn a_part_points_into_no_other_chart_than_the_whole() {
    let route = Route::unlisted(Method::POST, "/bills", signed_in(bill));
    let demo = Demo::new(vec![route]).await.unwrap();
    let claim = async || demo.rows::<Claim>(&Filter::default()).await.unwrap();
    let before = claim().await;
    let claimed = &before[0];
    let mine = Filter::default().is("patientId", claimed.patient_id);
    let theirs = Filter::default().is_none_of("patientId", [claimed.patient_id]);
    let charge = async |of| demo.rows::<ChargeItem>(&of).await.unwrap()[0].id;
    let bill = |charge: Uuid| {
        json!({
            "patientId": claimed.patient_id,
            "encounterId": claimed.encounter_id,
            "coverageId": claimed.coverage_id,
            "payerId": claimed.payer_id,
            "line": {
                "chargeItemId": charge,
                "sequence": 1,
                "code": "DEMO-VISIT-3",
                "chargedCents": 12_500,
                "serviceDateFrom": "2026-08-01",
            },
        })
    };
    let biller = demo.signed_in_as("biller");
    let refused = biller.post("/bills", &bill(charge(theirs).await)).await;
    assert_eq!(refused.status, 422, "{refused}");
    assert_eq!(complaints(&refused)[0].0, "lines.0.chargeItemId");
    assert_eq!(claim().await, before, "the claim is not there either");
    let billed = biller.post("/bills", &bill(charge(mine).await)).await;
    assert_eq!(billed.status, 200, "{billed}");
}

/// Looks for a name in the address, which nobody has checked.
async fn search(
    caller: &mut Caller,
    Path(sought): Path<String>,
) -> Result<Json<Page<Value>>, Problem> {
    let filter = Filter::default().contains("name", &sought);
    let paging = Paging {
        page_size: 25,
        ..Paging::default()
    };
    let found = caller.list::<CareTeam>(&filter, &[], paging).await?;
    Ok(Json(found.map(|team| json!(team.name))))
}

#[tokio::test]
async fn a_value_that_the_database_cannot_have_is_the_mistake_of_whoever_sent_it() {
    let mut routes = over::<CareTeam>();
    routes.extend(over::<CarePlan>());
    routes.extend(over::<Document>());
    routes.push(Route::unlisted(
        Method::GET,
        "/search/{name}",
        signed_in(search),
    ));
    let demo = Demo::new(routes).await.unwrap();
    let patient = known(&demo, &Somewhere::of(&demo).await).await;
    let clinician = demo.signed_in_as("clinician");
    let team = |differs| with(json!({ "patientId": patient }), differs);
    let plan = |narrative| json!({ "patientId": patient, "narrative": narrative });
    let mut answers = Vec::new();
    for (path, row) in [
        (all::<CareTeam>(), team(json!({ "name": "\u{0}" }))),
        (all::<CareTeam>(), team(json!({ "status": "SNOOZED" }))),
        (
            all::<CareTeam>(),
            team(json!({ "periodStart": "0000-01-01T00:00:00.000Z" })),
        ),
        (all::<CarePlan>(), plan("  ")),
        (
            all::<Document>(),
            with(fax("Long"), json!({ "byteSize": 3_000_000_000_u64 })),
        ),
    ] {
        answers.push((row.to_string(), clinician.post(&path, &row).await));
    }
    answers.push(("%00".to_owned(), clinician.get("/search/%00").await));
    for (why, answer) in answers {
        assert_eq!(answer.status, 422, "{why}: {answer}");
        let detail = "The request has a value in it that cannot be stored or searched for.";
        assert_eq!(answer.problem().unwrap().detail, detail, "{why}");
    }

    // A column that nobody has is a mistake in the program, so it is in the log and not in the answer.
    let wrong = clinician
        .post(&all::<CareTeam>(), &team(json!({ "colour": "red" })))
        .await;
    assert_eq!(wrong.status, 500);
    assert!(!wrong.text().contains("colour"), "{wrong}");
    assert!(
        demo.log().iter().any(|line| line.contains("colour")),
        "{:?}",
        demo.log()
    );
    let not_a_row = clinician
        .post(&all::<CareTeam>(), &json!(["not", "a", "row"]))
        .await;
    assert_eq!(not_a_row.status, 500);
    let told = |line: &String| line.ends_with(": a row has to have named columns");
    assert!(demo.log().iter().any(told), "{:?}", demo.log());
}

/// A note that somebody has added to while writing it.
async fn write_note(caller: &mut Caller, AnyJson(note): AnyJson) -> Result<Json<Value>, Problem> {
    let author = caller.user().await?;
    let note: ClinicalNote = caller.insert(&note).await?;
    let addendum = json!({ "authorId": author, "noteId": Uuid::now_v7() });
    told(
        caller
            .insert_parts::<_, NoteAddendum>(&note, [addendum])
            .await?,
    )
}

/// Adds to a note that is there already.
async fn amend_note(caller: &mut Caller, Id(id): Id) -> Result<Json<Value>, Problem> {
    let author = caller.user().await?;
    let note = caller.hold::<ClinicalNote>(id).await?;
    let note = caller.update(note, &json!({ "title": "Amended" })).await?;
    let addenda = [json!({ "authorId": author }), json!({ "authorId": author })];
    told(
        caller
            .insert_parts::<_, NoteAddendum>(&note, addenda)
            .await?,
    )
}

/// The same without a word about the note.
async fn scribble(caller: &mut Caller, Id(id): Id) -> Result<Json<Value>, Problem> {
    let note: ClinicalNote = caller.read(id).await?;
    let addendum = json!({ "authorId": caller.user().await? });
    told(
        caller
            .insert_parts::<_, NoteAddendum>(&note, [addendum])
            .await?,
    )
}

/// Adds something to a patient who was only looked up. That the chart was opened is no word about it.
async fn number(caller: &mut Caller, Id(id): Id) -> Result<Json<Value>, Problem> {
    let patient: Patient = caller.read(id).await?;
    let number = json!({ "system": "urn:example:insurance", "value": "1" });
    told(
        caller
            .insert_parts::<_, PatientIdentifier>(&patient, [number])
            .await?,
    )
}

async fn addenda(
    caller: &mut Caller,
    Id(id): Id,
    Query(paging): Query<Paging>,
) -> Result<Json<Value>, Problem> {
    let note: ClinicalNote = caller.read(id).await?;
    let oldest = [Order::Rising("id")];
    told(
        caller
            .page_of_parts::<_, NoteAddendum>(&note, &oldest, paging)
            .await?,
    )
}

#[tokio::test]
async fn a_row_that_belongs_to_another_is_only_reached_through_it() {
    let (amend, wrong) = ("/notes/{id}/amend", "/notes/{id}/scribble");
    let demo = Demo::new(vec![
        Route::unlisted(Method::POST, "/notes", signed_in(write_note)),
        Route::unlisted(Method::POST, amend, signed_in(amend_note)),
        Route::unlisted(Method::POST, wrong, signed_in(scribble)),
        Route::unlisted(Method::POST, "/patients/{id}/number", signed_in(number)),
        Route::unlisted(Method::GET, "/notes/{id}/addenda", signed_in(addenda)),
    ])
    .await
    .unwrap();
    let there = Somewhere::of(&demo).await;
    let patient = known(&demo, &there).await;
    let visits = Filter::default().is("patientId", patient);
    let visit = demo.rows::<Encounter>(&visits).await.unwrap()[0].id;
    let clinician = demo.signed_in_as("clinician");
    let note = json!({
        "patientId": patient, "encounterId": visit, "authorId": there.me, "title": "Progress",
    });

    // The entry about a new note covers what came with it.
    let before = demo.trail().await.unwrap().len();
    let first: Vec<NoteAddendum> = clinician.post("/notes", &note).await.json().unwrap();
    let id = demo
        .id_of::<ClinicalNote>("title", "Progress")
        .await
        .unwrap();
    assert_eq!(first[0].note_id, id);
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["note.created"]);
    assert_eq!(entries[0].encounter_id, Some(visit));

    // What is added later has one of its own, which says to which note and to whose.
    let before = demo.trail().await.unwrap().len();
    let path = amend.replace("{id}", &id.to_string());
    let added: Vec<NoteAddendum> = clinician.post(&path, &()).await.json().unwrap();
    assert_eq!(added.len(), 2);
    let entries = trail_since(&demo, before).await;
    let expected = [
        "chart.access",
        "note.updated",
        "note.addendum.created",
        "note.addendum.created",
        "phi.read",
    ];
    assert_eq!(actions(&entries), expected);
    for (entry, addendum) in entries[2..4].iter().zip(&added) {
        assert_eq!(entry.target_type, "NoteAddendum");
        assert_eq!(entry.target_id, Some(addendum.id.to_string()));
        assert_eq!(
            (entry.patient_id, entry.encounter_id),
            (Some(patient), Some(visit))
        );
        assert_eq!(noted(entry, "noteId"), &json!(id));
        assert!(
            noted(entry, "fields")
                .as_array()
                .unwrap()
                .contains(&json!("authorId"))
        );
    }

    let path = format!("/notes/{id}/addenda?page=2&pageSize=2");
    let before = demo.trail().await.unwrap().len();
    let page = rows::<NoteAddendum>(&clinician.get(&path).await);
    assert_eq!((page.page.total, page.data), (3, vec![added[1].clone()]));
    let entries = trail_since(&demo, before).await;
    let shown = noted(&entries[1], "targets").as_array().unwrap();
    let shown: Vec<_> = shown.iter().map(|target| &target["type"]).collect();
    assert_eq!(shown, ["ClinicalNote", "NoteAddendum"]);

    let path = wrong.replace("{id}", &id.to_string());
    assert_eq!(clinician.post(&path, &()).await.status, 500);
    let why = "NoteAddendum was to be added to a ClinicalNote without an entry: add or change the \
               ClinicalNote first";
    assert!(
        demo.log().iter().any(|line| line.ends_with(why)),
        "{:?}",
        demo.log()
    );
    assert_eq!(
        demo.rows::<NoteAddendum>(&Filter::default().is("noteId", id))
            .await
            .unwrap()
            .len(),
        3
    );
    let path = format!("/patients/{patient}/number");
    assert_eq!(clinician.post(&path, &()).await.status, 500);
    let theirs = Filter::default().is("patientId", patient);
    let numbers = demo.rows::<PatientIdentifier>(&theirs).await.unwrap();
    assert_eq!(numbers, []);
}

/// Writes down a result as if it were somebody else's.
async fn misfile(caller: &mut Caller, AnyJson(report): AnyJson) -> Result<Json<Value>, Problem> {
    let report: DiagnosticReport = caller.insert(&report).await?;
    let other = Uuid::now_v7();
    let result = json!({
        "diagnosticReportId": other,
        "patientId": other,
        "sequence": 1,
        "code": "2823-3",
        "display": "Potassium",
        "effectiveAt": caller.now(),
    });
    told(
        caller
            .insert_parts::<_, ResultObservation>(&report, [result])
            .await?,
    )
}

#[tokio::test]
async fn a_part_belongs_to_whoever_the_whole_belongs_to() {
    let route = Route::unlisted(Method::POST, "/misfile", signed_in(misfile));
    let demo = Demo::new(vec![route]).await.unwrap();
    let patient = known(&demo, &Somewhere::of(&demo).await).await;
    let report = json!({ "patientId": patient, "code": "24323-8", "display": "Panel" });
    let results = demo
        .signed_in_as("clinician")
        .post("/misfile", &report)
        .await;
    let results: Vec<ResultObservation> = results.json().unwrap();
    assert_eq!(results[0].patient_id, patient);
    let report = Filter::default().is("id", results[0].diagnostic_report_id);
    assert_eq!(
        demo.rows::<DiagnosticReport>(&report).await.unwrap()[0].patient_id,
        patient
    );
}

/// Records a report, and changes the order that it names along with it.
async fn report(caller: &mut Caller, AnyJson(report): AnyJson) -> Result<Json<Value>, Problem> {
    let report: DiagnosticReport = caller.insert(&report).await?;
    let order: Option<Held<ServiceRequest>> =
        caller.hold_named(&report, "serviceRequestId").await?;
    let Some(order) = order else {
        return Ok(Json(json!(null)));
    };
    told(
        caller
            .update(order, &json!({ "status": "RESULTED" }))
            .await?,
    )
}

/// The same for a report that was only read.
async fn answer(caller: &mut Caller, Id(id): Id) -> Result<Json<Value>, Problem> {
    let report: DiagnosticReport = caller.read(id).await?;
    let order: Option<Held<ServiceRequest>> =
        caller.hold_named(&report, "serviceRequestId").await?;
    Ok(Json(json!(order.is_some())))
}

#[tokio::test]
async fn what_a_new_row_names_can_be_changed_along_with_it() {
    let demo = Demo::new(vec![
        Route::unlisted(Method::POST, "/reports", signed_in(report)),
        Route::unlisted(Method::POST, "/reports/{id}/answer", signed_in(answer)),
    ])
    .await
    .unwrap();
    let there = Somewhere::of(&demo).await;
    let (patient, other) = (known(&demo, &there).await, known(&demo, &there).await);
    let order = json!({ "orderedById": there.colleague, "code": "24323-8", "display": "Panel" });
    let order = with(order, json!({ "codeSystem": "http://loinc.org" }));
    let order = with(order, json!({ "patientId": patient }));
    let order: ServiceRequest = demo.insert(&order).await.unwrap();
    let new = |about: Uuid, order: Option<Uuid>| {
        let new = json!({ "patientId": about, "code": "24323-8", "display": "Panel" });
        with(new, json!({ "serviceRequestId": order }))
    };
    // A laboratory looks after nobody.
    let laboratory = demo.signed_in(Principal {
        facilities: Vec::new(),
        ..demo.principal("clinician")
    });
    let nothing = json!(null);

    let before = demo.trail().await.unwrap().len();
    let none = laboratory.post("/reports", &new(patient, None)).await;
    assert_eq!(none.json::<Value>().unwrap(), nothing);
    // One for somebody else is not touched.
    let wrong = laboratory
        .post("/reports", &new(other, Some(order.id)))
        .await;
    assert_eq!(wrong.json::<Value>().unwrap(), nothing);
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["result.created", "result.created"]);

    let before = demo.trail().await.unwrap().len();
    let answer = laboratory
        .post("/reports", &new(patient, Some(order.id)))
        .await;
    let changed: ServiceRequest = answer.json().unwrap();
    assert_eq!(json!(changed.status), "RESULTED");
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["result.created", "order.updated"]);

    // Without a word about the one, nothing is done to the other.
    let theirs = Filter::default().is("serviceRequestId", order.id);
    let theirs = theirs.is("patientId", patient);
    let report = demo.rows::<DiagnosticReport>(&theirs).await.unwrap()[0].id;
    let address = format!("/reports/{report}/answer");
    let answer = demo.signed_in_as("clinician").post(&address, &()).await;
    assert_eq!(answer.status, 500);
    let why = "a ServiceRequest was to be changed along with a DiagnosticReport without an entry";
    assert!(
        demo.log().iter().any(|line| line.contains(why)),
        "{:?}",
        demo.log()
    );
}

/// A service outside the practice that never works.
struct Bank;

impl Bank {
    async fn ask(&self) -> Result<(), &'static str> {
        tokio::time::sleep(Duration::from_millis(1)).await;
        Err("the line is dead")
    }
}

/// Adds a care team, asks somebody outside, and then goes on as if the row were still held.
async fn ask_and_forget(
    caller: &mut Caller,
    Id(patient): Id,
    bank: Outside<Bank>,
) -> Result<Json<Value>, Problem> {
    let team: CareTeam = caller.insert(&json!({ "patientId": patient })).await?;
    let team = caller.hold::<CareTeam>(team.id).await?;
    let bank = bank.after(caller, "This practice has no bank.").await?;
    let _ = bank.ask().await;
    told(caller.update(team, &json!({ "name": "Paid" })).await?)
}

/// Adds a care team, asks somebody outside, and gives up.
async fn ask_and_fail(
    caller: &mut Caller,
    Id(patient): Id,
    bank: Outside<Bank>,
) -> Result<Json<Value>, Problem> {
    caller
        .insert::<CareTeam>(&json!({ "patientId": patient, "name": "Asked" }))
        .await?;
    let bank = bank.after(caller, "This practice has no bank.").await?;
    let answer = bank.ask().await;
    caller
        .insert::<CareTeam>(&json!({ "patientId": patient, "name": "Answered" }))
        .await?;
    answer.map_err(|error| Problem::upstream("The bank did not answer.", error))?;
    told("done")
}

#[tokio::test]
async fn nothing_is_held_while_somebody_outside_is_asked() {
    let routes = || {
        vec![
            Route::unlisted(Method::POST, "/forget/{id}", signed_in(ask_and_forget)),
            Route::unlisted(Method::POST, "/fail/{id}", signed_in(ask_and_fail)),
        ]
    };
    let demo = Demo::with(routes(), |server| server.with(Arc::new(Bank)))
        .await
        .unwrap();
    let patient = known(&demo, &Somewhere::of(&demo).await).await;
    let clinician = demo.signed_in_as("clinician");
    let names = async |demo: &Demo| {
        let teams = demo.rows::<CareTeam>(&Filter::default()).await.unwrap();
        teams.into_iter().map(|team| team.name).collect::<Vec<_>>()
    };

    // What was decided before the question is kept with its entry, whatever comes of the question.
    let before = demo.trail().await.unwrap().len();
    let failed = clinician.post(&format!("/fail/{patient}"), &()).await;
    assert_eq!(
        (failed.status, &*failed.problem().unwrap().detail),
        (502, "The bank did not answer.")
    );
    assert!(
        demo.log()
            .iter()
            .any(|line| line.ends_with(": the line is dead")),
        "{:?}",
        demo.log()
    );
    assert_eq!(names(&demo).await, [Some("Asked".to_owned())]);
    assert_eq!(
        actions(&trail_since(&demo, before).await),
        ["careTeam.created"]
    );

    // Somebody else could have changed the row meanwhile.
    let forgotten = clinician.post(&format!("/forget/{patient}"), &()).await;
    assert_eq!(forgotten.status, 500);
    let why = "a CareTeam was changed that is not held any more: hold it again after the partner answered";
    assert!(
        demo.log().iter().any(|line| line.ends_with(why)),
        "{:?}",
        demo.log()
    );
    assert_eq!(names(&demo).await, [Some("Asked".to_owned()), None]);

    // Without a partner nothing happens at all.
    let demo = Demo::new(routes()).await.unwrap();
    let patient = known(&demo, &Somewhere::of(&demo).await).await;
    let nobody = demo
        .signed_in_as("clinician")
        .post(&format!("/fail/{patient}"), &())
        .await;
    assert_eq!(
        (nobody.status, &*nobody.problem().unwrap().detail),
        (501, "This practice has no bank.")
    );
    assert_eq!(names(&demo).await, []);
}

async fn longest(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    let faxes = Filter::default().is("category", "FAX");
    let first = caller
        .first::<Document>(&faxes, &[Order::Falling("byteSize")])
        .await?;
    let every = caller
        .all::<Document>(&faxes, &[Order::Rising("byteSize")])
        .await?;
    let none = Filter::default().is("category", "TELEGRAM");
    let none = caller.first::<Document>(&none, &[]).await?;
    let titles = every
        .into_iter()
        .map(|document| document.title)
        .collect::<Vec<_>>();
    told((first.map(|document| document.title), titles, none))
}

#[tokio::test]
async fn rows_can_be_asked_for_without_pages() {
    let route = Route::unlisted(Method::GET, "/longest", signed_in(longest));
    let demo = Demo::new(vec![route]).await.unwrap();
    let practice = demo.open().await.unwrap();
    for size in [3, 9, 1] {
        let fax = with(fax(&format!("{size} bytes")), json!({ "byteSize": size }));
        practice.insert::<Document>(&fax).await.unwrap();
    }
    practice.commit().await.unwrap();
    let answer = demo.signed_in_as("clinician").get("/longest").await;
    let expected = json!(["9 bytes", ["1 bytes", "3 bytes", "9 bytes"], null]);
    assert_eq!(answer.json::<Value>().unwrap(), expected);
}
