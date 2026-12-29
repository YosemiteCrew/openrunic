//! What becomes of a document from when it comes in.

use futures_util::future::{join, join_all};
use openrunic_api_core::{
    Kind,
    testing::{Answered, Person},
};
use openrunic_api_inbox::{documents::DocumentAnswer, path};
use openrunic_database::tables::registration::{Document, DocumentStatus};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    colleague, document, entries, filled, finds, has_to_do_with, her_visit, just, listed,
    new_document, newcomer, noted, practice, program, refused, row, rows, sorts, testina, text,
    told, with, wrong,
};

#[tokio::test]
async fn a_list_finds_what_was_asked_for_and_sorts_it() {
    let demo = practice().await;
    let (testina, visit) = (testina(&demo).await, her_visit(&demo).await);
    let digest = "ab".repeat(32);
    for except in [
        json!({ "source": "FAX", "title": "Discharge letter" }),
        json!({ "category": "18748-4", "title": "X-ray of the chest", "sha256": digest }),
        json!({ "patientId": testina, "receivedAt": "2026-08-15T10:19:59.999Z" }),
        json!({ "patientId": testina, "encounterId": visit, "status": "SUPERSEDED" }),
    ] {
        document(&demo, except).await;
    }
    let rows = rows::<Document>(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let list = path::DOCUMENTS;
    for (parameter, value) in [
        ("patientId", testina.to_string()),
        ("encounterId", visit.to_string()),
        ("status", "FILED".to_owned()),
        ("category", "18748-4".to_owned()),
        ("source", "FAX".to_owned()),
        ("sha256", digest),
    ] {
        let question = format!("{list}?{parameter}={value}");
        finds(&clinician, &question, &rows, |row| row[parameter] == *value).await;
    }
    // Two of the demo practice came in at these moments. The first is in the window, the last is not.
    let (from, to) = ("2026-08-15T10:20:00.000Z", "2026-08-17T05:20:00.000Z");
    let question = format!("{list}?from={from}&to={to}");
    let in_between = |row: &Value| (from..to).contains(&row["receivedAt"].as_str().unwrap());
    finds(&clinician, &question, &rows, in_between).await;

    for column in ["receivedAt", "title", "createdAt"] {
        sorts(&clinician, list, column, &rows, text(column)).await;
    }
    // Unless somebody asks for something else, what has waited for the longest is at the top.
    let usual = listed(&clinician.get(list).await);
    let oldest_first = format!("{list}?sort=receivedAt&order=asc");
    assert_eq!(usual, listed(&clinician.get(&oldest_first).await));
}

#[tokio::test]
async fn a_new_document_waits_in_the_inbox_unless_something_else_is_said() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let new = new_document();
    let before = Instant::now();
    let answer = clinician.post(path::DOCUMENTS, &new).await;
    let made: DocumentAnswer = told(&answer, 201);
    assert_eq!(answer.header("location"), path::document(made.id));
    // The database says when it came in, and its clock is not quite the one here.
    let apart = made.received_at.as_second() - before.as_second();
    assert!(apart.abs() < 60, "{apart} seconds");
    let usual = json!({
        "id": made.id,
        "source": "UPLOAD",
        "status": "INBOX",
        "sensitivityClass": "NORMAL",
        "receivedAt": made.received_at,
        "createdAt": made.created_at,
        "updatedAt": made.updated_at,
    });
    assert_eq!(filled(&made), with(new, usual));

    let everything = json!({
        "patientId": testina(&demo).await,
        "encounterId": her_visit(&demo).await,
        "source": "SCAN",
        "status": "FILED",
        "sensitivityClass": "VERY_RESTRICTED",
        "receivedAt": "2026-08-16T07:30:00.000Z",
        "expiresAt": "2027-08-16T07:30:00.000Z",
    });
    let everything = with(new_document(), everything);
    let made = clinician.post(path::DOCUMENTS, &everything).await;
    let made: DocumentAnswer = told(&made, 201);
    let marks = json!({
        "id": made.id,
        "createdAt": made.created_at,
        "updatedAt": made.updated_at,
    });
    assert_eq!(filled(&made), with(everything.clone(), marks));
    let read = clinician.get(&path::document(made.id)).await;
    assert_eq!(told::<DocumentAnswer>(&read, 200), made);

    // Every field of it is named as set, those it left empty as well.
    let fields = [
        "patientId",
        "encounterId",
        "category",
        "title",
        "storageKey",
        "contentType",
        "sha256",
        "byteSize",
        "source",
        "status",
        "sensitivityClass",
        "receivedAt",
        "filedAt",
        "filedById",
        "supersededById",
        "errorReason",
        "expiresAt",
    ];
    let expected = json!({
        "table": "Document",
        "id": made.id,
        "chart": everything["patientId"],
        "visit": everything["encounterId"],
        "by": clinician.user,
        "noted": { "category": "11488-4", "status": "FILED", "fields": fields },
    });
    assert_eq!(noted(&demo, "document.created").await, expected);
}

#[tokio::test]
async fn a_document_that_cannot_be_right_is_refused_with_a_reason() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let digest = "sha256: Invalid string: must match pattern /^[0-9a-f]{64}$/";
    for (except, expected) in [
        // Written in another way the same bytes would not be recognised.
        (json!({ "sha256": "AB".repeat(32) }), digest),
        (json!({ "sha256": "ab".repeat(31) }), digest),
        (
            json!({ "byteSize": 0 }),
            "byteSize: Too small: expected number to be >0",
        ),
        (
            json!({ "title": "" }),
            "title: Too small: expected string to have >=1 characters",
        ),
        (
            json!({ "title": "t".repeat(257) }),
            "title: Too big: expected string to have <=256 characters",
        ),
        (
            json!({ "category": "c".repeat(65) }),
            "category: Too big: expected string to have <=64 characters",
        ),
        (
            json!({ "storageKey": "k".repeat(1025) }),
            "storageKey: Too big: expected string to have <=1024 characters",
        ),
        (
            json!({ "contentType": "t".repeat(129) }),
            "contentType: Too big: expected string to have <=128 characters",
        ),
        // Who filed it is not something to say about oneself or anybody else.
        (
            json!({ "filedById": clinician.user }),
            ": Unrecognized key: \"filedById\"",
        ),
    ] {
        let answer = clinician
            .post(path::DOCUMENTS, &with(new_document(), except))
            .await;
        assert_eq!(wrong(&answer), [expected]);
    }
    // More bytes than the column has room for are refused as well, and not only by the database.
    let too_many = json!({ "byteSize": 2_147_483_648_i64 });
    let answer = clinician
        .post(path::DOCUMENTS, &with(new_document(), too_many))
        .await;
    assert!(wrong(&answer)[0].starts_with("byteSize: "), "{answer}");
}

#[tokio::test]
async fn a_document_is_corrected_without_touching_the_rest() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let waiting = document(&demo, json!({ "source": "FAX" })).await;
    let address = path::document(waiting.id);
    let correction = json!({
        "patientId": testina(&demo).await,
        "encounterId": her_visit(&demo).await,
        "category": "18842-5",
        "title": "Discharge letter",
        "sensitivityClass": "RESTRICTED",
        "expiresAt": "2027-08-16T07:30:00.000Z",
    });
    let corrected: DocumentAnswer = told(&clinician.patch(&address, &correction).await, 200);
    let marks = json!({ "updatedAt": corrected.updated_at });
    let expected = with(
        with(filled(&DocumentAnswer::from(waiting)), correction.clone()),
        marks,
    );
    assert_eq!(filled(&corrected), expected);
    assert_eq!(corrected.status, DocumentStatus::Inbox);
    let entry = json!({
        "table": "Document",
        "id": corrected.id,
        "chart": correction["patientId"],
        "visit": correction["encounterId"],
        "by": clinician.user,
        "noted": {
            "category": "18842-5",
            "fields": [
                "patientId", "encounterId", "category", "title", "sensitivityClass", "expiresAt",
            ],
        },
    });
    assert_eq!(noted(&demo, "document.updated").await, entry);

    let later = json!({ "expiresAt": "2028-08-16T07:30:00.000Z" });
    let extended: DocumentAnswer = told(&clinician.patch(&address, &later).await, 200);
    let marks = json!({ "updatedAt": extended.updated_at });
    assert_eq!(filled(&extended), with(with(expected, later), marks));

    // What it is about its bytes, and where it stands, is not something to correct.
    for (change, expected) in [
        (json!({}), ": the patch must change at least one field"),
        (
            json!({ "title": "Mine", "status": "FILED" }),
            ": Unrecognized key: \"status\"",
        ),
        (
            json!({ "title": "Mine", "sha256": "0".repeat(64) }),
            ": Unrecognized key: \"sha256\"",
        ),
    ] {
        assert_eq!(wrong(&clinician.patch(&address, &change).await), [expected]);
    }
    assert_eq!(
        DocumentAnswer::from(row::<Document>(&demo, extended.id).await),
        extended
    );
}

#[tokio::test]
async fn a_document_is_filed_once_and_it_says_by_whom() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let testina = testina(&demo).await;
    let known = document(&demo, json!({ "patientId": testina })).await;
    let before = Instant::now();
    let filed = just(&clinician, &path::file_document(known.id)).await;
    let filed: DocumentAnswer = told(&filed, 200);
    assert!((before..=Instant::now()).contains(&filed.filed_at.unwrap()));
    let done = json!({
        "status": "FILED",
        "filedAt": filed.filed_at,
        "filedById": clinician.user,
        "updatedAt": filed.updated_at,
    });
    assert_eq!(
        filled(&filed),
        with(filled(&DocumentAnswer::from(known)), done)
    );
    let entry = json!({
        "table": "Document",
        "id": filed.id,
        "chart": testina,
        "visit": null,
        "by": clinician.user,
        "noted": {
            "category": "11488-4",
            "fields": ["status", "filedAt", "filedById", "patientId"],
            "statusFrom": "INBOX",
            "statusTo": "FILED",
        },
    });
    assert_eq!(noted(&demo, "document.updated").await, entry);

    let colleague = colleague(&demo).await;
    has_to_do_with(&demo, &colleague, testina).await;
    let again = just(&colleague, &path::file_document(filed.id)).await;
    let expected = "A document in FILED cannot move to FILED. It can move to: ENTERED_IN_ERROR, \
        SUPERSEDED.";
    assert_eq!(refused(&again, 409), expected);
    assert_eq!(again.problem().unwrap().kind, Kind::InvalidTransition);
    assert_eq!(
        DocumentAnswer::from(row::<Document>(&demo, filed.id).await),
        filed
    );
}

#[tokio::test]
async fn a_document_is_filed_into_a_chart_or_not_at_all() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let waiting = document(&demo, json!({})).await;
    let address = path::file_document(waiting.id);
    let nowhere = clinician.post(&address, &json!({ "title": "Mine" })).await;
    let expected = "Filing needs a chart: name a patient, or the document must already carry one.";
    assert_eq!(refused(&nowhere, 409), expected);
    assert_eq!(row::<Document>(&demo, waiting.id).await, waiting);

    // Whoever files it sees what is wrong with it, and says so in the same breath.
    let filing = json!({
        "patientId": testina(&demo).await,
        "encounterId": her_visit(&demo).await,
        "category": "18842-5",
        "title": "Discharge letter",
        "sensitivityClass": "RESTRICTED",
    });
    let filed: DocumentAnswer = told(&clinician.post(&address, &filing).await, 200);
    let done = json!({
        "status": "FILED",
        "filedAt": filed.filed_at,
        "filedById": clinician.user,
        "updatedAt": filed.updated_at,
    });
    let expected = with(with(filled(&DocumentAnswer::from(waiting)), filing), done);
    assert_eq!(filled(&filed), expected);

    // A chart that is named counts more than the one it was in.
    let newcomer = newcomer(&demo).await;
    let elsewhere = document(&demo, json!({ "patientId": testina(&demo).await })).await;
    let into = json!({ "patientId": newcomer });
    let filed = clinician
        .post(&path::file_document(elsewhere.id), &into)
        .await;
    assert_eq!(
        told::<DocumentAnswer>(&filed, 200).patient_id,
        Some(newcomer)
    );

    // Nobody has looked at what a program files.
    let waiting = document(&demo, json!({})).await;
    let answer = program(&demo)
        .post(&path::file_document(waiting.id), &into)
        .await;
    assert_eq!(
        refused(&answer, 403),
        "This has to be done by a member of staff."
    );
    assert_eq!(row::<Document>(&demo, waiting.id).await, waiting);
}

/// A visit belongs to one patient, so it does not go along into the chart of another.
#[tokio::test]
async fn a_document_that_goes_into_another_chart_leaves_the_visit_behind() {
    let demo = practice().await;
    let clinician = colleague(&demo).await;
    let (testina, newcomer) = (testina(&demo).await, newcomer(&demo).await);
    for patient in [testina, newcomer] {
        has_to_do_with(&demo, &clinician, patient).await;
    }
    let visit = her_visit(&demo).await;
    let hers = json!({ "patientId": testina, "encounterId": visit });
    let into = json!({ "patientId": newcomer });
    let place = |document: &DocumentAnswer| (document.patient_id, document.encounter_id);

    let faxed = document(&demo, hers.clone()).await;
    let address = path::file_document(faxed.id);
    // That was her visit and nobody else's.
    let wrong_visit = with(into.clone(), json!({ "encounterId": visit }));
    let refused = clinician.post(&address, &wrong_visit).await;
    assert_eq!(wrong(&refused), ["encounterId: there is no such record"]);
    assert_eq!(row::<Document>(&demo, faxed.id).await, faxed);
    let filed: DocumentAnswer = told(&clinician.post(&address, &into).await, 200);
    assert_eq!(place(&filed), (Some(newcomer), None));
    let fields = &noted(&demo, "document.updated").await["noted"]["fields"];
    assert!(fields.as_array().unwrap().contains(&json!("encounterId")));

    let filed = document(&demo, with(hers.clone(), json!({ "status": "FILED" }))).await;
    let address = path::document(filed.id);
    let same = json!({ "patientId": testina, "title": "Letter" });
    let named: DocumentAnswer = told(&clinician.patch(&address, &same).await, 200);
    assert_eq!(place(&named), (Some(testina), Some(visit)));
    let moved: DocumentAnswer = told(&clinician.patch(&address, &into).await, 200);
    assert_eq!(place(&moved), (Some(newcomer), None));

    // Whoever names the visit of the patient whose it is now says so in the same breath.
    let faxed = document(&demo, into.clone()).await;
    let filed = clinician.post(&path::file_document(faxed.id), &hers).await;
    let filed: DocumentAnswer = told(&filed, 200);
    assert_eq!(place(&filed), (Some(testina), Some(visit)));

    // One that came with a visit and without a patient is from that visit, or it is not from this patient.
    let faxed = document(&demo, json!({ "encounterId": visit })).await;
    let address = path::file_document(faxed.id);
    let refused = clinician.post(&address, &into).await;
    assert_eq!(wrong(&refused), ["encounterId: there is no such record"]);
    let change = clinician.patch(&path::document(faxed.id), &into).await;
    assert_eq!(wrong(&change), ["encounterId: there is no such record"]);
    assert_eq!(row::<Document>(&demo, faxed.id).await, faxed);
    let into = json!({ "patientId": testina });
    let filed: DocumentAnswer = told(&clinician.post(&address, &into).await, 200);
    assert_eq!(place(&filed), (Some(testina), Some(visit)));
}

#[tokio::test]
async fn a_document_is_replaced_by_another_one_that_is_there() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let older = document(&demo, json!({ "patientId": testina(&demo).await })).await;
    let newer = document(&demo, json!({})).await.id;
    let replaced_by = async |newer: Uuid| {
        let newer = json!({ "supersededById": newer });
        clinician
            .post(&path::supersede_document(older.id), &newer)
            .await
    };
    assert_eq!(
        refused(&replaced_by(Uuid::now_v7()).await, 404),
        "No such document."
    );
    let by_itself = replaced_by(older.id).await;
    assert_eq!(
        wrong(&by_itself),
        ["supersededById: must name a different document"]
    );
    assert_eq!(
        refused(&by_itself, 422),
        "A document cannot supersede itself."
    );
    let by_nothing = just(&clinician, &path::supersede_document(older.id)).await;
    let missing = "supersededById: Invalid input: expected string, received undefined";
    assert_eq!(wrong(&by_nothing), [missing]);
    assert_eq!(row::<Document>(&demo, older.id).await, older);

    let replaced: DocumentAnswer = told(&replaced_by(newer).await, 200);
    let done = json!({
        "status": "SUPERSEDED",
        "supersededById": newer,
        "updatedAt": replaced.updated_at,
    });
    let expected = with(filled(&DocumentAnswer::from(older)), done);
    assert_eq!(filled(&replaced), expected);
    let entry = noted(&demo, "document.updated").await;
    assert_eq!(
        entry["noted"]["fields"],
        json!(["status", "supersededById"])
    );
    assert_eq!(entry["noted"]["statusTo"], "SUPERSEDED");
}

#[tokio::test]
async fn a_document_is_rejected_with_a_reason() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let waiting = document(&demo, json!({})).await;
    let address = path::reject_document(waiting.id);
    let missing = "reason: Invalid input: expected string, received undefined";
    assert_eq!(wrong(&just(&clinician, &address).await), [missing]);
    for (reason, expected) in [
        (
            String::new(),
            "reason: Too small: expected string to have >=1 characters",
        ),
        (
            "r".repeat(501),
            "reason: Too big: expected string to have <=500 characters",
        ),
    ] {
        let answer = clinician.post(&address, &json!({ "reason": reason })).await;
        assert_eq!(wrong(&answer), [expected]);
    }
    assert_eq!(row::<Document>(&demo, waiting.id).await, waiting);

    let reason = "It was sent to the wrong practice.";
    let rejected = clinician.post(&address, &json!({ "reason": reason })).await;
    let rejected: DocumentAnswer = told(&rejected, 200);
    let done = json!({
        "status": "ENTERED_IN_ERROR",
        "errorReason": reason,
        "updatedAt": rejected.updated_at,
    });
    assert_eq!(
        filled(&rejected),
        with(filled(&DocumentAnswer::from(waiting)), done)
    );
    let entry = noted(&demo, "document.updated").await;
    assert_eq!(entry["noted"]["fields"], json!(["status", "errorReason"]));
    assert_eq!(entry["noted"]["statusTo"], "ENTERED_IN_ERROR");
}

#[tokio::test]
async fn a_document_only_ever_moves_forward() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let newer = document(&demo, json!({})).await.id;
    let newcomer = newcomer(&demo).await;
    let states = ["INBOX", "FILED", "SUPERSEDED", "ENTERED_IN_ERROR"];
    let step = |id: Uuid, to: &str| match to {
        "FILED" => (path::file_document(id), json!({ "patientId": newcomer })),
        "SUPERSEDED" => (
            path::supersede_document(id),
            json!({ "supersededById": newer }),
        ),
        _ => (path::reject_document(id), json!({ "reason": "A mistake." })),
    };
    for (from, reachable, listed) in [
        (
            states[0],
            &states[1..],
            "ENTERED_IN_ERROR, FILED, SUPERSEDED",
        ),
        (states[1], &states[2..], "ENTERED_IN_ERROR, SUPERSEDED"),
        (states[2], &states[3..], "ENTERED_IN_ERROR"),
        (states[3], &[], "nothing"),
    ] {
        for to in &states[1..] {
            let id = document(&demo, json!({ "status": from })).await.id;
            let (address, body) = step(id, to);
            let answer = clinician.post(&address, &body).await;
            if reachable.contains(to) {
                assert_eq!(answer.status, 200, "{from} to {to}: {answer}");
                assert_eq!(json!(row::<Document>(&demo, id).await.status), *to);
            } else {
                let expected =
                    format!("A document in {from} cannot move to {to}. It can move to: {listed}.");
                assert_eq!(refused(&answer, 409), expected);
            }
        }
    }
}

/// Sends these bytes.
async fn send(person: &Person<'_>, sha256: &str) -> Answered {
    let new = with(new_document(), json!({ "sha256": sha256 }));
    person.post(path::DOCUMENTS, &new).await
}

#[tokio::test]
async fn the_same_bytes_are_kept_once() {
    let demo = practice().await;
    let (clinician, testina) = (demo.signed_in_as("clinician"), testina(&demo).await);
    let digest = |n: u8| format!("{n:064x}");
    for (n, state) in [(1, "INBOX"), (2, "FILED")] {
        // Where there are two already, it is about the one that was received last.
        let older = json!({ "sha256": digest(n), "receivedAt": "2020-01-01T00:00:00.000Z" });
        document(&demo, older).await;
        let there = json!({ "sha256": digest(n), "status": state, "patientId": testina });
        let there = document(&demo, there).await.id;
        let expected = format!("These bytes are already stored as document {there}, in {state}.");
        let answer = send(&clinician, &digest(n)).await;
        assert_eq!(refused(&answer, 409), expected);
        // Whoever is told which one it is has read it.
        let read = entries(&demo, "phi.read").await.pop().unwrap();
        assert_eq!(read.patient_id, Some(testina));
    }
    // What was put aside by mistake is sent again, and then once.
    for (n, state) in [(3, "SUPERSEDED"), (4, "ENTERED_IN_ERROR")] {
        document(&demo, json!({ "sha256": digest(n), "status": state })).await;
        assert_eq!(send(&clinician, &digest(n)).await.status, 201);
        assert_eq!(send(&clinician, &digest(n)).await.status, 409);
    }

    // Which one it is, is for those to know who may open the chart that it is in.
    let theirs = json!({ "sha256": digest(5), "patientId": newcomer(&demo).await });
    let theirs = document(&demo, theirs).await.id;
    let answer = send(&clinician, &digest(5)).await;
    let expected = "These bytes are already stored, in a chart that is not open to you.";
    assert_eq!(refused(&answer, 409), expected);
    assert!(!answer.text().contains(&theirs.to_string()));

    // Another practice has nothing to do with it.
    let elsewhere = practice().await;
    assert_eq!(
        send(&elsewhere.signed_in_as("clinician"), &digest(1))
            .await
            .status,
        201
    );
}

#[tokio::test]
async fn copies_that_arrive_at_the_same_moment_are_one_document() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let digest = "cd".repeat(32);
    let answers = join_all([(); 4].map(|()| send(&clinician, &digest))).await;
    let (kept, copies): (Vec<_>, Vec<_>) = answers.iter().partition(|answer| answer.status == 201);
    let [kept] = kept[..] else {
        panic!("{} of {} were kept", kept.len(), answers.len());
    };
    let kept = told::<DocumentAnswer>(kept, 201).id;
    let expected = format!("These bytes are already stored as document {kept}, in INBOX.");
    for copy in copies {
        assert_eq!(refused(copy, 409), expected);
    }
}

#[tokio::test]
async fn of_two_documents_only_one_can_be_the_newer_one() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let replaced = async |older: Uuid, newer: Uuid| {
        let newer = json!({ "supersededById": newer });
        clinician
            .post(&path::supersede_document(older), &newer)
            .await
    };
    let gone = "The replacement does not count any more itself: it was replaced or taken back.";
    // Two people who say it at the same moment: whoever is first is right.
    for _ in 0..3 {
        let one = document(&demo, json!({})).await.id;
        let other = document(&demo, json!({})).await.id;
        let (first, second) = join(replaced(one, other), replaced(other, one)).await;
        let ((right, newer), late) = if first.status == 200 {
            ((first, other), second)
        } else {
            ((second, one), first)
        };
        let right: DocumentAnswer = told(&right, 200);
        assert_eq!(right.superseded_by_id, Some(newer));
        assert_eq!(refused(&late, 409), gone);
        let still = row::<Document>(&demo, newer).await;
        assert_eq!(still.status, DocumentStatus::Inbox);
    }
    // One that was put into the wrong chart replaces nothing either.
    let wrong = document(&demo, json!({ "status": "ENTERED_IN_ERROR" })).await;
    let older = document(&demo, json!({})).await.id;
    assert_eq!(refused(&replaced(older, wrong.id).await, 409), gone);
}
