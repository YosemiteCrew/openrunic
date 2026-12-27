//! What can become of a visit, and its signature.

use openrunic_api_clinical::{encounters::EncounterAnswer, path};
use openrunic_api_core::{Kind, testing::Demo};
use openrunic_database::{
    Filter,
    tables::{
        clinical::{
            Encounter,
            EncounterStatus::{
                self, Cancelled, Completed, EnteredInError, InProgress, OnHold, Planned,
            },
        },
        scheduling::Appointment,
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    actions, days_ago, demo, entries_of, exampla, noted, other_clinician, site, testberg,
};

const EVERY_STATUS: [EncounterStatus; 6] = [
    Planned,
    InProgress,
    OnHold,
    Completed,
    Cancelled,
    EnteredInError,
];

/// A visit of Exampla's that has come this far.
async fn visit(demo: &Demo, status: EncounterStatus) -> Uuid {
    let visit = json!({
        "facilityId": site(demo, "RIV").await,
        "patientId": exampla(demo).await,
        "providerId": testberg(demo).await,
        "status": status,
        "startedAt": days_ago(2),
    });
    demo.insert::<Encounter>(&visit).await.unwrap().id
}

async fn kept(demo: &Demo, visit: Uuid) -> Encounter {
    let this = Filter::default().is("id", visit);
    demo.rows(&this).await.unwrap().remove(0)
}

#[tokio::test]
async fn a_visit_goes_only_where_it_can_go_from_where_it_is() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    for from in EVERY_STATUS {
        let next: &[_] = match from {
            Planned => &[InProgress, Cancelled, EnteredInError],
            InProgress => &[OnHold, Completed, Cancelled, EnteredInError],
            OnHold => &[InProgress, Cancelled, EnteredInError],
            // Neither begins again. That is another visit.
            Completed | Cancelled => &[EnteredInError],
            EnteredInError => &[],
        };
        for to in EVERY_STATUS {
            let visit = visit(&demo, from).await;
            let change = json!({ "status": to, "reasonText": "Cough" });
            let answer = clinician.patch(&path::encounter(visit), &change).await;
            let there = kept(&demo, visit).await;
            // To say where it is already moves nothing, and is no mistake either.
            if from == to || next.contains(&to) {
                assert_eq!(answer.status, 200, "{from:?} to {to:?}: {answer}");
                assert_eq!(
                    (there.status, there.reason_text.as_deref()),
                    (to, Some("Cough"))
                );
            } else {
                assert_eq!(answer.status, 409, "{from:?} to {to:?}: {answer}");
                assert_eq!((there.status, there.reason_text), (from, None));
            }
        }
    }
}

#[tokio::test]
async fn a_visit_that_cannot_go_somewhere_says_where_it_can_go() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let refused = async |from, to: &str| {
        let path = path::encounter(visit(&demo, from).await);
        let answer = clinician.patch(&path, &json!({ "status": to })).await;
        let problem = answer.problem().unwrap();
        assert_eq!(problem.kind, Kind::InvalidTransition);
        assert_eq!(
            (problem.errors.len(), problem.errors[0].path.as_str()),
            (1, "status")
        );
        (problem.detail, problem.errors[0].message.clone())
    };
    let (detail, message) = refused(Planned, "COMPLETED").await;
    assert_eq!(
        detail,
        "A visit in PLANNED cannot move to COMPLETED. It can move to: CANCELLED, ENTERED_IN_ERROR, \
         IN_PROGRESS."
    );
    assert_eq!(
        message,
        "expected one of CANCELLED, ENTERED_IN_ERROR, IN_PROGRESS"
    );
    let (detail, message) = refused(EnteredInError, "PLANNED").await;
    assert_eq!(
        detail,
        "A visit in ENTERED_IN_ERROR cannot move to PLANNED. It can move to: nothing."
    );
    assert_eq!(message, "expected one of nothing");
}

#[tokio::test]
async fn the_trail_has_both_ends_of_a_step_and_how_a_visit_takes_place() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let new = json!({
        "facilityId": site(&demo, "SPR").await,
        "patientId": exampla(&demo).await,
        "providerId": testberg(&demo).await,
        "class": "HOME",
        "startedAt": days_ago(0),
    });
    let (answer, entries) = entries_of(&demo, clinician.post(path::ENCOUNTERS, &new)).await;
    let mut said = noted(&entries, "encounter.created");
    said.remove("fields");
    assert_eq!(
        Value::from(said),
        json!({ "status": "PLANNED", "class": "HOME" })
    );

    let visit = answer.header("location");
    for (change, expected) in [
        (
            json!({ "status": "IN_PROGRESS" }),
            json!({ "fields": ["status"], "statusFrom": "PLANNED", "statusTo": "IN_PROGRESS" }),
        ),
        (
            json!({ "status": "IN_PROGRESS" }),
            json!({ "fields": ["status"] }),
        ),
        (
            json!({ "class": "VIRTUAL" }),
            json!({ "fields": ["class"] }),
        ),
    ] {
        let (_, entries) = entries_of(&demo, clinician.patch(visit, &change)).await;
        assert_eq!(Value::from(noted(&entries, "encounter.updated")), expected);
    }
}

#[tokio::test]
async fn a_visit_that_is_over_is_signed_by_whoever_signs_it() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    // Boris Testberg saw the patient, and Adaeze Okafor signs.
    let visit = visit(&demo, Completed).await;
    let before: EncounterAnswer = kept(&demo, visit).await.into();
    let (answer, entries) = entries_of(
        &demo,
        clinician.post(&path::sign_encounter(visit), &json!({})),
    )
    .await;
    assert_eq!(answer.status, 200, "{answer}");
    let signed: EncounterAnswer = answer.json().unwrap();
    let at = signed.signed_at.unwrap();
    assert!(at > before.created_at);
    let expected = EncounterAnswer {
        signed_at: Some(at),
        signed_by_id: Some(clinician.user),
        updated_at: signed.updated_at,
        ..before
    };
    assert_eq!(signed, expected);
    assert_eq!(EncounterAnswer::from(kept(&demo, visit).await), signed);

    assert_eq!(
        actions(&entries),
        ["chart.access", "encounter.updated", "phi.read"]
    );
    let said = json!({ "fields": ["signedAt", "signedById"], "signed": true });
    assert_eq!(Value::from(noted(&entries, "encounter.updated")), said);
}

#[tokio::test]
async fn there_is_no_signature_before_a_visit_is_over_or_when_it_never_was() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    for (status, name) in [
        (Planned, "PLANNED"),
        (InProgress, "IN_PROGRESS"),
        (OnHold, "ON_HOLD"),
        (Cancelled, "CANCELLED"),
        (EnteredInError, "ENTERED_IN_ERROR"),
    ] {
        let visit = visit(&demo, status).await;
        let answer = clinician
            .post(&path::sign_encounter(visit), &json!({}))
            .await;
        assert_eq!(answer.status, 409, "{name}: {answer}");
        let expected =
            format!("A visit in {name} cannot move to COMPLETED. It can move to: nothing.");
        assert_eq!(answer.problem().unwrap().detail, expected);
        let there = kept(&demo, visit).await;
        assert_eq!(
            (there.signed_at, there.signed_by_id),
            (None, None),
            "{name}"
        );
    }
}

/// It is refused and not answered as if it were the first one again. Whoever sends it believes that their
/// name is under the visit, and it is not.
#[tokio::test]
async fn a_second_signature_is_refused_and_the_first_one_stays() {
    let demo = demo().await;
    let first = demo.signed_in_as("clinician");
    let second = demo.signed_in(other_clinician(&demo).await);
    let visit = visit(&demo, Completed).await;
    let path = path::sign_encounter(visit);
    assert_eq!(first.post(&path, &json!({})).await.status, 200);
    let signed = kept(&demo, visit).await;
    assert_eq!(signed.signed_by_id, Some(first.user));
    for person in [&second, &first] {
        let answer = person.post(&path, &json!({})).await;
        assert_eq!(answer.status, 409, "{answer}");
        let detail = answer.problem().unwrap().detail;
        let expected =
            "A visit's signature in SIGNED cannot move to SIGNED. It can move to: nothing.";
        assert_eq!(detail, expected);
        assert_eq!(kept(&demo, visit).await, signed);
    }
}

#[tokio::test]
async fn of_two_signatures_at_the_same_moment_one_is_the_first() {
    let demo = demo().await;
    let first = demo.signed_in_as("clinician");
    let second = demo.signed_in(other_clinician(&demo).await);
    for _ in 0..5 {
        let visit = visit(&demo, Completed).await;
        let (path, nothing) = (path::sign_encounter(visit), json!({}));
        let (one, other) = tokio::join!(first.post(&path, &nothing), second.post(&path, &nothing));
        let signed = match (one.status, other.status) {
            (200, 409) => first.user,
            (409, 200) => second.user,
            both => panic!("{both:?}: {:?}", demo.log()),
        };
        assert_eq!(kept(&demo, visit).await.signed_by_id, Some(signed));
    }
}

#[tokio::test]
async fn a_booking_has_one_visit_and_no_more() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let theirs = Filter::default().is("patientId", exampla(&demo).await);
    let booking = demo.rows::<Appointment>(&theirs).await.unwrap().remove(0);
    let visit = json!({
        "facilityId": booking.facility_id,
        "patientId": booking.patient_id,
        "providerId": booking.provider_id,
        "appointmentId": booking.id,
        "startedAt": days_ago(0),
    });
    assert_eq!(clinician.post(path::ENCOUNTERS, &visit).await.status, 201);
    let (answer, entries) = entries_of(&demo, clinician.post(path::ENCOUNTERS, &visit)).await;
    assert_eq!(answer.status, 409, "{answer}");
    assert_eq!(
        answer.problem().unwrap().detail,
        "This appointment has a visit already."
    );
    assert!(entries.is_empty(), "{:?}", actions(&entries));
    let visits = Filter::default().is("appointmentId", booking.id);
    assert_eq!(demo.rows::<Encounter>(&visits).await.unwrap().len(), 1);
}

/// When it began cannot be changed, so whatever says when it ended is held against what is there.
#[tokio::test]
async fn a_visit_does_not_end_before_it_began() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let visit = visit(&demo, InProgress).await;
    let began = kept(&demo, visit).await.started_at;
    let path = path::encounter(visit);
    let answer = clinician
        .patch(&path, &json!({ "endedAt": days_ago(3) }))
        .await;
    assert_eq!(answer.status, 422, "{answer}");
    let said = answer.problem().unwrap().errors.remove(0);
    assert_eq!(said.path, "endedAt");
    assert_eq!(said.message, "endedAt must not precede startedAt");
    assert_eq!(kept(&demo, visit).await.ended_at, None);

    let answer = clinician.patch(&path, &json!({ "endedAt": began })).await;
    assert_eq!(answer.status, 200, "{answer}");
    assert_eq!(kept(&demo, visit).await.ended_at, Some(began));
}
