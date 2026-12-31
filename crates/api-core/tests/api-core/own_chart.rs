//! Somebody who may see one chart, which is their own.

use std::slice;

use openrunic_api_core::{
    Actor, Caller, Id, Json, Method, Principal, Problem, Route, limits::Kept, signed_in,
    testing::Demo,
};
use openrunic_database::{
    Filter,
    tables::{
        care::CareTeam,
        clinical::{ClinicalNote, Encounter, Observation},
        financial::Statement,
        inbox::{Message, MessageThread},
        orders::{DiagnosticReport, ResultObservation},
        practice::Facility,
        registration::{Document, Patient},
        scheduling::{Appointment, TelehealthVisit},
        stock::{StockItem, StockLot, StockMovement, StockPosting},
    },
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::tables::{
    Somewhere, actions, all, newcomer, noted, one, over, rows, told, trail_since, with,
};

fn letter(patient: Option<Uuid>) -> Value {
    json!({
        "patientId": patient,
        "category": "LETTER",
        "title": "A letter",
        "storageKey": "letters/1",
        "contentType": "application/pdf",
        "sha256": "0".repeat(64),
        "byteSize": 1024,
        "status": "FILED",
    })
}

#[tokio::test]
async fn a_patient_sees_their_own_chart_and_nothing_else() {
    let mut routes = over::<Patient>();
    routes.extend(over::<CareTeam>());
    routes.extend(over::<Encounter>());
    routes.extend(over::<TelehealthVisit>());
    routes.extend(over::<Document>());
    routes.extend(over::<Facility>());
    routes.extend(over::<StockItem>());
    let demo = Demo::new(routes).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let portal = demo.principal("patient-portal");
    let me = portal.own_chart.unwrap();
    let visits = demo
        .rows::<Encounter>(&Filter::default().is("patientId", me))
        .await
        .unwrap();
    let letters = Filter::default().is("patientId", me).is("status", "FILED");
    let letters = demo.rows::<Document>(&letters).await.unwrap();

    let practice = demo.open().await.unwrap();
    let other = newcomer(&practice).await;
    let mut ids = Vec::new();
    for patient in [me, other] {
        let elsewhere = json!({ "facilityId": there.elsewhere });
        let booking = with(there.booking(Some(patient)), elsewhere.clone());
        let booking: Appointment = practice.insert(&booking).await.unwrap();
        let video = json!({
            "appointmentId": booking.id,
            "vendorId": "demo",
            "roomRef": "room-1",
            "joinUrl": "https://example.org/room-1",
            "scheduledStart": booking.start,
            "expiresAt": booking.end,
        });
        let team = json!({ "patientId": patient });
        let visit = with(there.visit(patient), elsewhere);
        ids.push([
            one::<Patient>(patient),
            one::<CareTeam>(practice.insert::<CareTeam>(&team).await.unwrap().id),
            one::<Encounter>(practice.insert::<Encounter>(&visit).await.unwrap().id),
            one::<TelehealthVisit>(practice.insert::<TelehealthVisit>(&video).await.unwrap().id),
            one::<Document>(
                practice
                    .insert::<Document>(&letter(Some(patient)))
                    .await
                    .unwrap()
                    .id,
            ),
        ]);
    }
    let nobodys = practice.insert::<Document>(&letter(None)).await.unwrap().id;
    practice.commit().await.unwrap();
    let item = demo.rows::<StockItem>(&Filter::default()).await.unwrap()[0].id;

    // A patient has no grant for any site, and sees what was done for them at all of them.
    let person = demo.signed_in(Principal {
        facilities: Vec::new(),
        ..portal
    });
    for (mine, theirs) in ids[0].iter().zip(&ids[1]) {
        assert_eq!(person.get(mine).await.status, 200, "{mine}");
        for path in [theirs, &format!("/fhir{theirs}")] {
            assert_eq!(person.get(path).await.status, 404, "{path}");
        }
    }
    for path in [one::<Document>(nobodys), one::<StockItem>(item)] {
        assert_eq!(person.get(&path).await.status, 404, "{path}");
    }
    assert_eq!(person.get(&one::<Facility>(there.here)).await.status, 200);

    for (path, there_are) in [
        (all::<Patient>(), 1),
        (all::<CareTeam>(), 1),
        (all::<Encounter>(), visits.len() + 1),
        (
            format!("{}?facilityId={}", all::<Encounter>(), there.elsewhere),
            1,
        ),
        (all::<TelehealthVisit>(), 1),
        (all::<Document>(), letters.len() + 1),
        (all::<Facility>(), 2),
        (all::<StockItem>(), 0),
    ] {
        for path in [format!("/fhir{path}"), path] {
            let answer = person.get(&path).await;
            assert_eq!(answer.status, 200, "{path}: {answer}");
            let page: Value = answer.json().unwrap();
            assert_eq!(page["page"]["total"], there_are, "{path}");
            assert_eq!(page["data"].as_array().unwrap().len(), there_are, "{path}");
        }
    }

    // Every entry is found by the patient, also the one about a video visit, which has only its appointment.
    for path in &ids[0] {
        let before = demo.trail().await.unwrap().len();
        person.get(path).await;
        let entries = trail_since(&demo, before).await;
        assert_eq!(actions(&entries), ["chart.access", "phi.read"], "{path}");
        assert_eq!(noted(&entries[0], "relationship"), "own-record", "{path}");
        for entry in &entries {
            let who = (entry.patient_id, entry.actor_type.as_str());
            assert_eq!(who, (Some(me), "patient"), "{path}: {}", entry.action);
        }
    }

    // That somebody asked for the chart of another patient is written down as just that, however they asked.
    let their_letters = format!("{}?patientId={other}", all::<Document>());
    for path in [
        ids[1][0].clone(),
        format!("/fhir{their_letters}"),
        their_letters,
    ] {
        let before = demo.trail().await.unwrap().len();
        let refused = person.get(&path).await;
        assert_eq!(refused.status, 404, "{path}: {refused}");
        let entries = trail_since(&demo, before).await;
        assert_eq!(actions(&entries), ["chart.access.denied"], "{path}");
        assert_eq!(entries[0].patient_id, Some(other), "{path}");
    }
}

/// A row in the chart of a patient, and whether it is meant for them.
struct Row {
    table: String,
    id: Uuid,
    is_for_them: bool,
}

/// Rows that differ from the usual one in these fields, each with whether it is meant for the patient.
async fn some<T: Kept>(demo: &Demo, usual: Value, kinds: &[(Value, bool)]) -> Vec<Row> {
    let mut rows = Vec::new();
    for (differs, is_for_them) in kinds {
        let row: T = demo
            .insert(&with(usual.clone(), differs.clone()))
            .await
            .unwrap();
        let id = json!(row)["id"].as_str().unwrap().parse().unwrap();
        rows.push(Row {
            table: all::<T>(),
            id,
            is_for_them: *is_for_them,
        });
    }
    rows
}

#[tokio::test]
async fn a_patient_sees_what_of_their_chart_is_meant_for_them() {
    let mut routes = over::<ClinicalNote>();
    routes.extend(over::<Observation>());
    routes.extend(over::<DiagnosticReport>());
    routes.extend(over::<ResultObservation>());
    routes.extend(over::<Document>());
    routes.extend(over::<MessageThread>());
    routes.extend(over::<Message>());
    routes.extend(over::<Statement>());
    let demo = Demo::new(routes).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let portal = demo.principal("patient-portal");
    let me = portal.own_chart.unwrap();
    let now = Instant::now();
    let visit: Encounter = demo.insert(&there.visit(me)).await.unwrap();
    let coded = json!({
        "patientId": me, "code": "718-7", "codeSystem": "http://loinc.org",
        "display": "Haemoglobin", "category": "LABORATORY", "effectiveAt": now, "issuedAt": now,
    });
    let without = |usual: &Value, column: &str| {
        let mut usual = usual.clone();
        usual.as_object_mut().unwrap().remove(column).unwrap();
        usual
    };
    let states = |column: &str, all: &[&str], meant: &[&str]| {
        let state = |state: &&str| (json!({ column: state }), meant.contains(state));
        all.iter().map(state).collect::<Vec<_>>()
    };

    let note = json!({
        "patientId": me, "encounterId": visit.id, "authorId": there.colleague, "title": "Visit",
        "blocks": [],
    });
    let all_states = [
        "DRAFT",
        "AI_DRAFT_REVIEW",
        "UNSIGNED",
        "SIGNED",
        "AMENDED",
        "ENTERED_IN_ERROR",
    ];
    let notes = states("state", &all_states, &["SIGNED", "AMENDED"]);
    let mut rows = some::<ClinicalNote>(&demo, note, &notes).await;

    let all_states = [
        "REGISTERED",
        "PRELIMINARY",
        "FINAL",
        "AMENDED",
        "CORRECTED",
        "CANCELLED",
        "ENTERED_IN_ERROR",
    ];
    let settled = ["FINAL", "AMENDED", "CORRECTED"];
    let values = states("status", &all_states, &settled);
    rows.extend(some::<Observation>(&demo, coded.clone(), &values).await);

    let mut reports = states("status", &all_states, &settled);
    reports.extend(states("status", &["PARTIAL", "APPENDED"], &["APPENDED"]));
    let report = with(coded.clone(), json!({ "category": "LAB" }));
    let found = some::<DiagnosticReport>(&demo, report, &reports).await;
    let line = with(
        without(&without(&coded, "category"), "issuedAt"),
        json!({ "diagnosticReportId": found[2].id }),
    );
    let lines = (1..).zip(&values);
    let lines = lines.map(|(sequence, (state, is_for_them))| {
        let numbered = json!({ "sequence": sequence });
        (with(numbered, state.clone()), *is_for_them)
    });
    let lines: Vec<_> = lines.collect();
    rows.extend(some::<ResultObservation>(&demo, line, &lines).await);
    rows.extend(found);

    let all_states = ["INBOX", "FILED", "SUPERSEDED", "ENTERED_IN_ERROR"];
    let mut papers = states("status", &all_states, &["FILED"]);
    papers.extend(states(
        "sensitivityClass",
        &["RESTRICTED", "VERY_RESTRICTED"],
        &[],
    ));
    rows.extend(some::<Document>(&demo, letter(Some(me)), &papers).await);

    let all_kinds = ["PATIENT", "STAFF", "CARE_TEAM"];
    let threads = states("kind", &all_kinds, &["PATIENT"]);
    let thread = json!({ "patientId": me, "subject": "Bruises" });
    let threads = some::<MessageThread>(&demo, thread, &threads).await;
    let message = json!({
        "patientId": me, "senderType": "USER", "senderUserId": there.colleague,
        "body": "Bruises again.", "sentAt": now,
    });
    let messages: Vec<_> = threads
        .iter()
        .map(|thread| (json!({ "threadId": thread.id }), thread.is_for_them))
        .collect();
    rows.extend(some::<Message>(&demo, message, &messages).await);
    rows.extend(threads);

    let all_states = ["DRAFT", "GENERATED", "SENT", "PAID", "VOID", "WRITTEN_OFF"];
    let bills = states("status", &all_states, &["SENT", "PAID"]);
    let bill = json!({ "patientId": me, "balanceCents": 100, "generatedAt": now });
    rows.extend(some::<Statement>(&demo, bill, &bills).await);

    // The token of a program can lack either of the two things that say it is a patient.
    let by_role = Principal {
        actor: Actor::User,
        ..portal.clone()
    };
    let by_kind = Principal {
        roles: vec!["clinician".to_owned()],
        ..portal.clone()
    };
    // A program that a member of staff has started for one chart is theirs, and shows what they may see.
    let of_the_staff = Principal {
        own_chart: Some(me),
        ..demo.principal("clinician")
    };
    for (who, is_patient) in [
        (portal, true),
        (by_role, true),
        (by_kind, true),
        (of_the_staff, false),
    ] {
        let person = demo.signed_in(who.clone());
        let mut lists = Vec::new();
        for row in &rows {
            let Row { table, id, .. } = row;
            let is_there = row.is_for_them || !is_patient;
            for all in [table.clone(), format!("/fhir{table}")] {
                if !lists.iter().any(|(known, _)| *known == all) {
                    let page = person.get(&format!("{all}?pageSize=100")).await;
                    assert_eq!(page.status, 200, "{who:?}, {all}: {page}");
                    lists.push((all.clone(), page.text()));
                }
                let (_, listed) = lists.iter().find(|(known, _)| *known == all).unwrap();
                let listed = listed.contains(&format!("\"id\":\"{id}\""));
                assert_eq!(listed, is_there, "{who:?}, {all}, {id}");
            }
            let one = format!("{table}/{id}");
            let expected = if is_there { 200 } else { 404 };
            for answer in [person.get(&one).await, person.patch(&one, &json!({})).await] {
                assert_eq!(answer.status, expected, "{who:?}, {one}: {answer}");
            }
        }
    }
}

/// What somebody was handed, and out of which lot.
async fn handed(caller: &mut Caller, Id(posting): Id) -> Result<Json<Value>, Problem> {
    let posting: StockPosting = caller.read(posting).await?;
    let lines: Vec<StockMovement> = caller.parts([&posting], &[]).await?;
    let items: Vec<StockItem> = caller.named_by(&lines).await?;
    let lots: Vec<StockLot> = caller.named_by(&lines).await?;
    told((items, lots))
}

#[tokio::test]
async fn a_patient_learns_which_medicine_they_were_handed() {
    let route = Route::unlisted(Method::GET, "/handed/{id}", signed_in(handed));
    let demo = Demo::new(vec![route]).await.unwrap();
    let portal = demo.principal("patient-portal");
    let theirs = Filter::default().is("patientId", portal.own_chart.unwrap());
    let posting = demo.rows::<StockPosting>(&theirs).await.unwrap()[0].id;
    let lines = Filter::default().is("postingId", posting);
    let line = demo.rows::<StockMovement>(&lines).await.unwrap().remove(0);
    let before = demo.trail().await.unwrap().len();

    let person = demo.signed_in(Principal {
        facilities: Vec::new(),
        ..portal
    });
    let answer = person.get(&format!("/handed/{posting}")).await;
    let (items, lots): (Vec<StockItem>, Vec<StockLot>) = answer.json().unwrap();
    assert_eq!((items.len(), items[0].id), (1, line.item_id));
    assert_eq!((lots.len(), lots[0].id), (1, line.lot_id));
    let read = trail_since(&demo, before).await.pop().unwrap();
    let shown = noted(&read, "targets").as_array().unwrap();
    let shown: Vec<_> = shown.iter().map(|target| &target["type"]).collect();
    assert_eq!(
        shown,
        ["StockPosting", "StockMovement", "StockItem", "StockLot"]
    );
}

#[tokio::test]
async fn a_patient_writes_into_their_own_chart_and_nowhere_else() {
    let mut routes = over::<CareTeam>();
    routes.extend(over::<Document>());
    routes.extend(over::<TelehealthVisit>());
    routes.extend(over::<Facility>());
    routes.extend(over::<StockItem>());
    let demo = Demo::new(routes).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let portal = demo.principal("patient-portal");
    let me = portal.own_chart.unwrap();
    let practice = demo.open().await.unwrap();
    let other = newcomer(&practice).await;
    let theirs: Appointment = practice.insert(&there.booking(Some(other))).await.unwrap();
    let mine: Appointment = practice.insert(&there.booking(Some(me))).await.unwrap();
    practice.commit().await.unwrap();
    let video = |booking: &Appointment| {
        json!({
            "appointmentId": booking.id,
            "vendorId": "demo",
            "roomRef": "room-1",
            "joinUrl": "https://example.org/room-1",
            "scheduledStart": booking.start,
            "expiresAt": booking.end,
        })
    };

    let person = demo.signed_in(portal);
    let before = demo.trail().await.unwrap().len();
    for (path, body) in [
        (all::<CareTeam>(), json!({ "patientId": other })),
        (all::<Document>(), letter(Some(other))),
        (all::<Document>(), letter(None)),
        (all::<TelehealthVisit>(), video(&theirs)),
        (
            all::<Facility>(),
            json!({ "name": "My place", "code": "ME" }),
        ),
        (
            all::<StockItem>(),
            json!({ "sku": "X-1", "name": "Plasters", "unit": "box" }),
        ),
    ] {
        let refused = person.post(&path, &body).await;
        assert_eq!(refused.status, 404, "{path}: {refused}");
        assert_eq!(
            refused.problem().unwrap().detail,
            "No such patient.",
            "{path}"
        );
    }
    assert_eq!(trail_since(&demo, before).await, []);
    let nothing = demo.rows::<CareTeam>(&Filter::default()).await.unwrap();
    assert_eq!(nothing, []);
    assert_eq!(
        demo.rows::<Facility>(&Filter::default())
            .await
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        demo.rows::<TelehealthVisit>(&Filter::default())
            .await
            .unwrap(),
        []
    );

    let team = person
        .post(&all::<CareTeam>(), &json!({ "patientId": me }))
        .await;
    let team: CareTeam = team.json().unwrap();
    assert_eq!(team.patient_id, me);
    assert_eq!(
        person
            .post(&all::<TelehealthVisit>(), &video(&mine))
            .await
            .status,
        200
    );
    let page = rows::<CareTeam>(&person.get(&all::<CareTeam>()).await);
    assert_eq!(page.data, slice::from_ref(&team));

    let given_away = json!({ "patientId": other });
    let refused = person.patch(&one::<CareTeam>(team.id), &given_away).await;
    assert_eq!(refused.status, 404);
    let same = Filter::default().is("id", team.id);
    assert_eq!(demo.rows::<CareTeam>(&same).await.unwrap(), [team]);
}

async fn into_room_nine(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    let mut moved = Vec::new();
    for booking in caller.hold_all::<Appointment>(&Filter::default()).await? {
        let booking = caller.update(booking, &json!({ "room": "9" })).await?;
        moved.push(booking.id);
    }
    told(moved)
}

#[tokio::test]
async fn a_patient_changes_nothing_at_a_site_without_a_grant() {
    let mut routes = over::<Appointment>();
    routes.push(Route::unlisted(
        Method::POST,
        "/into-room-nine",
        signed_in(into_room_nine),
    ));
    let demo = Demo::new(routes).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let me = demo.principal("patient-portal").own_chart.unwrap();
    let elsewhere = json!({ "facilityId": there.elsewhere });
    let there_too = with(there.booking(Some(me)), elsewhere);
    let there_too: Appointment = demo.insert(&there_too).await.unwrap();
    let mine = Filter::default().is("patientId", me);
    let bookings = demo.rows::<Appointment>(&mine).await.unwrap();
    let person = |facilities| {
        demo.signed_in(Principal {
            facilities,
            ..demo.principal("patient-portal")
        })
    };

    // Everything in the chart can be read, and none of it can be moved.
    let nowhere = person(Vec::new());
    let page = rows::<Appointment>(&nowhere.get(&all::<Appointment>()).await);
    assert_eq!(page.page.total as usize, bookings.len());
    let path = one::<Appointment>(there_too.id);
    assert_eq!(nowhere.get(&path).await.status, 200);
    let room = json!({ "room": "2" });
    let new = there.booking(Some(me));
    for refused in [
        nowhere.patch(&path, &room).await,
        nowhere.post(&all::<Appointment>(), &new).await,
    ] {
        let detail = "This principal has no grant for that facility.";
        assert_eq!(
            (refused.status, &*refused.problem().unwrap().detail),
            (403, detail)
        );
    }
    let moved = nowhere.post("/into-room-nine", &json!({})).await;
    assert!(moved.json::<Vec<Uuid>>().unwrap().is_empty(), "{moved}");
    assert_eq!(demo.rows::<Appointment>(&mine).await.unwrap(), bookings);

    // With a grant for one of the sites, what is there can be.
    let elsewhere = person(vec![there.elsewhere]);
    let moved = elsewhere.post("/into-room-nine", &json!({})).await;
    assert!(moved.json::<Vec<Uuid>>().unwrap().contains(&there_too.id));
    assert_eq!(elsewhere.patch(&path, &room).await.status, 200);
    assert_eq!(
        elsewhere.post(&all::<Appointment>(), &new).await.status,
        403
    );
}
