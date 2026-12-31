//! What is written down about a request: who did what, to whose record, and whether they were let.

use openrunic_api_core::{
    AccountMoves, Actor, Caller, Event, Id, Json, Method, Moved, Page, Paging, Permission,
    Principal, Problem, Purpose, Query, Route, needs, signed_in, testing::Demo,
};
use openrunic_database::{
    Filter, Order,
    audit::{Entry, GENESIS, Outcome, verify},
    tables::{
        Table,
        care::CareTeam,
        clinical::Encounter,
        financial::{ChargeItem, Payment, PaymentAllocation},
        practice::Facility,
        records::AuditEvent,
        registration::{Document, Patient},
    },
    testing,
};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::tables::{
    Somewhere, actions, all, newcomer, noted, one, over, rows, told, trail_since, with,
};

/// Patients whom everybody at the first site may look after.
async fn known<const N: usize>(demo: &Demo) -> [Uuid; N] {
    let there = Somewhere::of(demo).await;
    let practice = demo.open().await.unwrap();
    let mut patients = [Uuid::nil(); N];
    for patient in &mut patients {
        *patient = newcomer(&practice).await;
        practice
            .insert::<Encounter>(&there.visit(*patient))
            .await
            .unwrap();
    }
    practice.commit().await.unwrap();
    patients
}

fn fax() -> Value {
    json!({
        "category": "FAX",
        "title": "A letter that came in",
        "storageKey": "faxes/1",
        "contentType": "application/pdf",
        "sha256": "0".repeat(64),
        "byteSize": 1024,
    })
}

/// Looks at a care team, and then does not do what it was asked to.
async fn give_up(caller: &mut Caller, Id(id): Id) -> Result<Json<Value>, Problem> {
    caller.read::<CareTeam>(id).await?;
    Err(Problem::conflict("There is nothing to be done here."))
}

/// Shows one care team and its patient, and looks at all of them in between to say how many there are.
async fn counted(caller: &mut Caller, Id(id): Id) -> Result<Json<usize>, Problem> {
    let shown = caller.hold::<CareTeam>(id).await?;
    let every = {
        let caller = &mut caller.unseen();
        caller.read::<Patient>(shown.patient_id).await?;
        let every = Filter::default();
        caller.all::<CareTeam>(&every, &[]).await?;
        caller.hold_all::<CareTeam>(&every).await?
    };
    caller.read::<Patient>(shown.patient_id).await?;
    Ok(Json(every.len()))
}

/// What the charges, visits and payments behind an account were before each of their moves, and before those after the first move
/// of a visit.
async fn moved(caller: &mut Caller, Id(patient): Id) -> Result<Json<Value>, Problem> {
    fn before(moves: &[Moved<impl Serialize>]) -> Value {
        let moves = moves.iter().map(|moved| (moved.id, &moved.from));
        json!(moves.collect::<Vec<_>>())
    }

    let mut after = "2026-01-01T00:00:00.000Z"
        .parse()
        .map_err(Problem::internal)?;
    let mut told = Vec::new();
    for _ in 0..2 {
        let AccountMoves {
            charges,
            visits,
            payments,
        } = caller.account_moves(patient, after).await?;
        after = visits.first().map_or(after, |moved| moved.at);
        told.push([before(&charges), before(&visits), before(&payments)]);
    }
    Ok(Json(json!(told)))
}

/// Two people had a visit that was charged for, and one payment is for both of them. A third was here years ago, so their account
/// is all that is still open. Nobody has charged a fourth for anything yet.
#[tokio::test]
async fn the_trail_says_what_has_become_of_an_account() {
    let mut routes = over::<Encounter>();
    routes.extend(over::<ChargeItem>());
    routes.extend(over::<Payment>());
    let moves = Route::unlisted(Method::GET, "/moved/{id}", signed_in(moved));
    routes.push(moves);
    let demo = Demo::new(routes).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let practice = demo.open().await.unwrap();
    let mut people = Vec::new();
    for when in [
        json!({}),
        json!({}),
        json!({ "startedAt": "2015-01-01T00:00:00.000Z" }),
    ] {
        let patient = newcomer(&practice).await;
        let visit = with(there.visit(patient), when);
        let visit: Encounter = practice.insert(&visit).await.unwrap();
        let charge = json!({
            "facilityId": visit.facility_id, "encounterId": visit.id, "patientId": patient,
            "code": "99213", "display": "Office visit", "unitPriceCents": 500,
            "totalPriceCents": 500, "renderingProviderId": there.colleague,
            "serviceDate": "2026-12-27",
        });
        let charge: ChargeItem = practice.insert(&charge).await.unwrap();
        people.push((patient, visit.id, charge.id));
    }
    let [
        (patient, visit, charge),
        (other, theirs, another),
        (long_ago, _, old),
    ] = people[..]
    else {
        panic!("three people");
    };
    let mut payments = Vec::new();
    for whose in [vec![other, patient], vec![other]] {
        let payment = json!({
            "patientId": other, "source": "PATIENT", "method": "CASH", "status": "POSTED",
            "amountCents": 200, "receivedAt": "2026-12-27T09:00:00.000Z",
        });
        let payment: Payment = practice.insert(&payment).await.unwrap();
        for patient in whose {
            let part = json!({ "paymentId": payment.id, "patientId": patient, "amountCents": 100 });
            practice.insert::<PaymentAllocation>(&part).await.unwrap();
        }
        payments.push(payment.id);
    }
    let stranger = newcomer(&practice).await;
    practice.commit().await.unwrap();

    // To write down another reason for a visit is no move.
    let [uncharged] = known(&demo).await;
    let free = Filter::default().is("patientId", uncharged);
    let free = demo.rows::<Encounter>(&free).await.unwrap()[0].id;
    let clinician = demo.signed_in_as("clinician");
    for (address, change) in [
        (one::<Encounter>(free), json!({ "status": "CANCELLED" })),
        (one::<Encounter>(visit), json!({ "reasonText": "A cough" })),
        (one::<Encounter>(visit), json!({ "status": "IN_PROGRESS" })),
        (one::<Encounter>(theirs), json!({ "status": "CANCELLED" })),
        (one::<ChargeItem>(another), json!({ "status": "BILLED" })),
        (one::<Payment>(payments[1]), json!({ "status": "VOIDED" })),
        (one::<Payment>(payments[0]), json!({ "status": "VOIDED" })),
        (one::<ChargeItem>(charge), json!({ "status": "BILLED" })),
        (one::<ChargeItem>(old), json!({ "status": "VOIDED" })),
        (one::<Encounter>(visit), json!({ "reasonText": "A cold" })),
        (one::<Encounter>(visit), json!({ "status": "COMPLETED" })),
        (one::<ChargeItem>(charge), json!({ "status": "VOIDED" })),
    ] {
        let answer = clinician.patch(&address, &change).await;
        assert_eq!(answer.status, 200, "{answer}");
    }

    // An entry that says nothing more, or names a status that this version does not have, is about no move it knows.
    let practice = demo.open().await.unwrap();
    for metadata in [None, Some(json!({ "statusFrom": "FORGOTTEN" }))] {
        let entry = Entry {
            actor_type: "system".to_owned(),
            actor_id: "a-test".to_owned(),
            actor_display: None,
            action: "charge.updated".to_owned(),
            target_type: ChargeItem::NAME.to_owned(),
            target_id: Some(charge.to_string()),
            patient_id: Some(patient),
            encounter_id: None,
            facility_id: None,
            purpose_of_use: None,
            breakglass: false,
            outcome: Outcome::Success,
            source_ip: None,
            user_agent: None,
            metadata: metadata.and_then(|metadata| metadata.as_object().cloned()),
        };
        practice.record([&entry]).await.unwrap();
    }
    practice.commit().await.unwrap();

    let charges = json!([[charge, "OPEN"], [charge, "BILLED"]]);
    let paid = json!([[payments[0], "POSTED"]]);
    let first = json!([charges, [[visit, "PLANNED"], [visit, "IN_PROGRESS"]], paid]);
    let then = json!([charges, [[visit, "IN_PROGRESS"]], paid]);
    let of_old = json!([[[old, "OPEN"]], [], []]);
    let nothing = json!([[], [], []]);
    for (patient, expected) in [
        (patient, [first, then]),
        (long_ago, [of_old.clone(), of_old]),
        (uncharged, [nothing.clone(), nothing]),
    ] {
        let before = demo.trail().await.unwrap().len();
        let answer = clinician.get(&format!("/moved/{patient}")).await;
        assert_eq!(answer.json::<Value>().unwrap(), json!(expected));
        // They have opened the account, and have not seen an entry of the trail.
        assert_eq!(actions(&trail_since(&demo, before).await), ["chart.access"]);
    }
    let refused = clinician.get(&format!("/moved/{stranger}")).await;
    assert_eq!(refused.status, 404, "{refused}");
}

/// They were read for a number, and nobody has seen them. Opening the charts they are in is written down all the same.
#[tokio::test]
async fn what_nobody_is_shown_is_not_said_to_have_been_read() {
    let mut routes = over::<CareTeam>();
    let counted = Route::unlisted(Method::POST, "/CareTeam/{id}/counted", signed_in(counted));
    routes.push(counted);
    let demo = Demo::new(routes).await.unwrap();
    let [first, second] = known(&demo).await;
    let mut teams = Vec::new();
    for patient in [first, second, second] {
        let team = json!({ "patientId": patient });
        teams.push(demo.insert::<CareTeam>(&team).await.unwrap().id);
    }
    let before = demo.trail().await.unwrap().len();
    let clinician = demo.signed_in_as("clinician");
    let counted = format!("{}/counted", one::<CareTeam>(teams[0]));
    let answer = clinician.post(&counted, &()).await;
    assert_eq!(answer.json::<usize>().unwrap(), 3, "{answer}");

    let entries = trail_since(&demo, before).await;
    let expected = ["chart.access", "chart.access", "phi.read"];
    assert_eq!(actions(&entries), expected);
    let shown = json!([
        { "type": "CareTeam", "id": teams[0], "patientId": first },
        { "type": "Patient", "id": first, "patientId": first },
    ]);
    assert_eq!(noted(&entries[2], "targets"), &shown);
}

#[tokio::test]
async fn one_entry_says_everything_that_a_request_was_shown() {
    let mut routes = over::<CareTeam>();
    routes.push(Route::unlisted(
        Method::POST,
        "/CareTeam/{id}/nothing",
        signed_in(give_up),
    ));
    let demo = Demo::new(routes).await.unwrap();
    let [first, second] = known(&demo).await;
    let mut teams = Vec::new();
    for patient in [first, first, second] {
        teams.push(
            demo.insert::<CareTeam>(&json!({ "patientId": patient }))
                .await
                .unwrap()
                .id,
        );
    }
    let before = demo.trail().await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let answer = clinician.get(&all::<CareTeam>()).await;
    assert_eq!(rows::<CareTeam>(&answer).len(), 3);

    let entries = trail_since(&demo, before.len()).await;
    assert_eq!(
        actions(&entries),
        ["chart.access", "chart.access", "phi.read"]
    );
    let entry = &entries[2];
    let person = demo.principal("clinician");
    let expected = AuditEvent {
        tenant_id: demo.practice,
        actor_type: "user".to_owned(),
        actor_id: person.subject,
        actor_display: person.name,
        action: "phi.read".to_owned(),
        target_type: "Request".to_owned(),
        target_id: Some(answer.header("x-request-id").to_owned()),
        patient_id: None,
        encounter_id: None,
        facility_id: None,
        purpose_of_use: Some(person.purpose_of_use),
        breakglass: false,
        outcome: "success".to_owned(),
        source_ip: None,
        user_agent: None,
        metadata: Some(json!({
            "requestId": answer.header("x-request-id"),
            "method": "GET",
            "path": all::<CareTeam>(),
            "targets": [
                { "type": "CareTeam", "id": teams[0], "patientId": first },
                { "type": "CareTeam", "id": teams[1], "patientId": first },
                { "type": "CareTeam", "id": teams[2], "patientId": second },
            ],
            "targetCount": 3,
            "patientIds": [first, second],
        })),
        ..entry.clone()
    };
    assert_eq!(entry, &expected);

    // One chart alone is named in the column where a disclosure report looks for it.
    let before = before.len() + 3;
    clinician
        .get(&format!(
            "{}?patientId={first}&pageSize=1",
            all::<CareTeam>()
        ))
        .await;
    let entries = trail_since(&demo, before).await;
    let entry = entries.last().unwrap();
    assert_eq!(
        (entry.patient_id, noted(entry, "patientIds")),
        (Some(first), &Value::Null)
    );
    assert_eq!(noted(entry, "targetCount"), 1);

    // What was read was read, also when nothing came of the request.
    let before = before + entries.len();
    let answer = clinician
        .post(&format!("{}/nothing", one::<CareTeam>(teams[2])), &())
        .await;
    assert_eq!(answer.status, 409, "{answer}");
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["chart.access", "phi.read"]);
    assert_eq!(
        (entries[1].patient_id, &*entries[1].outcome),
        (Some(second), "success")
    );
}

/// Everything that nobody has filed yet, and what is in one chart.
async fn desk(caller: &mut Caller, Id(patient): Id) -> Result<Json<Value>, Problem> {
    let faxes = Filter::default().is("category", "FAX");
    let mut both = caller.all::<Document>(&faxes, &[]).await?.len();
    let theirs = Filter::default().is("patientId", patient);
    both += caller.all::<CareTeam>(&theirs, &[]).await?.len();
    told(both)
}

/// The whole index, twice.
async fn leaf_through(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    let mut seen = Vec::new();
    for _ in 0..2 {
        let mut index = caller.every_chart(Purpose::PatientIndex)?;
        seen.push(index.all::<Patient>(&Filter::default(), &[]).await?.len());
    }
    told(seen)
}

#[tokio::test]
async fn what_was_shown_is_counted_and_only_so_much_of_it_named() {
    let demo = Demo::new(vec![
        Route::unlisted(Method::GET, "/desk/{id}", signed_in(desk)),
        Route::unlisted(Method::GET, "/index", signed_in(leaf_through)),
    ])
    .await
    .unwrap();
    let [patient] = known(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let desk = format!("/desk/{patient}");

    // Nothing was shown. That somebody has looked into the chart is all there is to write down.
    let before = demo.trail().await.unwrap().len();
    assert_eq!(clinician.get(&desk).await.json::<usize>().unwrap(), 0);
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["chart.access"]);
    assert_eq!(entries[0].patient_id, Some(patient));

    // A row in nobody's chart does not make it unclear whose chart the others are in.
    demo.insert::<Document>(&fax()).await.unwrap();
    clinician.get(&desk).await;
    let entry = trail_since(&demo, before).await.pop().unwrap();
    assert_eq!(
        (entry.patient_id, noted(&entry, "patientIds")),
        (None, &Value::Null)
    );
    demo.insert::<CareTeam>(&json!({ "patientId": patient }))
        .await
        .unwrap();
    assert_eq!(clinician.get(&desk).await.json::<usize>().unwrap(), 2);
    let entry = trail_since(&demo, before).await.pop().unwrap();
    assert_eq!(
        (entry.patient_id, noted(&entry, "patientIds")),
        (Some(patient), &Value::Null)
    );

    known::<500>(&demo).await;
    let everybody = demo.rows::<Patient>(&Filter::default()).await.unwrap();
    let everybody = everybody.len();
    let seen: Vec<usize> = clinician.get("/index").await.json().unwrap();
    assert_eq!(seen, [everybody, everybody]);
    let entry = trail_since(&demo, before).await.pop().unwrap();
    for named in ["targets", "patientIds"] {
        assert_eq!(noted(&entry, named).as_array().unwrap().len(), 500);
    }
    // Everybody counts once, however often a route comes across them.
    assert_eq!(noted(&entry, "targetCount"), everybody);
    assert_eq!(noted(&entry, "truncated"), everybody - 500);
}

fn event(action: &'static str) -> Event {
    Event {
        action,
        target: "Bell",
        id: "1".to_owned(),
        chart: None,
        facility: None,
        metadata: json!({ "loud": true }),
    }
}

/// Says three things in three ways, and then works or does not.
async fn ring(caller: &mut Caller, works: bool) -> Result<Json<Value>, Problem> {
    caller.note(event("bell.rung"));
    caller.trail().note(event("bell.heard")).await?;
    caller.trail().note_failure(event("bell.missed")).await?;
    if works {
        return told("ding");
    }
    Err(caller.refuse(
        event("bell.refused"),
        Problem::forbidden("It is too early."),
    ))
}

/// A bell that cracks after everybody has heard it.
async fn crack(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    let why = Problem::internal("there was a bubble in the bronze");
    caller.trail().tell("the bell has cracked", &why);
    told("ding")
}

#[tokio::test]
async fn what_goes_wrong_after_the_answer_can_still_be_told_to_the_operator() {
    let demo = Demo::new(vec![Route::unlisted(
        Method::POST,
        "/crack",
        signed_in(crack),
    )])
    .await
    .unwrap();
    let answer = demo.signed_in_as("clinician").post("/crack", &()).await;
    assert_eq!(
        (answer.status, answer.text().contains("bronze")),
        (200, false)
    );
    let line = format!(
        "{} /crack: the bell has cracked: ",
        answer.header("x-request-id")
    );
    let log = demo.log();
    let told = log.iter().find(|told| told.starts_with(&line));
    assert!(
        told.unwrap()
            .ends_with(": there was a bubble in the bronze"),
        "{log:?}"
    );
}

async fn ring_well(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    ring(caller, true).await
}

async fn ring_badly(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    ring(caller, false).await
}

async fn ring_the_only_one(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    caller.note(Event {
        id: String::new(),
        ..event("bell.rung")
    });
    told("ding")
}

#[tokio::test]
async fn an_event_about_the_only_one_of_its_kind_does_not_say_which() {
    let route = Route::unlisted(Method::POST, "/only", signed_in(ring_the_only_one));
    let demo = Demo::new(vec![route]).await.unwrap();
    let before = demo.trail().await.unwrap().len();
    let answer = demo.signed_in_as("clinician").post("/only", &()).await;
    assert_eq!(answer.status, 200);
    let entry = trail_since(&demo, before).await.pop().unwrap();
    assert_eq!(
        (entry.target_type.as_str(), entry.target_id),
        ("Bell", None)
    );
}

#[tokio::test]
async fn an_event_is_written_down_with_what_it_is_about_or_by_itself() {
    let demo = Demo::new(vec![
        Route::unlisted(Method::POST, "/well", signed_in(ring_well)),
        Route::unlisted(Method::POST, "/badly", signed_in(ring_badly)),
    ])
    .await
    .unwrap();
    let clinician = demo.signed_in_as("clinician");
    let before = demo.trail().await.unwrap().len();
    assert_eq!(clinician.post("/well", &()).await.status, 200);
    let entries = trail_since(&demo, before).await;
    assert_eq!(
        actions(&entries),
        ["bell.heard", "bell.missed", "bell.rung"]
    );
    let outcomes: Vec<_> = entries.iter().map(|entry| entry.outcome.as_str()).collect();
    assert_eq!(outcomes, ["success", "failure", "success"]);
    assert!(entries.iter().all(|entry| noted(entry, "loud") == true));
    assert!(entries.iter().all(|entry| noted(entry, "path") == "/well"));

    // What did not happen is not written down. What was refused is, and what others heard already.
    let before = demo.trail().await.unwrap().len();
    let refused = clinician.post("/badly", &()).await;
    assert_eq!(
        (refused.status, &*refused.problem().unwrap().detail),
        (403, "It is too early.")
    );
    let entries = trail_since(&demo, before).await;
    assert_eq!(
        actions(&entries),
        ["bell.heard", "bell.missed", "bell.refused"]
    );
    assert_eq!(entries[2].outcome, "failure");
    assert_eq!(noted(&entries[2], "roles"), &json!(["clinician"]));
}

#[tokio::test]
async fn the_trail_of_a_practice_is_one_chain_whoever_writes_at_the_same_time() {
    let demo = Demo::new(over::<CareTeam>()).await.unwrap();
    let [patient] = known(&demo).await;
    let other = testing::practice(&demo.database).await.unwrap();
    let elsewhere = demo.database.practice(other).await.unwrap();
    let there = newcomer(&elsewhere).await;
    elsewhere.commit().await.unwrap();
    let theirs = demo.signed_in(Principal {
        practice: other,
        facilities: Vec::new(),
        ..demo.principal("clinician")
    });
    let clinician = demo.signed_in_as("clinician");
    let path = all::<CareTeam>();
    let (here, elsewhere) = (
        json!({ "patientId": patient }),
        json!({ "patientId": there }),
    );
    let answers = tokio::join!(
        clinician.post(&path, &here),
        clinician.post(&path, &here),
        clinician.get(&path),
        clinician.post(&path, &here),
        clinician.get(&path),
        theirs.post(&path, &elsewhere),
        theirs.post(&path, &elsewhere),
    );
    let answers = [answers.0, answers.1, answers.3, answers.5, answers.6];
    assert!(
        answers.iter().all(|answer| answer.status == 200),
        "{answers:?}"
    );

    let trail = demo.trail().await.unwrap();
    let tail = verify(&trail, None).unwrap().unwrap();
    assert_eq!(usize::try_from(tail.seq).unwrap(), trail.len());
    let practice = demo.database.practice(other).await.unwrap();
    let theirs: Vec<AuditEvent> = practice
        .list(&Filter::default(), &[Order::Rising("seq")], 0..99)
        .await
        .unwrap();
    assert_eq!(
        (theirs.len(), theirs[0].seq, theirs[0].prev_hash.as_str()),
        (2, 1, GENESIS)
    );
    verify(&theirs, None).unwrap();
    assert!(theirs.iter().all(|entry| entry.tenant_id == other));
}

/// The answer is decided by then. Taking it back would lose what was read as well as the entry.
#[tokio::test]
async fn a_reading_that_cannot_be_written_down_is_in_the_log() {
    let demo = Demo::new(over::<Facility>()).await.unwrap();
    let nameless = Principal {
        subject: "\u{0}".to_owned(),
        ..demo.principal("clinician")
    };
    let before = demo.trail().await.unwrap().len();
    let answer = demo.signed_in(nameless).get(&all::<Facility>()).await;
    assert_eq!(rows::<Facility>(&answer).len(), 2);
    assert_eq!(trail_since(&demo, before).await, []);
    let line = format!(
        "{} what was read was not written down: ",
        answer.header("x-request-id")
    );
    assert!(
        demo.log().iter().any(|told| told.starts_with(&line)),
        "{:?}",
        demo.log()
    );
}

async fn entries(
    caller: &mut Caller,
    Query(paging): Query<openrunic_api_core::Paging>,
) -> Result<Json<Page<Value>>, Problem> {
    let newest = [Order::Falling("seq")];
    let page = caller
        .audit_log()?
        .list(&Filter::default(), &newest, paging)
        .await?;
    Ok(Json(page.map(
        |entry| json!({ "id": entry.id, "facility": entry.facility_id }),
    )))
}

async fn entry(caller: &mut Caller, Id(id): Id) -> Result<Json<Value>, Problem> {
    told(caller.audit_log()?.read(id).await?)
}

async fn check(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    let chain = caller.audit_log()?.chain(0..10_000).await?;
    let tail = verify(&chain, None).map_err(|broken| Problem::conflict(format!("{broken:?}")))?;
    told(tail.map(|tail| tail.seq))
}

#[tokio::test]
async fn the_trail_can_be_read_by_whoever_may_and_written_by_nobody() {
    let mut routes = over::<Encounter>();
    routes.extend([
        Route::unlisted(Method::GET, "/audit", signed_in(entries)),
        Route::unlisted(Method::GET, "/audit/{id}", signed_in(entry)),
        Route::unlisted(Method::GET, "/audit/chain", signed_in(check)),
    ]);
    let demo = Demo::new(routes).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let [patient] = known(&demo).await;
    let admin = demo.signed_in_as("admin");
    let visit = |site| with(there.visit(patient), json!({ "facilityId": site }));
    for site in [there.here, there.elsewhere] {
        assert_eq!(
            admin.post(&all::<Encounter>(), &visit(site)).await.status,
            200
        );
    }
    let trail = demo.trail().await.unwrap();
    let [.., here, elsewhere] = trail.as_slice() else {
        panic!("nothing was written down");
    };
    assert_eq!(
        (here.facility_id, elsewhere.facility_id),
        (Some(there.here), Some(there.elsewhere))
    );

    // Whoever may is there to find out who had no reason to open a chart, so they need none.
    let auditor = Principal {
        facilities: vec![there.here],
        ..demo.principal("auditor")
    };
    let auditor = demo.signed_in(auditor);
    let page: Page<Value> = auditor.get("/audit?pageSize=1").await.json().unwrap();
    let within_reach = |entry: &&AuditEvent| entry.facility_id != Some(there.elsewhere);
    assert_eq!(
        page.page.total,
        trail.iter().filter(within_reach).count() as u64
    );
    assert_eq!(page[0]["id"], json!(here.id));
    let path = |entry: &AuditEvent| format!("/audit/{}", entry.id);
    assert_eq!(
        auditor.get(&path(here)).await.json::<AuditEvent>().unwrap(),
        *here
    );
    let refused = auditor.get(&path(elsewhere)).await;
    assert_eq!(
        (refused.status, &*refused.problem().unwrap().detail),
        (404, "No such audit event.")
    );
    let unknown = auditor.get(&format!("/audit/{}", Uuid::now_v7())).await;
    assert_eq!(unknown.status, 404);
    assert_eq!(admin.get(&path(elsewhere)).await.status, 200);

    // Leaving out what they cannot see would look as if somebody had taken it away.
    let written = demo.trail().await.unwrap().len();
    assert_eq!(
        auditor.get("/audit/chain").await.json::<usize>().unwrap(),
        written
    );

    // Reading the trail is a reading like any other.
    let entries = trail_since(&demo, trail.len()).await;
    let first = &entries[0];
    assert_eq!(
        (first.action.as_str(), noted(first, "targetCount")),
        ("phi.read", &json!(1))
    );
    assert_eq!(noted(first, "targets")[0]["type"], "AuditEvent");
    assert_eq!(noted(first, "targets")[0]["patientId"], json!(patient));

    let clinician = demo.signed_in_as("clinician");
    for path in ["/audit", "/audit/chain", &path(here)] {
        let refused = clinician.get(path).await;
        let detail = "This role does not hold the audit.read permission.";
        assert_eq!(
            (refused.status, &*refused.problem().unwrap().detail),
            (403, detail)
        );
    }
}

async fn parts(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    let mut log = caller.audit_log()?;
    let mut parts = Vec::new();
    let mut part = log.chain(0..2).await?;
    while let Some(last) = part.last() {
        let next = log.chain_after(last.seq, 2).await?;
        parts.push(part);
        part = next;
    }
    told(parts)
}

/// One after the other the parts are the whole trail, whatever site an entry is about.
#[tokio::test]
async fn a_long_trail_is_read_in_parts() {
    let mut routes = over::<Encounter>();
    routes.push(Route::unlisted(
        Method::GET,
        "/audit/parts",
        signed_in(parts),
    ));
    let demo = Demo::new(routes).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let [patient] = known(&demo).await;
    let visit = with(
        there.visit(patient),
        json!({ "facilityId": there.elsewhere }),
    );
    let admin = demo.signed_in_as("admin");
    assert_eq!(admin.post(&all::<Encounter>(), &visit).await.status, 200);
    let trail = demo.trail().await.unwrap();
    let elsewhere = |entry: &AuditEvent| entry.facility_id == Some(there.elsewhere);
    assert!(trail.iter().any(elsewhere));
    let auditor = demo.signed_in(Principal {
        facilities: vec![there.here],
        ..demo.principal("auditor")
    });
    let parts: Vec<Vec<AuditEvent>> = auditor.get("/audit/parts").await.json().unwrap();
    assert_eq!(parts.len(), trail.len().div_ceil(2));
    assert_eq!(parts.concat(), trail);
}

async fn index(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    of_everybody(caller, Purpose::PatientIndex).await
}

async fn schedule(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    of_everybody(caller, Purpose::Schedule).await
}

async fn emergency(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    of_everybody(caller, Purpose::Emergency).await
}

async fn number(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    of_everybody(caller, Purpose::WholePractice).await
}

async fn export(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    of_everybody(caller, Purpose::Export).await
}

async fn of_everybody(caller: &mut Caller, purpose: Purpose) -> Result<Json<Value>, Problem> {
    let mut everybody = caller.every_chart(purpose)?;
    let paging = Paging {
        page_size: 1,
        ..Paging::default()
    };
    let page = everybody
        .list::<Encounter>(&Filter::default(), &[], paging)
        .await?;
    let one = everybody.find::<Encounter>(page[0].id).await?;
    let all = everybody.all::<Encounter>(&Filter::default(), &[]).await?;
    told((page.page.total, one.is_some(), all.len()))
}

#[tokio::test]
async fn a_list_of_everybody_has_a_purpose_that_somebody_may_have() {
    let mut routes = over::<Encounter>();
    routes.extend([
        Route::unlisted(Method::GET, "/purpose/patient.read", signed_in(index)),
        Route::unlisted(
            Method::GET,
            "/purpose/appointment.read",
            signed_in(schedule),
        ),
        Route::unlisted(
            Method::GET,
            "/purpose/patient.breakGlass",
            signed_in(emergency),
        ),
        Route::unlisted(Method::GET, "/purpose/facility.all", signed_in(number)),
        Route::unlisted(
            Method::GET,
            "/purpose/facility.all/export",
            signed_in(export),
        ),
    ]);
    let demo = Demo::new(routes).await.unwrap();
    let there = Somewhere::of(&demo).await;
    // Nobody looks after this one, because all of it was years ago.
    let practice = demo.open().await.unwrap();
    let stranger = newcomer(&practice).await;
    let old = json!({ "startedAt": "2001-02-03T04:05:06.000Z" });
    let old: Encounter = practice
        .insert(&with(there.visit(stranger), old))
        .await
        .unwrap();
    practice.commit().await.unwrap();
    let here = Filter::default().is("facilityId", there.here);
    let here = demo.rows::<Encounter>(&here).await.unwrap().len();

    for (role, allowed) in [
        (
            "clinician",
            ["patient.read", "appointment.read", "patient.breakGlass"].as_slice(),
        ),
        ("biller", &["patient.read", "appointment.read"]),
        ("auditor", &[]),
        (
            "admin",
            &[
                "patient.read",
                "appointment.read",
                "patient.breakGlass",
                "facility.all",
            ],
        ),
    ] {
        let person = Principal {
            facilities: vec![there.here],
            ..demo.principal(role)
        };
        let person = demo.signed_in(person);
        assert_eq!(
            person.get(&one::<Encounter>(old.id)).await.status,
            404,
            "{role}"
        );
        for purpose in [
            "patient.read",
            "appointment.read",
            "patient.breakGlass",
            "facility.all",
        ] {
            let answer = person.get(&format!("/purpose/{purpose}")).await;
            if allowed.contains(&purpose) {
                assert_eq!(
                    answer.json::<Value>().unwrap(),
                    json!([here, true, here]),
                    "{role}"
                );
                continue;
            }
            let detail = format!("This role does not hold the {purpose} permission.");
            assert_eq!(
                (answer.status, answer.problem().unwrap().detail),
                (403, detail),
                "{role}"
            );
        }
    }
    assert_eq!(
        demo.signed_in_as("admin")
            .get("/purpose/facility.all/export")
            .await
            .status,
        200
    );
    assert_eq!(
        demo.signed_in_as("biller")
            .get("/purpose/facility.all/export")
            .await
            .status,
        403
    );
}

async fn how_many(caller: &mut Caller, Id(site): Id) -> Result<Json<Value>, Problem> {
    let there = Filter::default().is("facilityId", site);
    let mut everybody = caller.every_chart(Purpose::Schedule)?;
    told(everybody.count::<Encounter>(&there).await?)
}

#[tokio::test]
async fn a_number_is_not_a_reading() {
    let route = Route::unlisted(Method::GET, "/visits/{id}", signed_in(how_many));
    let demo = Demo::new(vec![route]).await.unwrap();
    let there = Somewhere::of(&demo).await;
    let clinician = Principal {
        facilities: vec![there.here],
        ..demo.principal("clinician")
    };
    let clinician = demo.signed_in(clinician);
    let here = Filter::default().is("facilityId", there.here);
    let here = demo.rows::<Encounter>(&here).await.unwrap().len();
    let before = demo.trail().await.unwrap().len();

    let counted = clinician.get(&format!("/visits/{}", there.here)).await;
    assert_eq!(counted.json::<usize>().unwrap(), here);
    assert!(here > 0);
    assert_eq!(trail_since(&demo, before).await, []);

    // It is about the same rows as a list would be.
    let refused = clinician.get(&format!("/visits/{}", there.elsewhere)).await;
    assert_eq!(refused.status, 403, "{refused}");
}

async fn ask_nicely(caller: &mut Caller) -> Result<Json<Value>, Problem> {
    let may = caller.may(Permission::ClaimRead);
    caller.needs(Permission::AppointmentWrite)?;
    let user = caller.user().await?;
    told((
        may,
        user,
        caller.permissions().len(),
        caller.principal().name.clone(),
    ))
}

#[tokio::test]
async fn a_route_can_ask_what_somebody_may_do() {
    let route = Route::unlisted(
        Method::GET,
        "/ask",
        needs(Permission::PatientRead, ask_nicely),
    );
    let demo = Demo::new(vec![route]).await.unwrap();
    let desk = demo.signed_in_as("front-desk");
    let answer: Value = desk.get("/ask").await.json().unwrap();
    let permissions = demo.principal("front-desk").permissions().len();
    assert_eq!(
        answer,
        json!([false, desk.user, permissions, "Fronta Deskly"])
    );

    let before = demo.trail().await.unwrap().len();
    let refused = demo.signed_in_as("biller").get("/ask").await;
    let detail = "This role does not hold the appointment.write permission.";
    assert_eq!(
        (refused.status, &*refused.problem().unwrap().detail),
        (403, detail)
    );
    // A patient and a program can hold a role as well, and are no members of staff.
    let program = Principal {
        actor: Actor::Service,
        ..demo.principal("front-desk")
    };
    let patient = Principal {
        own_chart: Some(Uuid::now_v7()),
        ..demo.principal("front-desk")
    };
    for nobody in [program, patient] {
        let refused = demo.signed_in(nobody).get("/ask").await;
        let detail = "This has to be done by a member of staff.";
        let problem = refused.problem().unwrap();
        assert_eq!((refused.status, &*problem.detail), (403, detail));
        assert_eq!(problem.reason.as_deref(), Some("not-staff"));
    }
    // A sign-in server can send a number that it made up itself, or a word. Nobody here has it, so nobody can be asked
    // about what stands under it.
    for made_up in [Uuid::now_v7().to_string(), "nightly".to_owned()] {
        let stranger = Principal {
            subject: made_up,
            ..demo.principal("front-desk")
        };
        let refused = demo.signed_in(stranger).get("/ask").await;
        let detail = "This practice has no member of staff with the number that you have signed in with, so nothing can \
            be signed or written in your name.";
        let problem = refused.problem().unwrap();
        assert_eq!((refused.status, &*problem.detail), (403, detail));
        assert_eq!(problem.reason.as_deref(), Some("unknown-user"));
    }
    let entries = trail_since(&demo, before).await;
    assert_eq!(actions(&entries), ["authorisation.denied"; 5]);
    assert_eq!(noted(&entries[0], "permission"), "appointment.write");
    let reasons: Vec<&Value> = entries[1..]
        .iter()
        .map(|entry| noted(entry, "reason"))
        .collect();
    assert_eq!(
        reasons,
        ["not-staff", "not-staff", "unknown-user", "unknown-user"]
    );
}
