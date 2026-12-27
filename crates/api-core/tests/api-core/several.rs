//! Several rows that are held at once, because one decision changes all of them.

use openrunic_api_core::{
    Caller, Id, Json, Method, Paging, Problem, Route, signed_in, testing::Demo,
};
use openrunic_database::{Filter, Practice, tables::inbox::Task};
use serde_json::json;
use uuid::Uuid;

use crate::tables::newcomer;

/// Finishes everything there is to do about something.
async fn finish(caller: &mut Caller, Id(subject): Id) -> Result<Json<usize>, Problem> {
    let about_it = Filter::default()
        .is("subjectId", subject)
        .is("status", "OPEN");
    let tasks = caller.hold_all::<Task>(&about_it).await?;
    let finished = tasks.len();
    for task in tasks {
        caller.update(task, &json!({ "status": "DONE" })).await?;
    }
    Ok(Json(finished))
}

async fn demo() -> Demo {
    let route = Route::unlisted(Method::POST, "/subjects/{id}/finish", signed_in(finish));
    Demo::new(vec![route]).await.unwrap()
}

/// Something to do about this, which may be in somebody's chart.
async fn add(practice: &Practice, subject: Uuid, patient: Option<Uuid>) {
    let task = json!({
        "title": "Look at it",
        "assigneeType": "TEAM",
        "assigneeTeamKey": "laboratory",
        "subjectId": subject,
        "patientId": patient,
    });
    practice.insert::<Task>(&task).await.unwrap();
}

/// How many are open, about anything.
async fn open(demo: &Demo) -> usize {
    let open = Filter::default().is("status", "OPEN");
    demo.rows::<Task>(&open).await.unwrap().len()
}

#[tokio::test]
async fn every_row_that_matches_is_changed_however_many_there_are() {
    let demo = demo().await;
    let (this, other) = (Uuid::now_v7(), Uuid::now_v7());
    let before = open(&demo).await;
    let practice = demo.open().await.unwrap();
    // More than one page of a list.
    let many = Paging::default().page_size as usize + 1;
    for _ in 0..many {
        add(&practice, this, None).await;
    }
    add(&practice, other, None).await;
    practice.commit().await.unwrap();

    let answer = demo
        .signed_in_as("clinician")
        .post(&format!("/subjects/{this}/finish"), &())
        .await;
    assert_eq!(answer.json::<usize>().unwrap(), many, "{answer}");
    assert_eq!(open(&demo).await, before + 1);
}

#[tokio::test]
async fn whoever_comes_second_does_not_change_the_same_rows_again() {
    let demo = demo().await;
    let this = Uuid::now_v7();
    let practice = demo.open().await.unwrap();
    for _ in 0..3 {
        add(&practice, this, None).await;
    }
    practice.commit().await.unwrap();

    let clinician = demo.signed_in_as("clinician");
    let path = format!("/subjects/{this}/finish");
    let answers = tokio::join!(clinician.post(&path, &()), clinician.post(&path, &()));
    let mut finished = [answers.0, answers.1].map(|answer| answer.json::<usize>().unwrap());
    finished.sort_unstable();
    assert_eq!(finished, [0, 3]);
}

#[tokio::test]
async fn one_row_out_of_reach_keeps_all_of_them_as_they_are() {
    let demo = demo().await;
    let this = Uuid::now_v7();
    let practice = demo.open().await.unwrap();
    let nobodys = newcomer(&practice).await;
    add(&practice, this, None).await;
    add(&practice, this, Some(nobodys)).await;
    practice.commit().await.unwrap();
    let before = open(&demo).await;

    let answer = demo
        .signed_in_as("clinician")
        .post(&format!("/subjects/{this}/finish"), &())
        .await;
    assert_eq!(answer.status, 404, "{answer}");
    assert_eq!(answer.problem().unwrap().detail, "No such patient.");
    assert_eq!(open(&demo).await, before);
}
