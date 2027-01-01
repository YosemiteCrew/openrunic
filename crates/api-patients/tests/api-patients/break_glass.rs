//! Opening the chart of somebody one has nothing to do with, in an emergency.

use jiff::SignedDuration;
use openrunic_api_core::{
    Actor, Page, Principal,
    testing::{Answered, Demo, Person},
};
use openrunic_api_patients::{
    break_glass::{BreakGlassAnswer, NewBreakGlass},
    path,
    patients::PatientAnswer,
    routes,
};
use openrunic_database::{
    Filter,
    tables::records::{AuditEvent, BreakGlassGrant},
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{actions, clinician_at, complaints, moment, newcomer, sites, trail_since};

async fn declare(person: &Person<'_>, patient: Uuid) -> Answered {
    let new = NewBreakGlass {
        reason: "Unconscious at the door".to_owned(),
        minutes: 30,
    };
    person.post(&path::break_glass(patient), &new).await
}

/// Emergencies that this person declared before, each for a new patient and for as long as `lasting`. The
/// last was `ago`, and there are two minutes from one to the next.
async fn declared(
    demo: &Demo,
    user: Uuid,
    number: i32,
    ago: SignedDuration,
    lasting: SignedDuration,
) {
    let [site, _] = sites(demo).await;
    let now = moment(SignedDuration::ZERO);
    for later in (0..number).rev() {
        let at = *now - ago - SignedDuration::from_mins(2) * later;
        let row = json!({
            "userId": user,
            "patientId": newcomer(demo, site).await.id,
            "reason": "Unconscious at the door",
            "grantedAt": Instant::from(at),
            "expiresAt": Instant::from(at + lasting),
        });
        demo.insert::<BreakGlassGrant>(&row).await.unwrap();
    }
}

async fn grants(demo: &Demo) -> Vec<BreakGlassGrant> {
    demo.rows(&Filter::default()).await.unwrap()
}

#[tokio::test]
async fn an_emergency_opens_one_chart_and_that_is_marked() {
    let demo = Demo::new(routes()).await.unwrap();
    let [here, elsewhere] = sites(&demo).await;
    let clinician = clinician_at(&demo, here);
    let (patient, other) = (
        newcomer(&demo, elsewhere).await,
        newcomer(&demo, elsewhere).await,
    );
    assert_eq!(clinician.get(&path::patient(patient.id)).await.status, 404);

    let before = demo.trail().await.unwrap().len();
    let answer = declare(&clinician, patient.id).await;
    assert_eq!(answer.status, 201, "{answer}");
    let grant: BreakGlassAnswer = answer.json().unwrap();
    let expected = json!({
        "id": grant.id,
        "patientId": patient.id,
        "reason": "Unconscious at the door",
        "grantedAt": grant.granted_at,
        "expiresAt": grant.expires_at,
    });
    assert_eq!(answer.json::<Value>().unwrap(), expected);
    assert_eq!(
        *grant.expires_at - *grant.granted_at,
        SignedDuration::from_mins(30)
    );
    // It cannot be read again by itself, so there is no address for it.
    assert_eq!(answer.header("location"), "");
    let entries = trail_since(&demo, before).await;
    let created = entries
        .iter()
        .find(|entry| entry.action == "breakGlass.created")
        .unwrap();
    assert_eq!(
        (created.patient_id, created.breakglass),
        (Some(patient.id), false)
    );
    let reason = &created.metadata.as_ref().unwrap()["reason"];
    assert_eq!(reason, "Unconscious at the door");

    let before = demo.trail().await.unwrap().len();
    let open = clinician.get(&path::patient(patient.id)).await;
    assert_eq!(open.json::<PatientAnswer>().unwrap().id, patient.id);
    let entries = trail_since(&demo, before).await;
    // Whoever goes through the emergencies finds that the chart was opened, and what was read in it in the
    // entries of the same request.
    assert_eq!(actions(&entries), ["chart.access.breakGlass", "phi.read"]);
    assert_eq!(
        [entries[0].breakglass, entries[1].breakglass],
        [true, false]
    );
    let noted = |entry: &AuditEvent, name| entry.metadata.as_ref().unwrap()[name].clone();
    assert_eq!(noted(&entries[0], "reason"), "Unconscious at the door");
    assert_eq!(
        noted(&entries[0], "requestId"),
        noted(&entries[1], "requestId")
    );
    let change = json!({ "city": "Testville" });
    assert_eq!(
        clinician
            .patch(&path::patient(patient.id), &change)
            .await
            .status,
        200
    );
    // It is for this chart and for this person.
    assert_eq!(clinician.get(&path::patient(other.id)).await.status, 404);
    let desk = Principal {
        facilities: vec![here],
        ..demo.principal("front-desk")
    };
    let desk = demo.signed_in(desk).get(&path::patient(patient.id)).await;
    assert_eq!(desk.status, 404);
    // Nor does the index change, which shows whom one's own sites have registered.
    let index = clinician
        .get(&format!("{}?mrn={}", path::PATIENTS, patient.mrn))
        .await;
    assert_eq!(index.json::<Page<PatientAnswer>>().unwrap().page.total, 0);
}

#[tokio::test]
async fn a_chart_that_is_open_already_is_not_opened_twice() {
    let demo = Demo::new(routes()).await.unwrap();
    let [here, _] = sites(&demo).await;
    let clinician = clinician_at(&demo, here);
    let patient = newcomer(&demo, here).await.id;
    // Two at the same moment take turns, so one of them finds what the other has declared.
    let (one, other) = tokio::join!(declare(&clinician, patient), declare(&clinician, patient));
    let mut statuses = [one.status, other.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 201], "{one}, {other}");
    let grant: BreakGlassAnswer = one.json().unwrap();
    assert_eq!(other.json::<BreakGlassAnswer>().unwrap(), grant);
    let again = declare(&clinician, patient).await;
    assert_eq!((again.status, again.json().unwrap()), (200, grant));
    assert_eq!(grants(&demo).await.len(), 1);
}

#[tokio::test]
async fn an_emergency_says_why_and_for_how_long() {
    let demo = Demo::new(routes()).await.unwrap();
    let [here, _] = sites(&demo).await;
    let clinician = clinician_at(&demo, here);
    let path = path::break_glass(newcomer(&demo, here).await.id);
    for (body, complaint) in [
        (json!({}), "reason: "),
        (json!({ "reason": "" }), "reason: "),
        (json!({ "reason": "   " }), "reason: reason must say why"),
        (
            json!({ "reason": "\u{a0}\u{feff}\n" }),
            "reason: reason must say why",
        ),
        (json!({ "reason": "x".repeat(257) }), "reason: "),
        (
            json!({ "reason": "Unconscious", "minutes": 0 }),
            "minutes: ",
        ),
        (
            json!({ "reason": "Unconscious", "minutes": 241 }),
            "minutes: ",
        ),
        (
            json!({ "reason": "Unconscious", "expiresAt": Instant::now() }),
            ": Unrecognized key: ",
        ),
    ] {
        let refused = clinician.post(&path, &body).await;
        assert_eq!(refused.status, 422, "{body}: {refused}");
        let complaints = complaints(&refused);
        assert!(
            complaints[0].starts_with(complaint),
            "{body}: {complaints:?}"
        );
    }
    assert_eq!(grants(&demo).await, []);
    let usual = clinician
        .post(&path, &json!({ "reason": "Unconscious" }))
        .await;
    let usual: BreakGlassAnswer = usual.json().unwrap();
    assert_eq!(
        *usual.expires_at - *usual.granted_at,
        SignedDuration::from_hours(1)
    );
}

/// The last two entries say that nothing came of it, and why, and what somebody was shown for it. The
/// charts that are open already are not among that.
async fn assert_denied(demo: &Demo, patient: Uuid, why: Value, shown: &[&str]) {
    let mut trail = demo.trail().await.unwrap();
    let last = trail.split_off(trail.len() - 2);
    assert_eq!(actions(&last), ["breakGlass.denied", "phi.read"]);
    let [denied, read] = &last[..] else {
        unreachable!()
    };
    assert_eq!(
        (&*denied.outcome, denied.patient_id),
        ("failure", Some(patient))
    );
    let metadata = denied.metadata.as_ref().unwrap();
    for (name, value) in why.as_object().unwrap() {
        assert_eq!(&metadata[name], value, "{metadata}");
    }
    let targets = &read.metadata.as_ref().unwrap()["targets"];
    let kinds = targets
        .as_array()
        .unwrap()
        .iter()
        .map(|target| &target["type"]);
    assert_eq!(kinds.collect::<Vec<_>>(), shown, "{targets}");
}

#[tokio::test]
async fn nobody_has_more_than_ten_charts_open_this_way() {
    let demo = Demo::new(routes()).await.unwrap();
    let [here, _] = sites(&demo).await;
    let clinician = clinician_at(&demo, here);
    let hour = SignedDuration::from_hours(1);
    declared(&demo, clinician.user, 9, SignedDuration::from_mins(5), hour).await;
    // One that is over leaves room for another.
    declared(
        &demo,
        clinician.user,
        1,
        SignedDuration::from_hours(2),
        hour,
    )
    .await;
    let (tenth, eleventh) = (
        newcomer(&demo, here).await.id,
        newcomer(&demo, here).await.id,
    );
    assert_eq!(declare(&clinician, tenth).await.status, 201);
    let refused = declare(&clinician, eleventh).await;
    let detail = "Break-glass is limited to 10 charts at once. Wait for one to expire, or ask an \
                  administrator.";
    assert_eq!(
        (refused.status, &*refused.problem().unwrap().detail),
        (403, detail)
    );
    let why = json!({ "reason": "ceiling", "held": 10 });
    assert_denied(&demo, eleventh, why, &["User", "Patient"]).await;
    assert_eq!(grants(&demo).await.len(), 11);
    // The ones that are open stay open, and a colleague has ten of their own.
    assert_eq!(declare(&clinician, tenth).await.status, 200);
    let desk = Principal {
        facilities: vec![here],
        ..demo.principal("front-desk")
    };
    assert_eq!(declare(&demo.signed_in(desk), eleventh).await.status, 201);
}

#[tokio::test]
async fn nobody_declares_more_than_twenty_in_a_day() {
    let demo = Demo::new(routes()).await.unwrap();
    let [here, _] = sites(&demo).await;
    let clinician = clinician_at(&demo, here);
    let minute = SignedDuration::from_mins(1);
    // Yesterday at this time is too long ago to count.
    declared(
        &demo,
        clinician.user,
        1,
        SignedDuration::from_hours(25),
        minute,
    )
    .await;
    declared(
        &demo,
        clinician.user,
        19,
        SignedDuration::from_hours(23),
        minute,
    )
    .await;
    let (last, refused) = (
        newcomer(&demo, here).await.id,
        newcomer(&demo, here).await.id,
    );
    assert_eq!(declare(&clinician, last).await.status, 201);
    let answer = declare(&clinician, refused).await;
    let detail = "Break-glass is limited to 20 declarations in 24 hours. Ask an administrator.";
    assert_eq!(
        (answer.status, &*answer.problem().unwrap().detail),
        (403, detail)
    );
    let why = json!({ "reason": "rolling-limit", "made": 20 });
    assert_denied(&demo, refused, why, &["User", "Patient"]).await;
    assert_eq!(grants(&demo).await.len(), 21);
    // Whoever has declared one may still look at it again.
    assert_eq!(declare(&clinician, last).await.status, 200);
}

#[tokio::test]
async fn an_emergency_is_about_somebody_and_declared_by_somebody() {
    let demo = Demo::new(routes()).await.unwrap();
    let [here, _] = sites(&demo).await;
    let clinician = clinician_at(&demo, here);
    let nobody = Uuid::now_v7();
    let answer = declare(&clinician, nobody).await;
    assert_eq!(
        (answer.status, &*answer.problem().unwrap().detail),
        (404, "No such patient.")
    );
    let why = json!({ "reason": "no-such-patient" });
    assert_denied(&demo, nobody, why, &["User"]).await;

    let patient = newcomer(&demo, here).await.id;
    // Seeing every chart is not being allowed to open one.
    let reviewer = declare(&demo.signed_in_as("read-only"), patient).await;
    assert_eq!(reviewer.status, 403);
    assert!(
        reviewer
            .problem()
            .unwrap()
            .detail
            .contains("patient.breakGlass"),
        "{reviewer}"
    );
    assert_eq!(
        declare(&demo.signed_in_as("patient-portal"), patient)
            .await
            .status,
        403
    );
    // A program has no name that a reason could be kept with.
    let program = Principal {
        actor: Actor::Service,
        ..demo.principal("clinician")
    };
    let program = declare(&demo.signed_in(program), patient).await;
    let detail = "This has to be done by a member of staff.";
    assert_eq!(
        (program.status, &*program.problem().unwrap().detail),
        (403, detail)
    );
    assert_eq!(grants(&demo).await, []);
}
