//! Whose documents, tasks and messages somebody gets at, on every route that leads to any.

use std::collections::BTreeSet;

use openrunic_api_core::{
    Page,
    testing::{Answered, Demo, Person},
};
use openrunic_api_inbox::{
    documents::DocumentAnswer, path, routes, tasks::TaskAnswer, worklist::Worklist,
};
use openrunic_database::tables::{
    inbox::{Message, MessageThread, Task},
    registration::Document,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    colleague, confined_to, document, entries, everything, finds, for_a_person, for_a_team,
    in_the_portal, just, listed, message, new_document, new_task, newcomer, only_at, practice,
    program, refused, row, rows, task, testina, thread, told, with, wrong,
};

/// Something of everything, all in one chart or all in none.
struct Pile {
    documents: [Uuid; 3],
    tasks: [Uuid; 2],
    thread: Uuid,
    message: Uuid,
}

/// A way to one record, such as `PATCH tasks/{id}`.
struct Door {
    way: &'static str,
    id: Uuid,
    body: Value,
}

impl Pile {
    async fn of(demo: &Demo, patient: Option<Uuid>) -> Self {
        Self::with(demo, patient, json!({}), json!({})).await
    }

    /// The same, with documents and a thread that are meant for the patient.
    async fn meant_for(demo: &Demo, patient: Uuid) -> Self {
        let (filed, asked) = (json!({ "status": "FILED" }), json!({ "kind": "PATIENT" }));
        Self::with(demo, Some(patient), filed, asked).await
    }

    /// The same, with something else about the documents and the thread.
    async fn with(demo: &Demo, patient: Option<Uuid>, filed: Value, asked: Value) -> Self {
        let theirs = json!({ "patientId": patient });
        let filed = with(filed, theirs.clone());
        let document = async || document(demo, filed.clone()).await.id;
        let task = async || task(demo, theirs.clone()).await.id;
        let thread = thread(demo, with(asked, theirs.clone())).await;
        Self {
            documents: [document().await, document().await, document().await],
            tasks: [task().await, task().await],
            message: message(demo, &thread, json!({})).await.id,
            thread: thread.id,
        }
    }

    /// Every way to one of them, in an order in which one can be taken after the other. The first
    /// document goes into the chart of this patient, and the second is replaced by this one.
    fn doors(&self, patient: Uuid, newer: Uuid) -> Vec<Door> {
        let [filed, replaced, rejected] = self.documents;
        let [done, called_off] = self.tasks;
        let into = json!({ "patientId": patient });
        let by = json!({ "supersededById": newer });
        let doors = [
            ("GET documents/{id}", filed, json!({})),
            ("PATCH documents/{id}", filed, json!({ "title": "Mine" })),
            ("POST documents/{id}/file", filed, into),
            ("POST documents/{id}/supersede", replaced, by),
            (
                "POST documents/{id}/reject",
                rejected,
                json!({ "reason": "Mine" }),
            ),
            ("GET tasks/{id}", done, json!({})),
            ("PATCH tasks/{id}", done, json!({ "title": "Mine" })),
            ("POST tasks/{id}/complete", done, json!({})),
            ("POST tasks/{id}/cancel", called_off, json!({})),
            ("GET messages/threads/{id}", self.thread, json!({})),
            (
                "PATCH messages/threads/{id}",
                self.thread,
                json!({ "subject": "Mine" }),
            ),
            ("GET messages/threads/{id}/messages", self.thread, json!({})),
            (
                "POST messages/threads/{id}/messages",
                self.thread,
                json!({ "body": "Mine" }),
            ),
            ("POST messages/{id}/read", self.message, json!({})),
            ("POST messages/threads/{id}/close", self.thread, json!({})),
        ];
        doors.map(|(way, id, body)| Door { way, id, body }).into()
    }
}

impl Door {
    async fn tried_by(&self, person: &Person<'_>) -> Answered {
        let (method, path) = self.way.split_once(' ').unwrap();
        let address = format!("/bff/v0/{path}").replace("{id}", &self.id.to_string());
        match method {
            "GET" => person.get(&address).await,
            "PATCH" => person.patch(&address, &self.body).await,
            _ => person.post(&address, &self.body).await,
        }
    }

    /// What it answers when somebody gets there.
    fn open(&self) -> u16 {
        if self.way == "POST messages/threads/{id}/messages" {
            201
        } else {
            200
        }
    }

    /// What it says when there is no such record for them.
    fn closed(&self) -> &'static str {
        let (_, path) = self.way.split_once(' ').unwrap();
        match path.split_once("/{id}").unwrap().0 {
            "documents" => "No such document.",
            "tasks" => "No such task.",
            "messages/threads" => "No such message thread.",
            _ => "No such message.",
        }
    }
}

/// Makes sure that none of these leads anywhere for this person.
async fn all_are_closed(doors: &[Door], person: &Person<'_>) {
    for door in doors {
        let answer = door.tried_by(person).await;
        assert_eq!(refused(&answer, 404), door.closed(), "{}", door.way);
    }
}

/// Makes sure that every one of these leads somewhere for this person.
async fn all_are_open(doors: &[Door], person: &Person<'_>) {
    for door in doors {
        let answer = door.tried_by(person).await;
        assert_eq!(answer.status, door.open(), "{}: {answer}", door.way);
    }
}

#[tokio::test]
async fn nobody_gets_at_what_is_in_a_chart_they_have_nothing_to_do_with() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let newer = document(&demo, json!({})).await.id;
    let doors = Pile::of(&demo, Some(testina)).await.doors(testina, newer);

    let mut ways = BTreeSet::new();
    for route in routes() {
        let path = route.path().trim_start_matches("/bff/v0/");
        if path.contains("{id}") {
            ways.insert(format!("{} {path}", route.method()));
        }
    }
    let tried: BTreeSet<_> = doors.iter().map(|door| door.way.to_owned()).collect();
    assert_eq!(tried, ways, "every way to one record has to be tried here");

    // She has only been to the main site. So nobody at the annex has anything to do with her, not even
    // whoever saw her there.
    let before = everything(&demo).await;
    let annex = only_at(&demo, "RIV").await;
    all_are_closed(&doors, &annex).await;
    assert!(
        everything(&demo).await == before,
        "somebody changed what they do not even see"
    );
    let refusals = entries(&demo, "chart.access.denied").await;
    assert_eq!(refusals.len(), doors.len());
    for refusal in refusals {
        assert_eq!(refusal.patient_id, Some(testina));
        assert_eq!(refusal.actor_id, annex.user.to_string());
    }
    assert!(entries(&demo, "phi.read").await.is_empty());

    all_are_open(&doors, &only_at(&demo, "SPR").await).await;
    // It says so once in every request, however many of her records that was about.
    let openings = entries(&demo, "chart.access").await;
    assert_eq!(openings.len(), doors.len());
    assert!(
        openings
            .iter()
            .all(|opening| opening.patient_id == Some(testina))
    );
}

#[tokio::test]
async fn what_is_in_no_chart_is_there_for_whoever_may_do_such_things() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let newer = document(&demo, json!({})).await.id;
    let doors = Pile::of(&demo, None).await.doors(testina, newer);
    all_are_open(&doors, &only_at(&demo, "RIV").await).await;
    // Nobody's chart was opened for it, and one of them has gone into a chart that is not open to them.
    assert!(entries(&demo, "chart.access").await.is_empty());
    assert!(entries(&demo, "chart.access.denied").await.is_empty());
    let filed = &doors[0];
    assert_eq!(
        row::<Document>(&demo, filed.id).await.patient_id,
        Some(testina)
    );
    assert_eq!(
        filed.tried_by(&only_at(&demo, "RIV").await).await.status,
        404
    );
}

#[tokio::test]
async fn what_another_practice_has_is_not_there() {
    let (demo, elsewhere) = (practice().await, practice().await);
    let own = document(&demo, json!({})).await.id;
    let pile = Pile::of(&elsewhere, None).await;
    let doors = pile.doors(testina(&demo).await, own);
    let before = everything(&elsewhere).await;
    let clinician = demo.signed_in_as("clinician");
    all_are_closed(&doors, &clinician).await;

    let [theirs, ..] = pile.documents;
    let replaced = json!({ "supersededById": theirs });
    let answer = clinician
        .post(&path::supersede_document(own), &replaced)
        .await;
    assert_eq!(refused(&answer, 404), "No such document.");
    let answered = json!({ "body": "Mine", "taskId": pile.tasks[0] });
    let own = thread(&demo, json!({})).await.id;
    let answer = clinician.post(&path::messages(own), &answered).await;
    assert_eq!(refused(&answer, 404), "No such task.");

    let there: BTreeSet<_> = doors.iter().map(|door| door.id).collect();
    for list in [path::DOCUMENTS, path::TASKS, path::THREADS] {
        let here = listed(&clinician.get(&format!("{list}?pageSize=100")).await);
        assert!(!here.is_empty(), "{list}");
        assert!(here.iter().all(|id| !there.contains(id)), "{list}");
    }
    let worklist: Worklist = told(&clinician.get(path::WORKLIST).await, 200);
    assert!(
        worklist
            .entries
            .iter()
            .all(|entry| !there.contains(&entry.id))
    );
    assert!(
        everything(&elsewhere).await == before,
        "somebody changed what is not theirs"
    );
}

#[tokio::test]
async fn one_chart_that_is_not_open_keeps_a_whole_page_back() {
    let demo = practice().await;
    let (testina, newcomer) = (testina(&demo).await, newcomer(&demo).await);
    for chart in [None, Some(testina), Some(newcomer)] {
        let of_them = json!({ "patientId": chart });
        document(&demo, with(json!({ "category": "TEST" }), of_them.clone())).await;
        task(
            &demo,
            with(json!({ "subjectType": "Test" }), of_them.clone()),
        )
        .await;
        thread(&demo, of_them).await;
    }
    let clinician = demo.signed_in_as("clinician");
    for list in [
        format!("{}?category=TEST", path::DOCUMENTS),
        format!("{}?subjectType=Test", path::TASKS),
        format!("{}?kind=STAFF", path::THREADS),
    ] {
        let by_creation = format!("{list}&sort=createdAt");
        for question in [
            by_creation.clone(),
            format!("{by_creation}&pageSize=2&page=2"),
            format!("{list}&patientId={newcomer}"),
        ] {
            let answer = clinician.get(&question).await;
            assert_eq!(refused(&answer, 404), "No such patient.", "{question}");
            let refusal = demo.trail().await.unwrap().pop().unwrap();
            assert_eq!(refusal.action, "chart.access.denied", "{question}");
            assert_eq!(refusal.patient_id, Some(newcomer), "{question}");
        }
        // Where the newcomer is not on the page nobody is kept from it. That there are three is all it
        // says about what is on the other one.
        let page = clinician.get(&format!("{by_creation}&pageSize=2")).await;
        let page: Page<Value> = told(&page, 200);
        assert_eq!(
            (page.len(), page.page.total, page.page.total_pages),
            (2, 3, 2),
            "{list}"
        );
        let hers = clinician.get(&format!("{list}&patientId={testina}")).await;
        assert_eq!(listed(&hers).len(), 1, "{list}");
    }
    // The charts are asked about in the order of the page, and nothing of a page that was refused is
    // said to have been read.
    let trail = demo.trail().await.unwrap();
    let charts = trail
        .iter()
        .filter(|entry| entry.action.starts_with("chart.access"));
    let charts: Vec<_> = charts
        .take(2)
        .map(|entry| (&*entry.action, entry.patient_id))
        .collect();
    let expected = [
        ("chart.access", Some(testina)),
        ("chart.access.denied", Some(newcomer)),
    ];
    assert_eq!(charts, expected);
    let read = trail
        .iter()
        .filter(|entry| entry.action == "phi.read")
        .count();
    assert_eq!(read, 6);
}

/// What a patient sends in is in the inbox of everybody, and nobody looks after every patient.
#[tokio::test]
async fn an_inbox_can_do_without_closed_charts_and_says_how_much_is_in_them() {
    let demo = practice().await;
    let newcomer = newcomer(&demo).await;
    let clinician = demo.signed_in_as("clinician");
    let inbox = format!("{}?inboxFor={}&pageSize=100", path::TASKS, clinician.user);
    let without = format!("{inbox}&leaveOutClosed=true");
    let open: Page<Value> = told(&clinician.get(&inbox).await, 200);
    // Without any there is nothing to leave out, and that is said as well.
    let found: Value = told(&clinician.get(&without).await, 200);
    assert_eq!(
        (&found["data"], &found["leftOut"]),
        (&json!(open.data), &json!(0))
    );

    let hers = task(&demo, json!({ "patientId": newcomer })).await;
    let refusal = clinician.get(&inbox).await;
    assert_eq!(refused(&refusal, 404), "No such patient.");
    let before = demo.trail().await.unwrap().len();
    let found: Value = told(&clinician.get(&without).await, 200);
    assert_eq!(
        (&found["data"], &found["leftOut"]),
        (&json!(open.data), &json!(1))
    );
    assert_eq!(found["page"]["total"], json!(open.page.total));
    let trail = demo.trail().await.unwrap().split_off(before);
    assert!(trail.iter().all(|entry| entry.patient_id != Some(newcomer)));

    // Where the question is about one patient or one thing, a number would say something about them.
    let about = format!("subjectId={}", hers.id);
    let its: Task = task(
        &demo,
        json!({ "patientId": newcomer, "subjectId": hers.id }),
    )
    .await;
    assert_eq!(its.patient_id, Some(newcomer));
    for question in [format!("patientId={newcomer}"), about] {
        let answer = clinician.get(&format!("{without}&{question}")).await;
        assert_eq!(refused(&answer, 404), "No such patient.", "{question}");
    }
}

#[tokio::test]
async fn a_patient_sees_their_own_chart_and_nothing_else() {
    let demo = practice().await;
    let (testina, newcomer) = (testina(&demo).await, newcomer(&demo).await);
    let newer = document(&demo, json!({ "patientId": testina })).await.id;
    let portal = in_the_portal(&demo, testina);
    // They read documents, and do everything there is to do with a message.
    let theirs = |mut doors: Vec<Door>| {
        doors.retain(|door| door.way == "GET documents/{id}" || door.way.contains(" messages/"));
        assert_eq!(doors.len(), 7);
        doors
    };
    // What is in their own chart and not filed yet, and what the staff write to each other about them, is not
    // for them either.
    for pile in [
        Pile::meant_for(&demo, newcomer).await,
        Pile::of(&demo, None).await,
        Pile::of(&demo, Some(testina)).await,
    ] {
        let doors = theirs(pile.doors(testina, newer));
        let before = everything(&demo).await;
        all_are_closed(&doors, &portal).await;
        assert!(
            everything(&demo).await == before,
            "somebody changed what is not theirs"
        );
    }
    let pile = Pile::meant_for(&demo, testina).await;
    all_are_open(&theirs(pile.doors(testina, newer)), &portal).await;

    for (list, rows, column, value) in [
        (
            path::DOCUMENTS,
            rows::<Document>(&demo).await,
            "status",
            "FILED",
        ),
        (
            path::THREADS,
            rows::<MessageThread>(&demo).await,
            "kind",
            "PATIENT",
        ),
    ] {
        let hers = |row: &Value| row["patientId"] == json!(testina) && row[column] == value;
        finds(&portal, &format!("{list}?pageSize=100"), &rows, hers).await;
        // Not even to ask for somebody else shows that there is anything.
        let others = portal.get(&format!("{list}?patientId={newcomer}")).await;
        assert_eq!(refused(&others, 404), "No such patient.", "{list}");
    }

    for (chart, status) in [(Some(testina), 201), (Some(newcomer), 404), (None, 404)] {
        let mut new = json!({ "subject": "A question" });
        if let Some(chart) = chart {
            new = with(new, json!({ "kind": "PATIENT", "patientId": chart }));
        }
        let answer = portal.post(path::THREADS, &new).await;
        assert_eq!(answer.status, status, "{answer}");
    }
}

#[tokio::test]
async fn whoever_has_a_token_for_one_chart_finds_that_one_in_every_list() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    for chart in [None, Some(testina), Some(newcomer(&demo).await)] {
        Pile::of(&demo, chart).await;
    }
    let person = confined_to(&demo, testina);
    for list in [path::DOCUMENTS, path::TASKS, path::THREADS] {
        let page: Page<Value> = told(&person.get(&format!("{list}?pageSize=100")).await, 200);
        assert!(!page.is_empty(), "{list}");
        assert!(
            page.iter().all(|row| row["patientId"] == json!(testina)),
            "{list}"
        );
        assert_eq!(page.page.total, page.len() as u64, "{list}");
    }
    let worklist: Worklist = told(&person.get(path::WORKLIST).await, 200);
    assert!(!worklist.entries.is_empty());
    assert!(
        worklist
            .entries
            .iter()
            .all(|entry| entry.patient_id == Some(testina))
    );
}

#[tokio::test]
async fn whoever_sorts_the_inbox_can_put_something_into_any_chart() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let new = |patient: Uuid| {
        let theirs = json!({ "patientId": patient });
        [
            (path::DOCUMENTS, with(new_document(), theirs.clone())),
            (
                path::TASKS,
                with(with(new_task(), for_a_team()), theirs.clone()),
            ),
            (
                path::THREADS,
                with(json!({ "subject": "Consent form" }), theirs),
            ),
        ]
    };
    // They have nothing to do with the patient, and get nothing to do with them by it.
    let newcomer = newcomer(&demo).await;
    for (list, new) in new(newcomer) {
        let answer = clinician.post(list, &new).await;
        assert_eq!(answer.status, 201, "{answer}");
        assert_eq!(
            clinician.get(answer.header("location")).await.status,
            404,
            "{list}"
        );
    }
    let waiting = document(&demo, json!({})).await.id;
    let theirs = json!({ "patientId": newcomer });
    let filed = clinician.post(&path::file_document(waiting), &theirs).await;
    assert_eq!(
        told::<DocumentAnswer>(&filed, 200).patient_id,
        Some(newcomer)
    );
    assert_eq!(clinician.get(&path::document(waiting)).await.status, 404);

    // It has to be a patient of this practice.
    let elsewhere = practice().await;
    let waiting = document(&demo, json!({})).await.id;
    let before = everything(&demo).await;
    for patient in [Uuid::now_v7(), testina(&elsewhere).await] {
        let theirs = json!({ "patientId": patient });
        let filing = clinician.post(&path::file_document(waiting), &theirs).await;
        assert_eq!(refused(&filing, 404), "No such patient.");
        for (list, new) in new(patient) {
            assert_eq!(
                refused(&clinician.post(list, &new).await, 404),
                "No such patient."
            );
        }
    }
    assert!(everything(&demo).await == before);
}

#[tokio::test]
async fn a_correction_moves_a_document_only_into_a_chart_that_is_open() {
    let demo = practice().await;
    let (testina, newcomer) = (testina(&demo).await, newcomer(&demo).await);
    let clinician = demo.signed_in_as("clinician");
    let into = |patient: Uuid| json!({ "patientId": patient, "title": "Mine" });
    let waiting = document(&demo, json!({})).await;
    let address = path::document(waiting.id);

    let answer = clinician.patch(&address, &into(newcomer)).await;
    assert_eq!(refused(&answer, 404), "No such patient.");
    assert_eq!(row::<Document>(&demo, waiting.id).await, waiting);
    let refusal = entries(&demo, "chart.access.denied").await.pop().unwrap();
    assert_eq!(refusal.patient_id, Some(newcomer));

    let moved = clinician.patch(&address, &into(testina)).await;
    assert_eq!(
        told::<DocumentAnswer>(&moved, 200).patient_id,
        Some(testina)
    );
    // Out of an open chart it goes no further than into one that was closed from the start.
    let answer = clinician.patch(&address, &into(newcomer)).await;
    assert_eq!(refused(&answer, 404), "No such patient.");
    let retitled = clinician
        .patch(&address, &json!({ "title": "Records" }))
        .await;
    let retitled: DocumentAnswer = told(&retitled, 200);
    assert_eq!(
        (&*retitled.title, retitled.patient_id),
        ("Records", Some(testina))
    );
}

#[tokio::test]
async fn what_replaces_a_document_has_to_be_open_as_well() {
    let demo = practice().await;
    let (testina, newcomer) = (testina(&demo).await, newcomer(&demo).await);
    let of = |patient: Uuid| document(&demo, json!({ "patientId": patient }));
    let (older, closed, open) = (of(testina).await, of(newcomer).await, of(testina).await);
    let clinician = demo.signed_in_as("clinician");
    let replaced_by = async |newer: Uuid| {
        let newer = json!({ "supersededById": newer });
        clinician
            .post(&path::supersede_document(older.id), &newer)
            .await
    };

    assert_eq!(
        refused(&replaced_by(closed.id).await, 404),
        "No such document."
    );
    assert_eq!(row::<Document>(&demo, older.id).await, older);
    assert_eq!(row::<Document>(&demo, closed.id).await, closed);
    let refusal = entries(&demo, "chart.access.denied").await.pop().unwrap();
    assert_eq!(refusal.patient_id, Some(newcomer));

    let replaced: DocumentAnswer = told(&replaced_by(open.id).await, 200);
    assert_eq!(replaced.superseded_by_id, Some(open.id));
}

#[tokio::test]
async fn a_message_belongs_to_the_chart_of_its_thread() {
    let demo = practice().await;
    let thread = thread(&demo, json!({ "patientId": newcomer(&demo).await })).await;
    // Not every message says whose chart it belongs to.
    let message = message(&demo, &thread, json!({ "patientId": null })).await;
    let clinician = demo.signed_in_as("clinician");
    let answer = just(&clinician, &path::read_message(message.id)).await;
    assert_eq!(refused(&answer, 404), "No such message.");
    assert_eq!(row::<Message>(&demo, message.id).await, message);
    let refusal = entries(&demo, "chart.access.denied").await.pop().unwrap();
    assert_eq!(refusal.patient_id, thread.patient_id);
}

#[tokio::test]
async fn a_task_opens_a_chart_when_somebody_else_gave_it() {
    let demo = practice().await;
    let newcomer = newcomer(&demo).await;
    let document = document(&demo, json!({ "patientId": newcomer })).await.id;
    let (clinician, colleague) = (demo.signed_in_as("clinician"), colleague(&demo).await);
    let about_them = with(new_task(), json!({ "patientId": newcomer }));
    let for_the_clinician = with(about_them.clone(), for_a_person(clinician.user));
    let opens = async || clinician.get(&path::document(document)).await.status == 200;

    // Not one of their own, or everybody could open every chart. Nor one that nobody answers for.
    for giver in [&clinician, &program(&demo)] {
        let task = giver.post(path::TASKS, &for_the_clinician).await;
        let task: TaskAnswer = told(&task, 201);
        assert!(!opens().await);
        assert_eq!(clinician.get(&path::task(task.id)).await.status, 404);
    }
    // To say that somebody else gave it does not help.
    let given = with(
        for_the_clinician.clone(),
        json!({ "assignedById": colleague.user }),
    );
    let answer = clinician.post(path::TASKS, &given).await;
    assert_eq!(wrong(&answer), [": Unrecognized key: \"assignedById\""]);
    assert!(!opens().await);
    // Somebody who does not get at a task does not get at it by taking it either.
    let of_a_team = task(&demo, json!({ "patientId": newcomer })).await;
    let taken = for_a_person(clinician.user);
    let answer = clinician.patch(&path::task(of_a_team.id), &taken).await;
    assert_eq!(refused(&answer, 404), "No such task.");
    assert_eq!(row::<Task>(&demo, of_a_team.id).await, of_a_team);

    let task = colleague.post(path::TASKS, &for_the_clinician).await;
    let task: TaskAnswer = told(&task, 201);
    assert!(opens().await);
    let address = path::task(task.id);
    // It stays the colleague's word, whatever else is changed about it.
    let retitled = clinician
        .patch(&address, &json!({ "title": "Call back today" }))
        .await;
    assert_eq!(retitled.status, 200, "{retitled}");
    assert!(opens().await);
    // Whoever gives it to themselves has nobody else's word for it any more.
    assert_eq!(clinician.patch(&address, &taken).await.status, 200);
    assert!(!opens().await);
    assert_eq!(clinician.get(&address).await.status, 404);
}
