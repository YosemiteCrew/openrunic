//! What a service outside has done is written down here, also when the database has a bad moment just then.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use openrunic_api_core::{
    Caller, Event, Id, Json, Method, Permission, Problem, Route, Shared, needs,
    testing::{Answered, Demo},
};
use openrunic_database::{
    Filter, Practice,
    audit::{Entry, Outcome},
    tables::{Table, registration::Patient},
};
use serde_json::json;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::tables::{actions, trail_since};

/// What a test and a route tell each other.
#[derive(Default)]
struct Attempts {
    made: AtomicU32,
    /// The change was made and is about to be kept.
    changed: Notify,
    /// It is refused for a reason that stays.
    is_hopeless: bool,
}

/// Makes a name one letter longer, whatever it takes.
async fn lengthen(
    caller: &mut Caller,
    Id(id): Id,
    Shared(attempts): Shared<Attempts>,
) -> Result<Json<String>, Problem> {
    let longer = caller.insist(async move |caller: &mut Caller| {
        attempts.made.fetch_add(1, Ordering::SeqCst);
        let patient = caller.hold::<Patient>(id).await?;
        let longer = json!({ "givenName": format!("{}x", patient.given_name) });
        let patient = caller.update(patient, &longer).await?;
        attempts.changed.notify_one();
        Ok(patient.given_name)
    });
    Ok(Json(longer.await?))
}

/// Has something written down, changes something the first time, and never gets to the end.
async fn fail(
    caller: &mut Caller,
    Id(id): Id,
    Shared(attempts): Shared<Attempts>,
) -> Result<Json<String>, Problem> {
    // This is no part of what is tried, so it stays when that is undone.
    caller.note(Event {
        action: "name.wanted",
        target: Patient::NAME,
        id: id.to_string(),
        chart: Some(id),
        facility: None,
        metadata: json!({}),
    });
    let failed = caller.insist(async move |caller: &mut Caller| {
        let attempt = attempts.made.fetch_add(1, Ordering::SeqCst) + 1;
        if attempt == 1 {
            let patient = caller.hold::<Patient>(id).await?;
            let change = json!({ "givenName": "Half" });
            caller.update(patient, &change).await?;
            // From here on nobody has anything to do except to wait, so the clock runs ahead.
            tokio::time::pause();
        }
        if attempts.is_hopeless {
            return Err(Problem::conflict("It will never work."));
        }
        Err(Problem::internal(format!("attempt {attempt} went wrong")))
    });
    let failed = failed.await;
    tokio::time::resume();
    failed
}

/// Holds a row once, and wants to change it in the next attempt without holding it again.
async fn hold_once(
    caller: &mut Caller,
    Id(id): Id,
    Shared(attempts): Shared<Attempts>,
) -> Result<Json<String>, Problem> {
    let held = Mutex::new(None);
    let changed = caller.insist(async move |caller: &mut Caller| {
        if attempts.made.fetch_add(1, Ordering::SeqCst) == 0 {
            let patient = caller.hold::<Patient>(id).await?;
            *held.lock().unwrap() = Some(patient);
            return Err(Problem::internal("the first attempt went wrong"));
        }
        let patient = held.lock().unwrap().take();
        let patient = patient.ok_or_else(|| Problem::conflict("Nobody holds it."))?;
        let late = json!({ "givenName": "Late" });
        Ok(caller.update(patient, &late).await?.given_name)
    });
    Ok(Json(changed.await?))
}

fn routes(attempts: &Arc<Attempts>) -> Vec<Route> {
    let of = |path, handler| {
        Route::unlisted(Method::POST, path, handler)
            .with(Arc::clone(attempts))
            .may_take(Duration::from_secs(60))
    };
    vec![
        of("/names/{id}", needs(Permission::PatientWrite, lengthen)),
        of("/failures/{id}", needs(Permission::PatientWrite, fail)),
        of("/late/{id}", needs(Permission::PatientWrite, hold_once)),
    ]
}

/// Asks for a longer name while a colleague has something in the way for more than the four seconds that
/// anybody waits, and then gets out of it.
async fn asked_while(
    demo: &Demo,
    patient: Uuid,
    begins: impl Future<Output = ()>,
    colleague: Practice,
) -> Answered {
    let clinician = demo.signed_in_as("clinician");
    let path = format!("/names/{patient}");
    let (answer, ()) = tokio::join!(clinician.post(&path, &()), async {
        let limit = Duration::from_secs(20);
        tokio::time::timeout(limit, begins).await.unwrap();
        tokio::time::sleep(Duration::from_secs(5)).await;
        drop(colleague);
    });
    answer
}

/// The name in the database, and what the trail says about how it got there.
async fn left(demo: &Demo, patient: Uuid, before: usize) -> (String, Vec<String>) {
    let this = Filter::default().is("id", patient);
    let [patient] = &demo.rows::<Patient>(&this).await.unwrap()[..] else {
        panic!("there is one of them");
    };
    let entries = trail_since(demo, before).await;
    let actions = actions(&entries).into_iter().map(str::to_owned);
    (patient.given_name.clone(), actions.collect())
}

#[tokio::test]
async fn a_row_that_is_held_for_too_long_is_changed_all_the_same() {
    let attempts = Arc::new(Attempts::default());
    let demo = Demo::new(routes(&attempts)).await.unwrap();
    let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let before = demo.trail().await.unwrap().len();
    let colleague = demo.open().await.unwrap();
    let this = Filter::default().is("id", patient);
    colleague.hold::<Patient>(&this).await.unwrap();

    let answer = asked_while(&demo, patient, async {}, colleague).await;
    assert_eq!((answer.status, &*answer.text()), (200, r#""Testinax""#));
    // It went well, and whoever runs the server learns all the same that it nearly did not.
    let (log, wrong) = (
        demo.log(),
        "canceling statement due to lock timeout (55P03)",
    );
    let told = format!(": it is done anew: the database refused: {wrong}");
    assert!(log.iter().any(|line| line.ends_with(&told)), "{log:?}");
    let expected = ["chart.access", "patient.updated", "phi.read"].map(str::to_owned);
    assert_eq!(
        left(&demo, patient, before).await,
        ("Testinax".to_owned(), expected.into())
    );
    assert_eq!(attempts.made.load(Ordering::SeqCst), 2);
}

/// The entries of a practice are written one after the other, so somebody who has just written one and
/// does not come to an end is in the way of everybody.
#[tokio::test]
async fn what_could_not_be_kept_is_done_anew_and_not_twice() {
    let attempts = Arc::new(Attempts::default());
    let demo = Demo::new(routes(&attempts)).await.unwrap();
    let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let before = demo.trail().await.unwrap().len();
    let colleague = demo.open().await.unwrap();
    let entry = Entry {
        actor_type: "system".to_owned(),
        actor_id: "a-test".to_owned(),
        actor_display: None,
        action: "colleague.wrote".to_owned(),
        target_type: "Request".to_owned(),
        target_id: None,
        patient_id: None,
        encounter_id: None,
        facility_id: None,
        purpose_of_use: None,
        breakglass: false,
        outcome: Outcome::Success,
        source_ip: None,
        user_agent: None,
        metadata: None,
    };
    colleague.record([&entry]).await.unwrap();

    let changed = attempts.changed.notified();
    let answer = asked_while(&demo, patient, changed, colleague).await;
    assert_eq!((answer.status, &*answer.text()), (200, r#""Testinax""#));
    let expected = ["chart.access", "patient.updated", "phi.read"].map(str::to_owned);
    assert_eq!(
        left(&demo, patient, before).await,
        ("Testinax".to_owned(), expected.into())
    );
    assert_eq!(attempts.made.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn what_does_not_get_better_is_given_up_and_leaves_nothing_behind() {
    for (is_hopeless, status, enough) in [(true, 409, 1..=1), (false, 500, 20..=40)] {
        let attempts = Arc::new(Attempts {
            is_hopeless,
            ..Attempts::default()
        });
        let demo = Demo::new(routes(&attempts)).await.unwrap();
        let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
        let before = demo.trail().await.unwrap().len();
        let clinician = demo.signed_in_as("clinician");
        let answer = clinician.post(&format!("/failures/{patient}"), &()).await;
        assert_eq!(answer.status, status, "{answer}");
        let made = attempts.made.load(Ordering::SeqCst);
        assert!(enough.contains(&made), "{status}: {made} attempts");
        // What was wrong the last time is what is wrong.
        let last = format!(": attempt {made} went wrong");
        let is_told = demo.log().iter().any(|line| line.ends_with(&last));
        assert_eq!(is_told, !is_hopeless, "{:?}", demo.log());
        let expected = ["name.wanted", "chart.access", "phi.read"].map(str::to_owned);
        assert_eq!(
            left(&demo, patient, before).await,
            ("Testina".to_owned(), expected.into())
        );
    }
}

/// Between two attempts somebody else can have changed the row, so nothing that was read before counts any more.
#[tokio::test]
async fn a_row_that_was_held_in_one_attempt_is_not_held_in_the_next() {
    let attempts = Arc::new(Attempts::default());
    let demo = Demo::new(routes(&attempts)).await.unwrap();
    let patient = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let answer = clinician.post(&format!("/late/{patient}"), &()).await;
    assert_eq!(answer.status, 409, "{answer}");
    let before = demo.trail().await.unwrap().len();
    assert_eq!(left(&demo, patient, before).await.0, "Testina");
}
