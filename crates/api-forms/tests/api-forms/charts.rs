//! Whose answers somebody gets at, on every route that leads to any.

use std::collections::BTreeSet;

use openrunic_api_core::{
    Page,
    testing::{Answered, Demo, Person},
};
use openrunic_api_forms::{path, routes, submissions::SubmissionAnswer};
use openrunic_database::tables::forms::{FormDefinition, FormSubmission};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    confined_to, entries, everything, finds, form, her_visit, in_the_portal, intake, listed,
    new_form, new_submission, newcomer, only_at, practice, refused, rows, submission, testina,
    told, with, wrong,
};

/// A way to one record, such as `PATCH submissions/{id}`.
struct Door {
    way: &'static str,
    id: Uuid,
    body: Value,
}

impl Door {
    async fn tried_by(&self, person: &Person<'_>) -> Answered {
        let (method, path) = self.way.split_once(' ').unwrap();
        let address = format!("/bff/v0/forms/{path}").replace("{id}", &self.id.to_string());
        match method {
            "GET" => person.get(&address).await,
            "PATCH" => person.patch(&address, &self.body).await,
            _ => person.post(&address, &self.body).await,
        }
    }
}

/// Every way to what this patient filled in, in an order in which one can be taken after the other.
async fn doors(demo: &Demo, patient: Uuid) -> Vec<Door> {
    let id = submission(demo, patient, json!({})).await.id;
    let answers = json!({ "values": { "painScore": 9 } });
    [
        ("GET submissions/{id}", json!({})),
        ("PATCH submissions/{id}", answers.clone()),
        ("POST submissions/{id}/complete", json!({})),
        ("POST submissions/{id}/sign", json!({})),
        ("POST submissions/{id}/amend", answers),
    ]
    .map(|(way, body)| Door { way, id, body })
    .into()
}

/// Every way to this form, in such an order as well.
fn doors_to_a_form(id: Uuid) -> Vec<Door> {
    let publication = json!({ "formDefinitionId": id, "compiled": {} });
    [
        ("GET definitions/{id}", json!({})),
        ("PATCH definitions/{id}", json!({ "title": "Mine" })),
        ("POST definitions/{id}/publish", publication),
        ("POST definitions/{id}/retire", json!({})),
    ]
    .map(|(way, body)| Door { way, id, body })
    .into()
}

/// Makes sure that none of these leads anywhere for this person, and that they changed nothing.
async fn all_are_closed(demo: &Demo, doors: &[Door], person: &Person<'_>) {
    let before = everything(demo).await;
    for door in doors {
        let answer = door.tried_by(person).await;
        let one = if door.way.contains("submissions") {
            "No such form submission."
        } else {
            "No such form definition."
        };
        assert_eq!(refused(&answer, 404), one, "{}", door.way);
    }
    assert!(
        everything(demo).await == before,
        "somebody changed what they do not even see"
    );
}

/// Makes sure that every one of these leads somewhere for this person.
async fn all_are_open(doors: &[Door], person: &Person<'_>) {
    for door in doors {
        let answer = door.tried_by(person).await;
        assert_eq!(answer.status, 200, "{}: {answer}", door.way);
    }
}

#[tokio::test]
async fn every_way_to_one_record_is_tried_here() {
    let demo = practice().await;
    let mut tried: BTreeSet<_> = doors(&demo, testina(&demo).await)
        .await
        .into_iter()
        .map(|door| door.way.to_owned())
        .collect();
    let forms = doors_to_a_form(Uuid::now_v7());
    tried.extend(forms.into_iter().map(|door| door.way.to_owned()));
    let mut ways = BTreeSet::new();
    for route in routes() {
        let path = route.path().trim_start_matches("/bff/v0/forms/");
        if path.contains("{id}") {
            ways.insert(format!("{} {path}", route.method()));
        }
    }
    assert_eq!(tried, ways);
}

#[tokio::test]
async fn nobody_gets_at_what_somebody_answered_whom_they_have_nothing_to_do_with() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    let doors = doors(&demo, testina).await;
    // She has only been to the main site. So nobody at the annex has anything to do with her.
    let annex = only_at(&demo, "RIV").await;
    all_are_closed(&demo, &doors, &annex).await;
    let refusals = entries(&demo, "chart.access.denied").await;
    assert_eq!(refusals.len(), doors.len());
    for refusal in refusals {
        assert_eq!(refusal.patient_id, Some(testina));
        assert_eq!(refusal.actor_id, annex.user.to_string());
    }
    assert!(entries(&demo, "phi.read").await.is_empty());

    all_are_open(&doors, &only_at(&demo, "SPR").await).await;
    let openings = entries(&demo, "chart.access").await;
    assert_eq!(openings.len(), doors.len());
    let is_hers = |chart: Option<Uuid>| chart == Some(testina);
    assert!(openings.iter().all(|opening| is_hers(opening.patient_id)));
    assert_eq!(entries(&demo, "phi.read").await.len(), doors.len());
}

#[tokio::test]
async fn one_chart_that_is_not_open_keeps_a_whole_page_back() {
    let demo = practice().await;
    let (testina, newcomer) = (testina(&demo).await, newcomer(&demo).await);
    let form = form(&demo, json!({ "status": "PUBLISHED" })).await.id;
    for patient in [testina, testina, newcomer] {
        submission(&demo, patient, json!({ "formDefinitionId": form })).await;
    }
    let clinician = demo.signed_in_as("clinician");
    let list = format!(
        "{}?formDefinitionId={form}&sort=createdAt",
        path::SUBMISSIONS
    );
    for question in [
        list.clone(),
        format!("{list}&pageSize=2&page=2"),
        format!("{list}&patientId={newcomer}"),
    ] {
        let answer = clinician.get(&question).await;
        assert_eq!(refused(&answer, 404), "No such patient.", "{question}");
        let refusal = demo.trail().await.unwrap().pop().unwrap();
        assert_eq!(refusal.action, "chart.access.denied", "{question}");
        assert_eq!(refusal.patient_id, Some(newcomer), "{question}");
    }
    // Where the newcomer is not on the page nobody is kept from it. That there are three is all it says
    // about what is on the other one.
    let page = clinician.get(&format!("{list}&pageSize=2")).await;
    let page: Page<SubmissionAnswer> = told(&page, 200);
    assert_eq!((page.len(), page.page.total), (2, 3));
    let hers = clinician.get(&format!("{list}&patientId={testina}")).await;
    assert_eq!(listed(&hers).len(), 2);
}

#[tokio::test]
async fn a_patient_sees_what_they_filled_in_and_nothing_else() {
    let demo = practice().await;
    let (testina, newcomer) = (testina(&demo).await, newcomer(&demo).await);
    let portal = in_the_portal(&demo, testina);
    let (mut hers, others) = (doors(&demo, testina).await, doors(&demo, newcomer).await);
    all_are_closed(&demo, &others, &portal).await;
    // The last one is for the staff: her answers are signed by then, and an amendment replaces them.
    let amend = hers.pop().unwrap();
    all_are_open(&hers, &portal).await;
    let why =
        "Patients answer the forms of the portal. Everything else about a form is for the staff.";
    assert_eq!(refused(&amend.tried_by(&portal).await, 403), why);

    let rows = rows::<FormSubmission>(&demo).await;
    let list = format!("{}?pageSize=100", path::SUBMISSIONS);
    finds(&portal, &list, &rows, |row| {
        row["patientId"] == json!(testina)
    })
    .await;
    // Not even to ask for somebody else shows that there is anything.
    let answer = portal.get(&format!("{list}&patientId={newcomer}")).await;
    assert_eq!(refused(&answer, 404), "No such patient.");

    for (patient, status) in [(testina, 201), (newcomer, 404)] {
        let new = new_submission(&demo, patient).await;
        let answer = portal.post(path::SUBMISSIONS, &new).await;
        assert_eq!(answer.status, status, "{answer}");
    }
}

#[tokio::test]
async fn whoever_has_a_token_for_one_chart_finds_that_one_in_the_list() {
    let demo = practice().await;
    let testina = testina(&demo).await;
    submission(&demo, newcomer(&demo).await, json!({})).await;
    let rows = rows::<FormSubmission>(&demo).await;
    let person = confined_to(&demo, testina);
    let list = format!("{}?pageSize=100", path::SUBMISSIONS);
    finds(&person, &list, &rows, |row| {
        row["patientId"] == json!(testina)
    })
    .await;
}

/// It can be the first thing that somebody does for a patient. It does not open the chart to them either.
#[tokio::test]
async fn a_form_can_be_begun_for_every_patient_of_the_practice() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let new = new_submission(&demo, newcomer(&demo).await).await;
    let answer = clinician.post(path::SUBMISSIONS, &new).await;
    told::<SubmissionAnswer>(&answer, 201);
    assert_eq!(clinician.get(answer.header("location")).await.status, 404);

    let nobody = with(new, json!({ "patientId": Uuid::now_v7() }));
    let answer = clinician.post(path::SUBMISSIONS, &nobody).await;
    assert_eq!(refused(&answer, 404), "No such patient.");
}

#[tokio::test]
async fn what_another_practice_has_is_not_there() {
    let (demo, elsewhere) = (practice().await, practice().await);
    let theirs = testina(&elsewhere).await;
    let mut doors = doors(&elsewhere, theirs).await;
    let draft = form(&elsewhere, json!({})).await.id;
    doors.extend(doors_to_a_form(draft));
    let before = everything(&elsewhere).await;
    let clinician = demo.signed_in_as("clinician");
    all_are_closed(&demo, &doors, &clinician).await;

    for (list, there) in [
        (path::DEFINITIONS, rows::<FormDefinition>(&elsewhere).await),
        (path::SUBMISSIONS, rows::<FormSubmission>(&elsewhere).await),
    ] {
        let there: BTreeSet<_> = there.iter().map(|row| row["id"].to_string()).collect();
        let here = listed(&clinician.get(&format!("{list}?pageSize=100")).await);
        assert!(!here.is_empty(), "{list}");
        let is_there = |id: &Uuid| there.contains(&json!(id).to_string());
        assert!(!here.iter().any(is_there), "{list}");
    }

    let new = new_submission(&demo, testina(&demo).await).await;
    let begin = async |said: Value| {
        let new = with(new.clone(), said);
        clinician.post(path::SUBMISSIONS, &new).await
    };
    let form = intake(&elsewhere).await;
    let answer = begin(json!({ "formDefinitionId": form })).await;
    let why = "formDefinitionId: no such form definition in this organisation";
    assert_eq!(wrong(&answer), [why]);
    let answer = begin(json!({ "patientId": theirs })).await;
    assert_eq!(refused(&answer, 404), "No such patient.");
    let visit = her_visit(&elsewhere).await;
    let answer = begin(json!({ "encounterId": visit })).await;
    let wrong_visit = wrong(&answer);
    assert!(
        wrong_visit[0].starts_with("encounterId: "),
        "{wrong_visit:?}"
    );
    let hers = submission(&demo, testina(&demo).await, json!({})).await.id;
    let into = json!({ "encounterId": visit });
    let answer = clinician.patch(&path::submission(hers), &into).await;
    assert_eq!(wrong(&answer), wrong_visit);
    assert!(
        everything(&elsewhere).await == before,
        "somebody changed what is not theirs"
    );

    // The same key and version there is no reason to refuse it here.
    let new = with(new_form(), json!({ "key": "sleep-diary" }));
    elsewhere.insert::<FormDefinition>(&new).await.unwrap();
    let answer = clinician.post(path::DEFINITIONS, &new).await;
    assert_eq!(answer.status, 201, "{answer}");
}
