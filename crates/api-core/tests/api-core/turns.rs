//! Requests that are busy with the same row while nothing of it is held in the database.

use std::{sync::Arc, time::Duration};

use openrunic_api_core::{
    Caller, Id, Json, Method, Permission, Problem, Route, Shared, needs, testing::Demo,
};
use openrunic_database::tables::registration::Patient;
use serde_json::json;
use tokio::sync::{Barrier, Notify};

/// Tells a test that somebody has asked and that somebody is busy, and keeps whoever is busy until enough of
/// them are.
struct Meeting {
    asked: Notify,
    busy: Notify,
    together: Barrier,
}

impl Meeting {
    fn of(people: usize) -> Arc<Self> {
        Arc::new(Self {
            asked: Notify::new(),
            busy: Notify::new(),
            together: Barrier::new(people),
        })
    }
}

/// Makes a name one letter longer, and thinks about it between reading it and writing it down. Whoever had to
/// wait for that adds another letter than whoever had not.
async fn lengthen(
    caller: &mut Caller,
    Id(id): Id,
    Shared(meeting): Shared<Meeting>,
) -> Result<Json<String>, Problem> {
    meeting.asked.notify_one();
    caller.take_turn(id).await?;
    let letter = if caller.had_to_wait() { "y" } else { "x" };
    let patient = caller.read::<Patient>(id).await?;
    let longer = format!("{}{letter}", patient.given_name);
    meeting.busy.notify_one();
    meeting.together.wait().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let patient = caller.hold::<Patient>(id).await?;
    Ok(Json(
        caller
            .update(patient, &json!({ "givenName": longer }))
            .await?
            .given_name,
    ))
}

fn routes(meeting: &Arc<Meeting>) -> Vec<Route> {
    let lengthen = needs(Permission::PatientWrite, lengthen);
    let route = Route::unlisted(Method::POST, "/names/{id}", lengthen).with(Arc::clone(meeting));
    // The clock runs ahead in one of the tests, and what is waited for there is not the end of a request.
    vec![route.may_take(Duration::from_secs(3600))]
}

#[tokio::test]
async fn whoever_had_to_wait_for_a_turn_sees_what_was_done_before() {
    let meeting = Meeting::of(2);
    let demo = Demo::new(routes(&meeting)).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let path = format!("/names/{patient}");
    let second = async {
        meeting.busy.notified().await;
        clinician.post(&path, &()).await
    };
    let test = async {
        for _ in 0..2 {
            meeting.asked.notified().await;
        }
        // Both have asked. The first one goes on, and after it the second.
        for _ in 0..2 {
            meeting.together.wait().await;
        }
    };
    let all = async { tokio::join!(clinician.post(&path, &()), second, test) };
    let (first, second, ()) = tokio::time::timeout(Duration::from_secs(60), all)
        .await
        .unwrap();
    let names = [first, second].map(|answer| answer.json::<String>().unwrap());
    assert_eq!(names, ["Testinax", "Testinaxy"]);
}

#[tokio::test]
async fn nobody_waits_for_whoever_is_busy_with_another_row() {
    let demo = Demo::new(routes(&Meeting::of(2))).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let [one, other] = ["OR-100482", "OR-100483"].map(|mrn| demo.id_of::<Patient>("mrn", mrn));
    let paths = [one.await.unwrap(), other.await.unwrap()].map(|id| format!("/names/{id}"));
    // Neither goes on before both are busy.
    let both = async {
        tokio::join!(
            clinician.post(&paths[0], &()),
            clinician.post(&paths[1], &())
        )
    };
    let answers = tokio::time::timeout(Duration::from_secs(60), both)
        .await
        .unwrap();
    assert_eq!([answers.0.status, answers.1.status], [200, 200]);
}

#[tokio::test]
async fn whoever_waits_for_too_long_is_told_so_and_changes_nothing() {
    let meeting = Meeting::of(2);
    let demo = Demo::new(routes(&meeting)).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let path = format!("/names/{patient}");
    let first = clinician.post(&path, &());
    let second = async {
        meeting.asked.notified().await;
        // From here on the first one asks the database nothing before the test is there as well. While the
        // clock runs ahead, a question would be taken for one that nobody answered in time.
        meeting.busy.notified().await;
        let second = clinician.post(&path, &());
        let asked = async {
            meeting.asked.notified().await;
            // It has nothing to do any more except to wait, so the clock runs ahead to the end of that.
            tokio::time::pause();
        };
        let (second, ()) = tokio::join!(second, asked);
        tokio::time::resume();
        meeting.together.wait().await;
        second
    };
    // Had one of them failed on the way, the other would wait for it without an end.
    let both = async { tokio::join!(first, second) };
    let (first, second) = tokio::time::timeout(Duration::from_secs(600), both)
        .await
        .unwrap();
    assert_eq!(second.status, 409, "{second}");
    let told = "Somebody is busy with this already. Look at it again in a minute.";
    assert_eq!(second.problem().unwrap().detail, told);
    let name = first.json::<String>().unwrap();
    assert!(name.ends_with('x') && !name.ends_with("xx"), "{name}");
}
