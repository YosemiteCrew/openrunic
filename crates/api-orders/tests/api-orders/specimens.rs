//! Specimens, from the label on the tube to the laboratory that can or cannot use it.

use openrunic_api_core::Kind;
use openrunic_api_orders::{path, specimens::SpecimenAnswer};
use openrunic_database::tables::orders::{ServiceRequest, Specimen, SpecimenStatus};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Clinic, changes_only, finds, just, refused, says, told, with, wrong};

/// A specimen from Testina with this to say about it.
async fn specimen(clinic: &Clinic, more: Value) -> Specimen {
    clinic.add(clinic.testina.new_specimen(), more).await
}

#[tokio::test]
async fn a_specimen_gets_the_usual_where_nothing_is_said() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let new = clinic.testina.new_specimen();
    let answer = doctor.post(path::SPECIMENS, &new).await;
    let specimen: SpecimenAnswer = told(&answer, 201);
    let address = path::specimen(specimen.id);
    assert_eq!(answer.header("location"), address);

    let usual = json!({
        "id": specimen.id,
        "serviceRequestId": null,
        "status": "AVAILABLE",
        "accessionNumber": null,
        "collectionMethodCode": null,
        "bodySiteCode": null,
        "collectedAt": null,
        "collectedById": null,
        "receivedAt": null,
        "containerType": null,
        "volumeValue": null,
        "volumeUnit": null,
        "rejectionReason": null,
        "note": null,
        "createdAt": specimen.created_at,
        "updatedAt": specimen.updated_at,
    });
    assert_eq!(told::<Value>(&answer, 201), with(new, usual));
    assert_eq!(
        told::<SpecimenAnswer>(&doctor.get(&address).await, 200),
        specimen
    );
}

#[tokio::test]
async fn everything_that_is_said_about_a_specimen_is_kept() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let order: ServiceRequest = clinic.add(clinic.testina.new_order(), json!({})).await;
    let all = json!({
        "serviceRequestId": order.id,
        "status": "UNSATISFACTORY",
        "accessionNumber": "ACC-000114",
        "collectionMethodCode": "129300006",
        "bodySiteCode": "368208006",
        "collectedAt": "2026-08-12T08:00:00.000Z",
        "collectedById": clinic.testina.doctor,
        // It may arrive in the moment in which it was taken, when both were written down afterwards.
        "receivedAt": "2026-08-12T08:00:00.000Z",
        "containerType": "EDTA tube",
        "volumeValue": 4.5,
        "volumeUnit": "mL",
        "rejectionReason": "Haemolysed on arrival.",
        "note": "Drawn from the left antecubital fossa.",
    });
    let all = with(clinic.testina.new_specimen(), all);
    let answer = doctor.post(path::SPECIMENS, &all).await;
    says(&answer, 201, &all);
    says(&doctor.get(answer.header("location")).await, 200, &all);
}

#[tokio::test]
async fn no_two_specimens_have_the_same_number() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let numbered = |chart: Value, number| with(chart, json!({ "accessionNumber": number }));
    let taken = "A specimen with accession number ACC-000114 already exists.";
    let first = numbered(clinic.testina.new_specimen(), "ACC-000114");
    assert_eq!(doctor.post(path::SPECIMENS, &first).await.status, 201);
    let second = numbered(clinic.dummonde.new_specimen(), "ACC-000114");
    let problem = refused(&doctor.post(path::SPECIMENS, &second).await, 409);
    assert_eq!(
        (problem.kind, problem.detail.as_str()),
        (Kind::Conflict, taken)
    );

    let other = specimen(&clinic, json!({ "accessionNumber": "ACC-000115" })).await;
    let change = json!({ "accessionNumber": "ACC-000114", "note": "Relabelled." });
    let answer = doctor.patch(&path::specimen(other.id), &change).await;
    assert_eq!(refused(&answer, 409).detail, taken);
    assert_eq!(clinic.row::<Specimen>(other.id).await, other);
}

#[tokio::test]
async fn any_number_of_specimens_may_be_without_one() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    for _ in 0..2 {
        let answer = doctor
            .post(path::SPECIMENS, &clinic.testina.new_specimen())
            .await;
        assert_eq!(answer.status, 201, "{answer}");
    }
}

#[tokio::test]
async fn a_correction_of_a_specimen_changes_what_it_names_and_nothing_else() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let address = path::specimen(specimen(&clinic, json!({})).await.id);
    for change in [
        json!({
            "accessionNumber": "ACC-000116",
            "collectionMethodCode": "129300006",
            "bodySiteCode": "368208006",
            "collectedAt": "2026-08-12T08:00:00.000Z",
            "collectedById": clinic.testina.doctor,
            "containerType": "EDTA tube",
            "volumeValue": 3.5,
            "volumeUnit": "mL",
            "note": "Second attempt.",
        }),
        json!({ "accessionNumber": "ACC-000117" }),
        json!({ "note": "Third attempt." }),
    ] {
        changes_only(&doctor, &address, &change).await;
    }
}

#[tokio::test]
async fn whether_a_specimen_can_be_used_cannot_be_corrected() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let specimen = specimen(&clinic, json!({})).await;
    let address = path::specimen(specimen.id);
    for change in [
        json!({ "status": "UNSATISFACTORY" }),
        json!({ "rejectionReason": "Haemolysed." }),
        json!({ "receivedAt": "2026-08-12T08:00:00.000Z" }),
        json!({ "patientId": clinic.dummonde.patient }),
    ] {
        let named = with(json!({ "note": "And something else." }), change.clone());
        let answer = doctor.patch(&address, &named).await;
        assert_eq!(refused(&answer, 422).errors.len(), 1, "{change}: {answer}");
    }
    let nothing = doctor.patch(&address, &json!({})).await;
    assert_eq!(
        wrong(&nothing),
        [": the patch must change at least one field"]
    );
    assert_eq!(clinic.row::<Specimen>(specimen.id).await, specimen);
}

#[tokio::test]
async fn specimens_are_found_by_what_they_are_for_and_by_their_number() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let order: ServiceRequest = clinic.add(clinic.dummonde.new_order(), json!({})).await;
    let first = json!({
        "accessionNumber": "ACC-000114",
        "collectedAt": "2026-08-12T08:00:00.000Z",
        "createdAt": "2026-08-20T09:00:00.000Z",
    });
    let one = specimen(&clinic, first).await.id;
    let second = json!({
        "serviceRequestId": order.id,
        "status": "UNSATISFACTORY",
        "accessionNumber": "ACC-0001145",
        "rejectionReason": "Haemolysed.",
        "collectedAt": "2026-08-18T08:00:00.000Z",
        "createdAt": "2026-08-19T09:00:00.000Z",
    });
    let second: Specimen = clinic.add(clinic.dummonde.new_specimen(), second).await;
    let two = second.id;
    let not_taken = json!({ "createdAt": "2026-08-21T09:00:00.000Z" });
    let three = specimen(&clinic, not_taken).await.id;

    let of_testina = format!("patientId={}", clinic.testina.patient);
    let of_the_order = format!("serviceRequestId={}", order.id);
    let questions: [(&str, &[Uuid]); 10] = [
        // One that nobody has taken yet comes last, and the other way round first.
        ("", &[one, two, three]),
        (&of_testina, &[one, three]),
        (&of_the_order, &[two]),
        ("status=UNSATISFACTORY", &[two]),
        ("accessionNumber=ACC-000114", &[one]),
        ("accessionNumber=ACC-00011", &[]),
        ("sort=collectedAt", &[one, two, three]),
        ("sort=collectedAt&order=desc", &[three, two, one]),
        ("sort=createdAt", &[two, one, three]),
        ("sort=createdAt&order=desc", &[three, one, two]),
    ];
    finds(&doctor, path::SPECIMENS, &[one, two, three], &questions).await;
}

#[tokio::test]
async fn a_specimen_arrives_after_it_was_taken() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let taken = json!({ "collectedAt": "2026-08-12T08:00:00.000Z" });
    let step = path::receive_specimen(specimen(&clinic, taken).await.id);
    let mut arrived = None;
    // A label that is scanned a second time says when that was.
    for _ in 0..2 {
        let before = Instant::now();
        let now = told::<SpecimenAnswer>(&just(&doctor, &step).await, 200);
        assert!(now.received_at >= Some(before) && now.received_at <= Some(Instant::now()));
        assert!(now.received_at >= arrived);
        assert_eq!(now.status, SpecimenStatus::Available);
        arrived = now.received_at;
    }

    let not_taken = specimen(&clinic, json!({})).await;
    let problem = refused(
        &just(&doctor, &path::receive_specimen(not_taken.id)).await,
        409,
    );
    assert_eq!(problem.kind, Kind::Conflict);
    let refusal = "That specimen has no collection time, so it cannot be received.";
    assert_eq!(problem.detail, refusal);
    assert_eq!(clinic.row::<Specimen>(not_taken.id).await, not_taken);
}

#[tokio::test]
async fn a_specimen_is_turned_down_once_and_with_a_reason() {
    use SpecimenStatus::{Available, EnteredInError, Unavailable, Unsatisfactory};
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let reason = json!({ "rejectionReason": "Haemolysed on arrival." });
    for (from, refusal) in [
        (Available, None),
        (Unavailable, None),
        (
            Unsatisfactory,
            Some(
                "A specimen in UNSATISFACTORY cannot move to UNSATISFACTORY. It can move to: \
                 ENTERED_IN_ERROR.",
            ),
        ),
        (
            EnteredInError,
            Some(
                "A specimen in ENTERED_IN_ERROR cannot move to UNSATISFACTORY. It can move to: \
                 nothing.",
            ),
        ),
    ] {
        let before = json!({ "status": from, "rejectionReason": "Clotted." });
        let specimen = specimen(&clinic, before).await;
        let answer = doctor
            .post(&path::reject_specimen(specimen.id), &reason)
            .await;
        let now: Specimen = clinic.row(specimen.id).await;
        if let Some(refusal) = refusal {
            let problem = refused(&answer, 409);
            assert_eq!(problem.kind, Kind::InvalidTransition);
            assert_eq!(problem.detail, refusal);
            assert_eq!(now, specimen);
        } else {
            says(
                &answer,
                200,
                &with(reason.clone(), json!({ "status": "UNSATISFACTORY" })),
            );
            assert_eq!(told::<SpecimenAnswer>(&answer, 200), now.into());
        }
    }
}

#[tokio::test]
async fn whoever_turns_a_specimen_down_has_to_say_why() {
    let clinic = Clinic::open().await;
    let doctor = clinic.doctor();
    let specimen = specimen(&clinic, json!({})).await;
    let step = path::reject_specimen(specimen.id);
    for answer in [
        just(&doctor, &step).await,
        doctor.post(&step, &json!({})).await,
        doctor.post(&step, &json!({ "rejectionReason": "" })).await,
    ] {
        let issues = refused(&answer, 422).errors;
        let places: Vec<_> = issues.iter().map(|issue| issue.path.as_str()).collect();
        assert_eq!(places, ["rejectionReason"], "{answer}");
    }
    assert_eq!(clinic.row::<Specimen>(specimen.id).await, specimen);
}
