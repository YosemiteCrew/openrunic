//! A prescription on its way to the pharmacy, and what becomes of it when the network answers late, not
//! at all, or something else than expected.

use std::{sync::Arc, time::Duration};

use openrunic_adapters::{
    BoxFuture, Event, Failure, Feature, Host, ItemOutcome, LogEntry, MisconfiguredReason,
    UnauthorizedReason, mock,
};
use openrunic_api_core::testing::{Answered, Demo};
use openrunic_api_medications::{path, prescriptions::PrescriptionAnswer, routes};
use openrunic_database::{
    Filter,
    tables::clinical::{
        MedicationRequest,
        MedicationRequestStatus::{self, Cancelled, Signed, Transmitted},
    },
};
use serde_json::{Value, json};
use tokio::sync::Notify;
use uuid::Uuid;

use crate::support::{Told, as_kept, at, config, connected, detail, entries, prescribed, testina};

type Answer = PrescriptionAnswer;

/// When the network took a prescription.
const TAKEN: &str = "2026-04-01T09:15:00.000Z";

/// The network takes a prescription.
fn taken(reference: &str, status: &str) -> Value {
    json!({ "transmissionRef": reference, "status": status, "acceptedAt": TAKEN })
}

/// The network says what became of one.
fn became(reference: &str, status: &str, at: &str) -> Value {
    let history = json!([{ "status": status, "at": at }]);
    json!({ "transmissionRef": reference, "status": status, "updatedAt": at, "history": history })
}

/// The network says what came of taking one back.
fn recalled(reference: &str, status: &str) -> Value {
    json!({ "transmissionRef": reference, "status": status, "requestedAt": TAKEN })
}

/// What is different about a prescription that the network has.
fn on_its_way() -> Value {
    json!({ "erxRef": "net-1" })
}

/// What is different about one that the pharmacy has.
fn at_the_pharmacy() -> Value {
    json!({ "status": "TRANSMITTED", "erxRef": "net-1", "transmittedAt": "2026-03-03T09:00:00.000Z" })
}

/// Everything about a prescription that sending it can change.
fn state(answer: &Answered) -> (MedicationRequestStatus, Option<String>, Option<String>) {
    assert_eq!(answer.status, 200, "{answer}");
    let answer: Answer = answer.json().unwrap();
    (
        answer.status,
        answer.erx_ref,
        answer.transmitted_at.map(|at| at.to_string()),
    )
}

fn known_as(reference: &str) -> Option<String> {
    Some(reference.to_owned())
}

#[tokio::test]
async fn the_network_is_told_everything_that_is_on_the_prescription() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let prescription = prescribed(&demo, patient, json!({})).await;
    network.says(taken("net-1", "queued"));
    assert_eq!(
        clinician
            .post(&path::transmit(prescription.id), &())
            .await
            .status,
        200
    );
    let sent = json!({
        "prescriptionId": prescription.id,
        "patientRef": patient,
        "prescriberRef": clinician.user,
        "pharmacyRef": "1234567",
        "drugCode": "308189",
        "drugCodeSystem": "http://www.nlm.nih.gov/research/umls/rxnorm",
        "display": prescription.display,
        "sigText": "Take 1 capsule by mouth three times daily for 7 days",
        "quantity": 21.0,
        "quantityUnit": "capsule",
        "refills": 0,
        "daysSupply": 7,
        "dispenseAsWritten": true,
        // When the prescriber wrote it, and not when somebody touched it last.
        "writtenAt": "2026-03-02T08:00:00.000Z",
    });
    assert_eq!(network.asked(), [("transmitPrescription", sent)]);
}

#[tokio::test]
async fn a_medicine_without_an_rxnorm_code_goes_by_its_ndc_code() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let changes = json!({ "rxnormCode": null, "daysSupply": null });
    let prescription = prescribed(&demo, testina(&demo).await, changes).await;
    network.says(taken("net-1", "queued"));
    assert_eq!(
        clinician
            .post(&path::transmit(prescription.id), &())
            .await
            .status,
        200
    );
    let (_, sent) = network.asked().remove(0);
    assert_eq!(sent["drugCode"], "0093-4155-73");
    assert_eq!(sent["drugCodeSystem"], "http://hl7.org/fhir/sid/ndc");
    assert_eq!(sent.get("daysSupply"), None);
}

#[tokio::test]
async fn a_prescription_goes_out_once_and_is_asked_about_after_that() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let prescription = prescribed(&demo, testina(&demo).await, json!({})).await;
    let address = path::transmit(prescription.id);

    // The network has it, and the pharmacy does not.
    network.says(taken("net-1", "queued"));
    let queued = clinician.post(&address, &()).await;
    assert_eq!(state(&queued), (Signed, known_as("net-1"), None));

    // Nothing is new, so nothing is written.
    network.says(became("net-1", "queued", "2026-04-01T09:16:00.000Z"));
    let still = clinician.post(&address, &()).await;
    assert_eq!(still.text(), queued.text());

    // It left at the time the network says, and not when somebody asked.
    network.says(became("net-1", "transmitted", "2026-04-01T09:20:00.000Z"));
    let sent = clinician.post(&address, &()).await;
    let left = Some("2026-04-01T09:20:00.000Z".to_owned());
    assert_eq!(state(&sent), (Transmitted, known_as("net-1"), left));

    // It left when it left, whatever happens to it afterwards.
    network.says(became("net-1", "filled", "2026-04-02T11:45:00.000Z"));
    let filled = clinician.post(&address, &()).await;
    assert_eq!(filled.text(), sent.text());

    let asked = network.asked();
    let names: Vec<_> = asked.iter().map(|(name, _)| *name).collect();
    let ask = "getTransmissionStatus";
    assert_eq!(names, ["transmitPrescription", ask, ask, ask]);
    assert!(
        asked[1..]
            .iter()
            .all(|(_, sent)| *sent == json!({ "transmissionRef": "net-1" }))
    );

    let changes = entries(&demo, "medication.request.updated").await;
    let fields: Vec<_> = changes
        .iter()
        .map(|entry| entry.metadata.clone().unwrap())
        .collect();
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0]["fields"], json!(["erxRef"]));
    assert_eq!(fields[0].get("statusTo"), None);
    assert_eq!(
        (&fields[1]["statusFrom"], &fields[1]["statusTo"]),
        (&json!("SIGNED"), &json!("TRANSMITTED"))
    );
}

#[tokio::test]
async fn a_network_may_say_at_once_what_became_of_a_prescription() {
    let taken_at = Some(TAKEN.to_owned());
    for (says, expected) in [
        (
            "transmitted",
            (Transmitted, known_as("net-1"), taken_at.clone()),
        ),
        ("filled", (Transmitted, known_as("net-1"), taken_at)),
        ("cancelled", (Cancelled, known_as("net-1"), None)),
        ("cancel_requested", (Signed, known_as("net-1"), None)),
    ] {
        let network = Told::new(&[]);
        let demo = connected(network.clone(), false).await;
        let prescription = prescribed(&demo, testina(&demo).await, json!({})).await;
        network.says(taken("net-1", says));
        let clinician = demo.signed_in_as("clinician");
        let answer = clinician.post(&path::transmit(prescription.id), &()).await;
        assert_eq!(state(&answer), expected, "{says}");
    }
}

/// A record that came from another system can have the time without the state.
#[tokio::test]
async fn the_time_it_was_sent_is_written_once() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let left = "2026-03-03T09:00:00.000Z";
    let changes = json!({ "erxRef": "net-1", "transmittedAt": left });
    let prescription = prescribed(&demo, testina(&demo).await, changes).await;
    network.says(became("net-1", "transmitted", TAKEN));
    let answer = clinician.post(&path::transmit(prescription.id), &()).await;
    assert_eq!(
        state(&answer),
        (Transmitted, known_as("net-1"), Some(left.to_owned()))
    );
}

#[tokio::test]
async fn two_requests_at_once_send_a_prescription_once() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let prescription = prescribed(&demo, testina(&demo).await, json!({})).await;
    let address = path::transmit(prescription.id);

    let asked = Arc::new(Notify::new());
    let begun = Arc::clone(&asked);
    network.does(async move {
        begun.notify_one();
        // Long enough for the other one to ask as well, if anything let it.
        tokio::time::sleep(Duration::from_millis(300)).await;
        Ok(taken("net-1", "queued"))
    });
    network.says(became("net-1", "queued", TAKEN));
    let (first, second) = tokio::join!(clinician.post(&address, &()), async {
        asked.notified().await;
        clinician.post(&address, &()).await
    });
    assert_eq!(state(&first), (Signed, known_as("net-1"), None));
    assert_eq!(state(&second), (Signed, known_as("net-1"), None));
    assert_eq!(
        network.questions(),
        ["transmitPrescription", "getTransmissionStatus"]
    );
}

#[tokio::test]
async fn whoever_cancels_a_prescription_that_is_just_being_sent_takes_it_back() {
    let network = Told::new(&[Feature::Cancel]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let prescription = prescribed(&demo, testina(&demo).await, json!({})).await;

    let asked = Arc::new(Notify::new());
    let begun = Arc::clone(&asked);
    network.does(async move {
        begun.notify_one();
        tokio::time::sleep(Duration::from_millis(300)).await;
        Ok(taken("net-1", "transmitted"))
    });
    network.says(recalled("net-1", "cancelled"));
    let [transmit, cancel] = [path::transmit, path::cancel].map(|step| step(prescription.id));
    let (sent, cancelled) = tokio::join!(clinician.post(&transmit, &()), async {
        asked.notified().await;
        clinician.post(&cancel, &()).await
    });
    let left = Some(TAKEN.to_owned());
    assert_eq!(state(&sent), (Transmitted, known_as("net-1"), left.clone()));
    // Without its turn it would have been cancelled here alone, with the pharmacy none the wiser.
    assert_eq!(state(&cancelled), (Cancelled, known_as("net-1"), left));
    assert_eq!(
        network.questions(),
        ["transmitPrescription", "cancelPrescription"]
    );
}

/// Whoever sends or cancels a prescription at the same moment asked for that before anybody could know that
/// the network does not answer.
#[tokio::test]
async fn nothing_goes_on_by_itself_when_nobody_knows_whether_a_prescription_was_sent() {
    let network = Told::new(&[Feature::Cancel]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let find_out = "Somebody was busy with this prescription just now, and nothing says that the prescribing \
        network has it. Find out what came of that before you send it or cancel it.";
    for (step, afterwards) in [
        (path::transmit as fn(Uuid) -> String, Signed),
        (path::cancel, Cancelled),
    ] {
        let prescription = prescribed(&demo, patient, json!({})).await;
        let [transmit, step] = [path::transmit(prescription.id), step(prescription.id)];
        let asked = Arc::new(Notify::new());
        let begun = Arc::clone(&asked);
        network.does(async move {
            begun.notify_one();
            // Long enough for the other one to ask as well, also where many tests run at once.
            tokio::time::sleep(Duration::from_secs(3)).await;
            Err(Failure::Timeout { after_ms: 3000 })
        });
        let (first, second) = tokio::join!(clinician.post(&transmit, &()), async {
            asked.notified().await;
            clinician.post(&step, &()).await
        });
        assert_eq!(first.status, 502, "{first}");
        assert_eq!((second.status, detail(&second).as_str()), (409, find_out));
        assert_eq!(as_kept(&demo, prescription.id).await, prescription);

        // Whoever knows more now can go on.
        network.says(taken("net-1", "queued"));
        let answer = clinician.post(&step, &()).await;
        assert_eq!(state(&answer).0, afterwards);
    }
    assert_eq!(network.questions(), ["transmitPrescription"; 3]);
}

/// Changes a prescription behind the back of the API while the network is being asked about it, which
/// also shows that nothing in the database waits for the network.
async fn changed_meanwhile(
    network: &Told,
    demo: &Demo,
    id: Uuid,
    says: Value,
    change: Value,
) -> Answered {
    let [asked, changed] = [(); 2].map(|()| Arc::new(Notify::new()));
    let (begun, over) = (Arc::clone(&asked), Arc::clone(&changed));
    network.does(async move {
        begun.notify_one();
        over.notified().await;
        Ok(says)
    });
    let clinician = demo.signed_in_as("clinician");
    let address = path::transmit(id);
    let (answer, ()) = tokio::join!(clinician.post(&address, &()), async {
        asked.notified().await;
        let practice = demo.open().await.unwrap();
        let this = Filter::default().is("id", id);
        practice
            .update::<MedicationRequest>(&this, &change)
            .await
            .unwrap();
        practice.commit().await.unwrap();
        changed.notify_one();
    });
    answer
}

#[tokio::test]
async fn what_was_decided_while_the_network_was_asked_stays_decided() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let prescription = prescribed(&demo, testina(&demo).await, json!({})).await;
    let cancelled = json!({ "status": "CANCELLED" });
    let says = taken("net-1", "transmitted");
    let answer = changed_meanwhile(&network, &demo, prescription.id, says, cancelled).await;
    // The reference is kept all the same. Without it nobody could take it back any more.
    assert_eq!(state(&answer), (Cancelled, known_as("net-1"), None));
}

#[tokio::test]
async fn a_second_reference_does_not_replace_the_first() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let expected = "The prescribing network speaks of another transmission than the record does, so it \
        may have this prescription twice. The record is unchanged; telephone the pharmacy.";

    let prescription = prescribed(&demo, patient, json!({})).await;
    let sent_already = json!({ "erxRef": "net-1" });
    let says = taken("net-2", "transmitted");
    let answer = changed_meanwhile(&network, &demo, prescription.id, says, sent_already).await;
    assert_eq!((answer.status, detail(&answer).as_str()), (502, expected));
    let kept = as_kept(&demo, prescription.id).await;
    assert_eq!(
        (kept.erx_ref.as_deref(), kept.status),
        (Some("net-1"), Signed)
    );
    // Whoever telephones the pharmacy finds there what the network calls the other one.
    let log = demo.log();
    let is_told = |line: &String| line.ends_with(": the network speaks of net-2");
    assert!(log.iter().any(is_told), "{log:?}");

    let prescription = prescribed(&demo, patient, on_its_way()).await;
    network.says(became("net-2", "transmitted", TAKEN));
    let answer = clinician.post(&path::transmit(prescription.id), &()).await;
    assert_eq!((answer.status, detail(&answer).as_str()), (502, expected));
    assert_eq!(as_kept(&demo, prescription.id).await, prescription);
}

/// Everything that can go wrong at the network, and whether it can have the prescription afterwards.
fn failures() -> Vec<(Failure, &'static str)> {
    let refused = "The prescribing network refused the prescription. It has not been sent.";
    let not_set_up = "The prescribing network is not configured for this deployment. The prescription has not been sent.";
    let nobody_knows = "The prescribing network did not say whether it has this prescription. Ask the \
        pharmacy before you send it again or cancel it.";
    let paths = || vec!["secretPath".to_owned()];
    let outcome = ItemOutcome {
        item_ref: "secretPath".to_owned(),
        accepted: false,
        reason_code: None,
    };
    vec![
        (
            Failure::Unavailable {
                retry_after_ms: Some(1000),
            },
            "The prescribing network did not answer. The prescription has not been sent; try again.",
        ),
        (
            Failure::Rejected {
                reason_code: "secret_reason".to_owned(),
            },
            refused,
        ),
        (
            Failure::InvalidRequest {
                issue_paths: paths(),
            },
            refused,
        ),
        (
            Failure::UnsupportedOperation {
                feature: Feature::Epcs,
            },
            refused,
        ),
        (
            Failure::Unauthorized {
                reason: UnauthorizedReason::BadSignature,
            },
            not_set_up,
        ),
        (
            Failure::Misconfigured {
                reason: MisconfiguredReason::Schema,
                issue_paths: paths(),
            },
            not_set_up,
        ),
        (Failure::Timeout { after_ms: 600_000 }, nobody_knows),
        (
            Failure::MalformedResponse {
                issue_paths: paths(),
            },
            nobody_knows,
        ),
        (
            Failure::Partial {
                outcomes: vec![outcome],
            },
            nobody_knows,
        ),
    ]
}

#[tokio::test]
async fn whoever_sends_a_prescription_is_told_whether_the_network_can_have_it() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let prescription = prescribed(&demo, testina(&demo).await, json!({})).await;
    for (failure, expected) in failures() {
        let (kind, told) = (failure.kind(), failure.clone());
        network.does(async { Err(told) });
        let so_far = demo.log().len();
        let answer = clinician.post(&path::transmit(prescription.id), &()).await;
        assert_eq!(
            (answer.status, detail(&answer).as_str()),
            (502, expected),
            "{failure:?}"
        );
        // Why is for the log, and not for the screen.
        assert!(!answer.text().contains("secret"), "{answer}");
        let log = demo.log().split_off(so_far).join("\n");
        assert!(log.contains(kind), "{failure:?}: {log}");
        assert_eq!(as_kept(&demo, prescription.id).await, prescription);
    }
    // An answer that is none.
    network.says(json!({ "transmissionRef": "net-1" }));
    let answer = clinician.post(&path::transmit(prescription.id), &()).await;
    assert!(
        detail(&answer).contains("did not say whether it has this prescription"),
        "{answer}"
    );
    assert_eq!(as_kept(&demo, prescription.id).await, prescription);
    assert_eq!(entries(&demo, "medication.request.updated").await, []);
}

/// Whoever writes an adapter can forget to make a code of what the network says about somebody.
#[tokio::test]
async fn what_the_network_says_in_its_own_words_is_not_in_the_log() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let prescription = prescribed(&demo, testina(&demo).await, json!({})).await;
    network.does(async { Err(Failure::rejected("Testina Patientsson is not covered")) });
    let answer = clinician.post(&path::transmit(prescription.id), &()).await;
    let refused = "The prescribing network refused the prescription. It has not been sent.";
    assert_eq!((answer.status, detail(&answer).as_str()), (502, refused));
    let log = demo.log().join("\n");
    assert!(
        log.contains(": erx.transmitPrescription: rejected (not_a_code)"),
        "{log}"
    );
    assert!(!log.contains("Patientsson"), "{log}");
}

#[tokio::test]
async fn a_prescription_that_the_network_rejects_can_be_corrected_and_sent() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let prescription = prescribed(&demo, testina(&demo).await, json!({})).await;
    let address = path::transmit(prescription.id);
    network.says(taken("net-1", "rejected"));
    let answer = clinician.post(&address, &()).await;
    let expected = "The prescribing network rejected this prescription. It has not been sent, and the \
        record is unchanged.";
    assert_eq!((answer.status, detail(&answer).as_str()), (502, expected));
    assert_eq!(as_kept(&demo, prescription.id).await, prescription);

    network.says(taken("net-2", "queued"));
    let answer = clinician.post(&address, &()).await;
    assert_eq!(state(&answer), (Signed, known_as("net-2"), None));
    assert_eq!(network.questions(), ["transmitPrescription"; 2]);
}

#[tokio::test]
async fn a_prescription_that_is_lost_on_its_way_is_not_shown_as_if_it_were_still_there() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let rejected = "The prescribing network has rejected this prescription after it was sent, so the \
        pharmacy does not get it. The record is unchanged; print it or telephone the pharmacy.";
    let unknown = "The prescribing network did not say what became of this prescription. It was sent, and \
        the record is unchanged; ask again later.";
    for changes in [on_its_way(), at_the_pharmacy()] {
        let prescription = prescribed(&demo, patient, changes).await;
        let address = path::transmit(prescription.id);
        network.says(became("net-1", "rejected", TAKEN));
        let answer = clinician.post(&address, &()).await;
        assert_eq!((answer.status, detail(&answer).as_str()), (502, rejected));
        for (failure, _) in failures() {
            network.does(async { Err(failure) });
            let answer = clinician.post(&address, &()).await;
            // It was sent. Whoever reads that it was not would send it again.
            assert_eq!((answer.status, detail(&answer).as_str()), (502, unknown));
        }
        assert_eq!(as_kept(&demo, prescription.id).await, prescription);
    }
    assert!(!network.questions().contains(&"transmitPrescription"));
}

/// Whoever reads that they should print a prescription does so, and this one is not to be handed out.
#[tokio::test]
async fn nobody_is_told_to_print_a_prescription_that_is_over() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    for status in ["CANCELLED", "COMPLETED", "STOPPED", "ERROR"] {
        let changes = json!({ "status": status, "erxRef": "net-1" });
        let prescription = prescribed(&demo, patient, changes).await;
        network.says(became("net-1", "rejected", TAKEN));
        let answer = clinician.post(&path::transmit(prescription.id), &()).await;
        assert_eq!(answer.status, 200, "{status}: {answer}");
        assert_eq!(answer.json::<Answer>().unwrap(), prescription.into());
    }
}

/// The network says this, and just then somebody holds the row for longer than anybody waits for one.
async fn while_somebody_is_busy(
    demo: &Demo,
    prescription: Uuid,
    says: Value,
) -> impl Future<Output = Result<Value, Failure>> + use<> {
    let colleague = demo.open().await.unwrap();
    async move {
        let this = Filter::default().is("id", prescription);
        colleague.hold::<MedicationRequest>(&this).await.unwrap();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            drop(colleague);
        });
        Ok(says)
    }
}

#[tokio::test]
async fn what_the_network_has_done_gets_into_the_record_although_somebody_is_busy_with_it() {
    let network = Told::new(&[Feature::Cancel]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let id = prescribed(&demo, testina(&demo).await, json!({})).await.id;

    network.does(while_somebody_is_busy(&demo, id, taken("net-1", "queued")).await);
    let answer = clinician.post(&path::transmit(id), &()).await;
    assert_eq!(state(&answer), (Signed, known_as("net-1"), None));
    // So the next one who wants to send it only asks about it.
    network.says(became("net-1", "queued", TAKEN));
    let answer = clinician.post(&path::transmit(id), &()).await;
    assert_eq!(answer.status, 200, "{answer}");

    network.does(while_somebody_is_busy(&demo, id, recalled("net-1", "cancelled")).await);
    let answer = clinician.post(&path::cancel(id), &()).await;
    assert_eq!(state(&answer), (Cancelled, known_as("net-1"), None));

    let questions = [
        "transmitPrescription",
        "getTransmissionStatus",
        "cancelPrescription",
    ];
    assert_eq!(network.questions(), questions);
    let changes = entries(&demo, "medication.request.updated").await;
    assert_eq!(changes.len(), 2, "{changes:?}");
}

#[tokio::test]
async fn whoever_sent_a_prescription_is_told_when_the_record_cannot_say_so() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let prescription = prescribed(&demo, testina(&demo).await, json!({})).await;
    let address = path::transmit(prescription.id);
    let colleague = demo.open().await.unwrap();
    let this = Filter::default().is("id", prescription.id);
    network.does(async move {
        // A colleague holds the row and never lets go of it. The clock runs ahead while everybody waits.
        colleague.hold::<MedicationRequest>(&this).await.unwrap();
        tokio::spawn(async move {
            std::future::pending::<()>().await;
            drop(colleague);
        });
        tokio::time::pause();
        Ok(taken("net-1", "queued"))
    });
    let answer = clinician.post(&address, &()).await;
    tokio::time::resume();
    let expected = "The prescribing network has this prescription, and the record could not be changed to \
        say so. Do not send it again, and quote the request id when reporting this.";
    assert_eq!((answer.status, detail(&answer).as_str()), (500, expected));
    // Whoever puts it right finds there what the network calls it.
    let line = format!(
        "{} {address}: the network has it as net-1, and the record does not: ",
        answer.header("x-request-id")
    );
    let log = demo.log();
    assert!(log.iter().any(|told| told.starts_with(&line)), "{log:?}");
    assert_eq!(as_kept(&demo, prescription.id).await, prescription);
}

/// The network says this at the last moment. Ten minutes are as long as an installation can wait for it.
async fn late(says: Value) -> Result<Value, Failure> {
    // Nobody has anything to do now except to wait, so the clock runs ahead.
    tokio::time::pause();
    // Those ten minutes began a moment ago. How long ago that was depends on how busy this computer is.
    tokio::time::sleep(Duration::from_secs(10 * 60 - 1)).await;
    tokio::time::resume();
    Ok(says)
}

#[tokio::test]
async fn an_answer_is_waited_for_as_long_as_an_installation_allows() {
    let network = Told::new(&[Feature::Cancel]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let prescription = prescribed(&demo, testina(&demo).await, json!({})).await;
    network.does(late(taken("net-1", "queued")));
    let answer = clinician.post(&path::transmit(prescription.id), &()).await;
    assert_eq!(state(&answer), (Signed, known_as("net-1"), None));
    network.does(late(recalled("net-1", "cancelled")));
    let answer = clinician.post(&path::cancel(prescription.id), &()).await;
    assert_eq!(state(&answer), (Cancelled, known_as("net-1"), None));
}

#[tokio::test]
async fn what_cannot_be_sent_is_not() {
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let cannot = |from: &str, to: &str| {
        format!("A prescription in {from} cannot move to TRANSMITTED. It can move to: {to}.")
    };
    for (changes, expected) in [
        (
            json!({ "rxnormCode": null, "ndcCode": null }),
            "This prescription carries no coded drug, so it cannot be transmitted. Choose a medicine from \
             the catalogue."
                .to_owned(),
        ),
        (
            json!({ "pharmacyNcpdpId": null }),
            "This prescription names no pharmacy, so there is nowhere to transmit it to.".to_owned(),
        ),
        (json!({ "status": "DRAFT" }), cannot("DRAFT", "CANCELLED, SIGNED")),
        (json!({ "status": "PENDED" }), cannot("PENDED", "CANCELLED, SIGNED")),
        (json!({ "status": "TRANSMITTED" }), cannot("TRANSMITTED", "CANCELLED")),
        (json!({ "status": "ACTIVE" }), cannot("ACTIVE", "CANCELLED")),
        (json!({ "status": "ON_HOLD" }), cannot("ON_HOLD", "CANCELLED")),
        (json!({ "status": "CANCELLED" }), cannot("CANCELLED", "nothing")),
        (json!({ "status": "COMPLETED" }), cannot("COMPLETED", "nothing")),
        (json!({ "status": "STOPPED" }), cannot("STOPPED", "nothing")),
        (json!({ "status": "ERROR" }), cannot("ERROR", "nothing")),
    ] {
        let prescription = prescribed(&demo, patient, changes).await;
        let answer = clinician.post(&path::transmit(prescription.id), &()).await;
        assert_eq!((answer.status, detail(&answer)), (409, expected));
        assert_eq!(as_kept(&demo, prescription.id).await, prescription);
    }
    assert_eq!(network.questions(), [""; 0]);
}

#[tokio::test]
async fn a_controlled_substance_needs_a_network_that_carries_it_and_a_practice_that_may() {
    let not_carried = "This prescribing network does not carry controlled substances, so this prescription \
        cannot be sent electronically. Print it or telephone the pharmacy.";
    let not_enrolled = "This practice is not enrolled for electronic prescribing of controlled substances, \
        so this prescription cannot be sent electronically. Print it or telephone the pharmacy.";
    for (features, enrolled, expected) in [
        (&[Feature::Epcs][..], true, None),
        (&[Feature::Epcs], false, Some(not_enrolled)),
        (&[], true, Some(not_carried)),
        (&[], false, Some(not_carried)),
    ] {
        let network = Told::new(features);
        let demo = connected(network.clone(), enrolled).await;
        let clinician = demo.signed_in_as("clinician");
        let patient = testina(&demo).await;

        let controlled = json!({ "controlledSchedule": "2" });
        let controlled = prescribed(&demo, patient, controlled).await;
        if expected.is_none() {
            network.says(taken("net-1", "queued"));
        }
        let answer = clinician.post(&path::transmit(controlled.id), &()).await;
        if let Some(expected) = expected {
            assert_eq!((answer.status, detail(&answer).as_str()), (409, expected));
            assert_eq!(as_kept(&demo, controlled.id).await, controlled);
            assert_eq!(network.asked(), []);
        } else {
            assert_eq!(state(&answer), (Signed, known_as("net-1"), None));
            assert_eq!(network.asked()[0].1["controlledSchedule"], "2");
        }

        // Any other medicine is no question of that.
        let ordinary = prescribed(&demo, patient, json!({})).await;
        network.says(taken("net-2", "queued"));
        let answer = clinician.post(&path::transmit(ordinary.id), &()).await;
        assert_eq!(state(&answer), (Signed, known_as("net-2"), None));
        assert_eq!(
            network.asked().pop().unwrap().1.get("controlledSchedule"),
            None
        );

        // Neither is what became of one that was sent when that was still possible.
        let sent = json!({ "controlledSchedule": "2", "erxRef": "net-3" });
        let sent = prescribed(&demo, patient, sent).await;
        network.says(became("net-3", "transmitted", TAKEN));
        let answer = clinician.post(&path::transmit(sent.id), &()).await;
        assert_eq!(
            state(&answer),
            (Transmitted, known_as("net-3"), Some(TAKEN.to_owned()))
        );
    }
}

#[tokio::test]
async fn without_a_network_nothing_is_sent_and_nothing_changes() {
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let expected = "This deployment has no prescribing network configured, so a prescription cannot be \
        transmitted.";
    for changes in [
        json!({}),
        json!({ "status": "DRAFT" }),
        on_its_way(),
        at_the_pharmacy(),
    ] {
        let prescription = prescribed(&demo, patient, changes).await;
        let answer = clinician.post(&path::transmit(prescription.id), &()).await;
        assert_eq!((answer.status, detail(&answer).as_str()), (501, expected));
        assert_eq!(as_kept(&demo, prescription.id).await, prescription);
    }
}

#[tokio::test]
async fn a_prescription_that_was_not_sent_is_cancelled_here_alone() {
    let network = Told::new(&[Feature::Cancel]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let prescription = prescribed(&demo, testina(&demo).await, json!({})).await;
    let answer = clinician.post(&path::cancel(prescription.id), &()).await;
    assert_eq!(state(&answer), (Cancelled, None, None));
    assert_eq!(network.asked(), []);
}

#[tokio::test]
async fn a_prescription_that_was_sent_is_taken_back_before_it_is_cancelled() {
    for (changes, left) in [(on_its_way(), false), (at_the_pharmacy(), true)] {
        let network = Told::new(&[Feature::Cancel]);
        let demo = connected(network.clone(), false).await;
        let clinician = demo.signed_in_as("clinician");
        let prescription = prescribed(&demo, testina(&demo).await, changes).await;
        network.says(recalled("net-1", "cancelled"));
        let answer = clinician.post(&path::cancel(prescription.id), &()).await;
        let left = left.then(|| "2026-03-03T09:00:00.000Z".to_owned());
        assert_eq!(state(&answer), (Cancelled, known_as("net-1"), left));
        let told = json!({ "transmissionRef": "net-1", "reasonCode": "prescriber_request" });
        assert_eq!(network.asked(), [("cancelPrescription", told)]);
        let [entry] = entries(&demo, "medication.request.updated")
            .await
            .try_into()
            .unwrap();
        assert_eq!(entry.metadata.unwrap()["statusTo"], "CANCELLED");
    }
}

#[tokio::test]
async fn the_chart_does_not_say_cancelled_while_the_pharmacy_may_hand_it_out() {
    let network = Told::new(&[Feature::Cancel]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let prescription = prescribed(&demo, testina(&demo).await, at_the_pharmacy()).await;
    let address = path::cancel(prescription.id);

    let not_confirmed = "The prescribing network did not confirm that it has cancelled this prescription. \
        The record is unchanged; try again, or telephone the pharmacy.";
    let failed = failures().into_iter().map(|(failure, _)| Err(failure));
    // That another one is cancelled says nothing about this one.
    let another = Ok(recalled("net-2", "cancelled"));
    for says in failed.chain([another]) {
        network.does(async { says });
        let answer = clinician.post(&address, &()).await;
        assert_eq!(
            (answer.status, detail(&answer).as_str()),
            (502, not_confirmed)
        );
        assert_eq!(as_kept(&demo, prescription.id).await, prescription);
    }
    let only_asked = "The prescribing network has asked the pharmacy to cancel this prescription and has \
        not confirmed it. The record is unchanged; try again, or telephone the pharmacy.";
    for status in [
        "cancel_requested",
        "queued",
        "transmitted",
        "filled",
        "rejected",
    ] {
        network.says(recalled("net-1", status));
        let answer = clinician.post(&address, &()).await;
        assert_eq!(
            (answer.status, detail(&answer).as_str()),
            (409, only_asked),
            "{status}"
        );
        assert_eq!(as_kept(&demo, prescription.id).await, prescription);
    }

    // Trying again takes it back again. Asking about it would only tell that it is at the pharmacy.
    network.says(recalled("net-1", "cancelled"));
    assert_eq!(
        clinician
            .post(&address, &())
            .await
            .json::<Answer>()
            .unwrap()
            .status,
        Cancelled
    );
    assert!(
        network
            .questions()
            .iter()
            .all(|question| *question == "cancelPrescription")
    );
}

#[tokio::test]
async fn where_nobody_can_be_told_a_prescription_is_cancelled_here_alone() {
    // This network takes nothing back.
    let network = Told::new(&[]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    let prescription = prescribed(&demo, patient, on_its_way()).await;
    let answer = clinician.post(&path::cancel(prescription.id), &()).await;
    assert_eq!(state(&answer), (Cancelled, known_as("net-1"), None));
    assert_eq!(network.asked(), []);

    // It goes on saying that the pharmacy has it, and that decides nothing here.
    network.says(became("net-1", "transmitted", TAKEN));
    let asked = clinician.post(&path::transmit(prescription.id), &()).await;
    assert_eq!(asked.text(), answer.text());

    // And this installation has none any more.
    let demo = Demo::new(routes()).await.unwrap();
    let clinician = demo.signed_in_as("clinician");
    let prescription = prescribed(&demo, testina(&demo).await, at_the_pharmacy()).await;
    let answer = clinician.post(&path::cancel(prescription.id), &()).await;
    assert_eq!(answer.json::<Answer>().unwrap().status, Cancelled);
}

#[tokio::test]
async fn what_is_over_is_not_taken_back_from_the_pharmacy() {
    let network = Told::new(&[Feature::Cancel]);
    let demo = connected(network.clone(), false).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;
    for status in ["CANCELLED", "COMPLETED", "STOPPED", "ERROR"] {
        let changes = json!({ "status": status, "erxRef": "net-1" });
        let prescription = prescribed(&demo, patient, changes).await;
        let answer = clinician.post(&path::cancel(prescription.id), &()).await;
        assert_eq!(answer.status, 409, "{status}: {answer}");
        assert_eq!(as_kept(&demo, prescription.id).await, prescription);
    }
    assert_eq!(network.asked(), []);
}

/// Whoever runs the demo network. They have a secret for everything, a new one each time, and keep nothing.
struct Somebody;

impl Host for Somebody {
    fn secret<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { Some(Uuid::now_v7().to_string()) })
    }

    fn emit(&self, _: Event) {}

    fn log(&self, _: LogEntry) {}
}

/// The network that an installation for trying things out has.
#[tokio::test]
async fn the_demo_network_takes_a_prescription_all_the_way() {
    let config = config(false);
    let network = mock::Erx::start(&config, Arc::new(Somebody), mock::Options::default()).await;
    let demo = connected(Arc::new(network.unwrap()), false).await;
    let clinician = demo.signed_in_as("clinician");
    let patient = testina(&demo).await;

    let prescription = prescribed(&demo, patient, json!({})).await;
    let address = path::transmit(prescription.id);
    let queued: Answer = clinician.post(&address, &()).await.json().unwrap();
    assert_eq!((queued.status, queued.transmitted_at), (Signed, None));
    let sent: Answer = clinician.post(&address, &()).await.json().unwrap();
    assert_eq!((sent.status, &sent.erx_ref), (Transmitted, &queued.erx_ref));
    assert!(
        sent.transmitted_at
            .is_some_and(|left| left > at("2026-01-01T00:00:00.000Z"))
    );
    let filled: Answer = clinician.post(&address, &()).await.json().unwrap();
    assert_eq!(filled, sent);
    // What was handed out cannot be taken back.
    let answer = clinician.post(&path::cancel(prescription.id), &()).await;
    assert_eq!(answer.status, 502, "{answer}");

    let another = prescribed(&demo, patient, json!({})).await;
    clinician
        .post(&path::transmit(another.id), &())
        .await
        .json::<Answer>()
        .unwrap();
    let answer = clinician.post(&path::cancel(another.id), &()).await;
    assert_eq!(answer.json::<Answer>().unwrap().status, Cancelled);
}
