//! What a medicine is checked against.

use openrunic_api_core::{
    AnyJson, Caller, Id, Json, Method, Permission, Problem, Route, needs,
    screening::{active_allergies, current_medicines, medicine_allergies},
    testing::Demo,
};
use openrunic_database::tables::{
    clinical::{AllergyIntolerance, Encounter, MedicationRequest, MedicationStatement},
    registration::Patient,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::tables::Somewhere;

/// What each of them finds, in words.
async fn found(caller: &mut Caller, Id(patient): Id) -> Result<Json<Value>, Problem> {
    let allergies = medicine_allergies(caller, patient).await?.into_iter();
    let allergies: Vec<_> = allergies.map(|found| format!("{found:?}")).collect();
    let everything = active_allergies(caller, patient).await?.into_iter();
    let mut everything: Vec<_> = everything.map(|found| found.substance_display).collect();
    everything.sort();
    let medicines = current_medicines(caller, patient, &[]).await?.into_iter();
    let medicines: Vec<_> = medicines.map(|found| format!("{found:?}")).collect();
    Ok(Json(json!({
        "allergies": allergies, "everything": everything, "medicines": medicines,
    })))
}

/// What a patient takes, by name, without the entries that are sent along.
async fn taken(
    caller: &mut Caller,
    Id(patient): Id,
    AnyJson(but): AnyJson,
) -> Result<Json<Value>, Problem> {
    let but: Vec<Uuid> = serde_json::from_value(but).unwrap();
    let taken = current_medicines(caller, patient, &but).await?.into_iter();
    let taken: Vec<_> = taken.map(|taken| taken.display).collect();
    Ok(Json(json!(taken)))
}

/// One chart, and what somebody writes into it.
struct Chart<'a> {
    demo: &'a Demo,
    patient: Uuid,
}

impl<'a> Chart<'a> {
    fn route() -> Route {
        Route::unlisted(
            Method::POST,
            "/patients/{id}/taken",
            needs(Permission::EncounterRead, taken),
        )
    }

    /// The chart of somebody new, whom the clinician looks after.
    async fn new(demo: &'a Demo) -> Self {
        let patient = json!({
            "mrn": Uuid::now_v7().simple(), "givenName": "Exampla", "familyName": "Newcomer",
            "birthDate": "1990-02-03",
        });
        let patient = demo.insert::<Patient>(&patient).await.unwrap().id;
        let visit = Somewhere::of(demo).await.visit(patient);
        demo.insert::<Encounter>(&visit).await.unwrap();
        Self { demo, patient }
    }

    async fn states(&self, code: Option<&str>, name: &str, status: &str, more: Value) -> Uuid {
        let mut row = json!({
            "patientId": self.patient, "rxnormCode": code, "display": name, "status": status,
        });
        let more = more.as_object().unwrap().clone();
        row.as_object_mut().unwrap().extend(more);
        let statement = self.demo.insert::<MedicationStatement>(&row).await.unwrap();
        statement.id
    }

    async fn prescribes(&self, code: Option<&str>, name: &str, status: &str, more: Value) -> Uuid {
        let mut row = json!({
            "patientId": self.patient, "prescriberId": Somewhere::of(self.demo).await.me,
            "rxnormCode": code, "display": name, "sig": {}, "sigText": "One tablet daily",
            "quantity": 30, "quantityUnit": "tablet", "refills": 0, "status": status,
        });
        let more = more.as_object().unwrap().clone();
        row.as_object_mut().unwrap().extend(more);
        let prescription = self.demo.insert::<MedicationRequest>(&row).await.unwrap();
        prescription.id
    }

    async fn taken(&self, but: &[Uuid]) -> Vec<String> {
        let path = format!("/patients/{}/taken", self.patient);
        let answer = self
            .demo
            .signed_in_as("clinician")
            .post(&path, &json!(but))
            .await;
        assert_eq!(answer.status, 200, "{answer}");
        answer.json().unwrap()
    }
}

/// Somebody who is warned of what is long over learns not to read the warnings.
#[tokio::test]
async fn a_medicine_is_checked_against_what_is_so_now() {
    let route = Route::unlisted(
        Method::GET,
        "/patients/{id}/screened",
        needs(Permission::EncounterRead, found),
    );
    let demo = Demo::new(vec![route]).await.unwrap();
    let patient = json!({
        "mrn": Uuid::now_v7().simple(), "givenName": "Exampla", "familyName": "Newcomer",
        "birthDate": "1990-02-03",
    });
    let patient = demo.insert::<Patient>(&patient).await.unwrap().id;
    let mut ids = Vec::new();
    for (name, category, status, criticality, at) in [
        (
            "Older",
            "MEDICATION",
            "ACTIVE",
            "LOW",
            "2026-01-01T00:00:00.000Z",
        ),
        (
            "Newer",
            "MEDICATION",
            "ACTIVE",
            "HIGH",
            "2026-01-03T00:00:00.000Z",
        ),
        (
            "Between",
            "MEDICATION",
            "ACTIVE",
            "UNABLE_TO_ASSESS",
            "2026-01-02T00:00:00.000Z",
        ),
        (
            "Infliximab",
            "BIOLOGIC",
            "ACTIVE",
            "HIGH",
            "2026-01-04T00:00:00.000Z",
        ),
        ("Nuts", "FOOD", "ACTIVE", "HIGH", "2026-01-04T00:00:00.000Z"),
        (
            "Latex",
            "ENVIRONMENT",
            "ACTIVE",
            "HIGH",
            "2026-01-04T00:00:00.000Z",
        ),
        (
            "Over",
            "MEDICATION",
            "RESOLVED",
            "HIGH",
            "2026-01-04T00:00:00.000Z",
        ),
        (
            "Ruled out",
            "MEDICATION",
            "INACTIVE",
            "HIGH",
            "2026-01-04T00:00:00.000Z",
        ),
    ] {
        let allergy = json!({
            "patientId": patient, "substanceDisplay": name, "substanceCode": "7980",
            "reactionText": "Hives", "category": category, "clinicalStatus": status,
            "criticality": criticality, "recordedAt": at,
        });
        ids.push(
            demo.insert::<AllergyIntolerance>(&allergy)
                .await
                .unwrap()
                .id,
        );
    }
    for (name, status, at) in [
        ("Older", "ACTIVE", "2026-01-01T00:00:00.000Z"),
        ("Newer", "ACTIVE", "2026-01-02T00:00:00.000Z"),
        ("Stopped", "STOPPED", "2026-01-03T00:00:00.000Z"),
    ] {
        let medicine = json!({
            "patientId": patient, "display": name, "rxnormCode": "860975", "status": status,
            "reportedAt": at,
        });
        demo.insert::<MedicationStatement>(&medicine).await.unwrap();
    }
    // Nobody looks after this patient yet, and what can be prescribed says something about them as well.
    let path = format!("/patients/{patient}/screened");
    let clinician = demo.signed_in_as("clinician");
    let answer = clinician.get(&path).await;
    assert_eq!(answer.status, 404, "{answer}");

    let visit = Somewhere::of(&demo).await.visit(patient);
    demo.insert::<Encounter>(&visit).await.unwrap();
    let answer = clinician.get(&path).await;
    let allergy = |id: Uuid, name: &str, criticality: &str| {
        format!(
            "RecordedAllergy {{ id: \"{id}\", substance_code: Some(\"7980\"), substance_display: \
             \"{name}\", criticality: {criticality}, reaction_text: Some(\"Hives\") }}"
        )
    };
    let medicine = |name: &str| {
        format!("ProposedMedication {{ rxnorm_code: Some(\"860975\"), display: \"{name}\" }}")
    };
    let expected = json!({
        "allergies": [
            // An antibody is a medicine that is recorded as a biologic.
            allergy(ids[3], "Infliximab", "High"),
            allergy(ids[1], "Newer", "High"),
            allergy(ids[2], "Between", "UnableToAssess"),
            allergy(ids[0], "Older", "Low"),
        ],
        "everything": ["Between", "Infliximab", "Latex", "Newer", "Nuts", "Older"],
        "medicines": [medicine("Newer"), medicine("Older")],
    });
    assert_eq!(answer.json::<Value>().unwrap(), expected);
}

const WRITTEN: &str = "2026-08-10T09:00:00.000Z";

/// Written and signed at one moment.
fn at_once(at: &str) -> Value {
    json!({ "writtenAt": at, "updatedAt": at })
}

/// The next prescriber has to reckon with what is on its way to a pharmacy, and not with what never left.
#[tokio::test]
async fn a_prescription_counts_from_its_signature_until_it_is_over() {
    let demo = Demo::new(vec![Chart::route()]).await.unwrap();
    let chart = Chart::new(&demo).await;
    for (status, written) in [
        ("DRAFT", "2026-08-01T09:00:00.000Z"),
        ("PENDED", "2026-08-02T09:00:00.000Z"),
        ("SIGNED", "2026-08-03T09:00:00.000Z"),
        ("TRANSMITTED", "2026-08-04T09:00:00.000Z"),
        ("ACTIVE", "2026-08-05T09:00:00.000Z"),
        ("ON_HOLD", "2026-08-06T09:00:00.000Z"),
        ("CANCELLED", "2026-08-07T09:00:00.000Z"),
        ("COMPLETED", "2026-08-08T09:00:00.000Z"),
        ("STOPPED", "2026-08-09T09:00:00.000Z"),
        ("ERROR", "2026-08-10T09:00:00.000Z"),
    ] {
        let written = at_once(written);
        chart.prescribes(None, status, status, written).await;
    }
    let expected = ["ON_HOLD", "ACTIVE", "TRANSMITTED", "SIGNED"];
    assert_eq!(chart.taken(&[]).await, expected);
}

/// One name can stand for two strengths, and one tablet can have two names.
#[tokio::test]
async fn a_medicine_that_is_prescribed_and_on_the_list_is_there_once() {
    let demo = Demo::new(vec![Chart::route()]).await.unwrap();
    let (weak, strong) = (Some("855302"), Some("855332"));
    for (listed, prescribed, expected) in [
        (
            (strong, "Warfarin"),
            (strong, "Warfarin 5 mg oral tablet"),
            vec!["Warfarin"],
        ),
        (
            (weak, "Warfarin"),
            (strong, "Warfarin"),
            vec!["Warfarin", "Warfarin"],
        ),
        (
            (None, " warfarin "),
            (strong, "Warfarin"),
            vec![" warfarin "],
        ),
        ((strong, "Warfarin"), (None, "WARFARIN"), vec!["Warfarin"]),
        (
            (None, "Warfarin"),
            (None, "Warfarin 5 mg"),
            vec!["Warfarin", "Warfarin 5 mg"],
        ),
        // Two blank codes are two things that nobody coded.
        (
            (Some(" "), "Lisinopril"),
            (Some(" "), "Warfarin"),
            vec!["Lisinopril", "Warfarin"],
        ),
        (
            (Some(" "), "Warfarin"),
            (strong, "Warfarin"),
            vec!["Warfarin"],
        ),
    ] {
        let chart = Chart::new(&demo).await;
        chart.states(listed.0, listed.1, "ACTIVE", json!({})).await;
        let (code, name) = prescribed;
        chart
            .prescribes(code, name, "TRANSMITTED", at_once(WRITTEN))
            .await;
        let taken = chart.taken(&[]).await;
        assert_eq!(taken, expected, "{listed:?}, {prescribed:?}");
    }
}

/// Nothing ends a prescription that was sent but its cancellation, and a medicine is stopped on the list. Whoever has
/// stopped it there is not told for ever that the patient takes it.
#[tokio::test]
async fn what_the_list_says_about_a_medicine_since_it_was_prescribed_is_the_later_word() {
    let demo = Demo::new(vec![Chart::route()]).await.unwrap();
    let (earlier, later) = ("2026-03-01T09:00:00.000Z", "2026-11-03T09:00:00.000Z");
    let (listed, prescribed) = (vec!["listed"], vec!["prescribed"]);
    for (status, last_day, changed, expected) in [
        ("ACTIVE", None, earlier, listed.clone()),
        ("ACTIVE", None, later, listed.clone()),
        // They have begun it again since, and it is one medicine all the same.
        ("ACTIVE", Some("2026-08-09"), earlier, listed),
        ("STOPPED", None, later, vec![]),
        ("STOPPED", Some("2026-08-11"), later, vec![]),
        ("COMPLETED", None, later, vec![]),
        ("NOT_TAKEN", None, later, vec![]),
        // It goes on one day.
        ("ON_HOLD", None, later, prescribed.clone()),
        // It was over by then, and the prescription has begun it again.
        ("STOPPED", None, earlier, prescribed.clone()),
        ("STOPPED", Some("2026-08-10"), later, prescribed.clone()),
        // None of these says that they do not take it.
        ("UNKNOWN", None, later, prescribed.clone()),
        ("INTENDED", None, later, prescribed.clone()),
        ("ENTERED_IN_ERROR", None, later, prescribed),
    ] {
        let chart = Chart::new(&demo).await;
        let more = json!({ "effectiveEnd": last_day, "updatedAt": changed });
        chart.states(Some("855332"), "listed", status, more).await;
        let written = at_once(WRITTEN);
        chart
            .prescribes(Some("855332"), "prescribed", "TRANSMITTED", written)
            .await;
        let taken = chart.taken(&[]).await;
        assert_eq!(taken, expected, "{status} {last_day:?} {changed}");
    }
}

/// A prescription can wait for its signature for days. Whoever ends the entry of the old one meanwhile makes room for it.
#[tokio::test]
async fn what_the_list_says_before_a_prescription_is_signed_is_about_the_old_one() {
    let demo = Demo::new(vec![Chart::route()]).await.unwrap();
    let (ended, given, later) = (
        "2026-08-11T09:00:00.000Z",
        "2026-08-12T09:00:00.000Z",
        "2026-08-20T09:00:00.000Z",
    );
    let sent = json!({ "writtenAt": WRITTEN, "transmittedAt": given, "updatedAt": given });
    for (times, last_day, changed, expected) in [
        (
            json!({ "writtenAt": WRITTEN, "updatedAt": given }),
            None,
            ended,
            vec!["prescribed"],
        ),
        (sent.clone(), None, ended, vec!["prescribed"]),
        (sent, Some("2026-08-11"), later, vec!["prescribed"]),
        // Another pharmacy is no new signature.
        (
            json!({ "writtenAt": WRITTEN, "transmittedAt": given, "updatedAt": later }),
            None,
            "2026-08-15T09:00:00.000Z",
            vec![],
        ),
    ] {
        let chart = Chart::new(&demo).await;
        let more = json!({ "effectiveEnd": last_day, "updatedAt": changed });
        chart.states(None, "Prescribed", "STOPPED", more).await;
        chart
            .prescribes(None, "prescribed", "SIGNED", times.clone())
            .await;
        let taken = chart.taken(&[]).await;
        assert_eq!(taken, expected, "{times} {last_day:?} {changed}");
    }
}

/// Whoever is asked "do you mean it?" about the very entry in front of them learns to say yes unread.
#[tokio::test]
async fn nothing_is_held_against_itself() {
    let demo = Demo::new(vec![Chart::route()]).await.unwrap();
    let chart = Chart::new(&demo).await;
    let warfarin = Some("855332");
    let written = at_once("2026-05-10T09:00:00.000Z");
    let first = chart
        .prescribes(warfarin, "first", "TRANSMITTED", written)
        .await;
    let second = chart
        .prescribes(warfarin, "second", "SIGNED", at_once(WRITTEN))
        .await;
    // The same medicine twice is one medicine, and the later prescription is the one that is so now.
    assert_eq!(chart.taken(&[]).await, ["second"]);
    assert_eq!(chart.taken(&[second]).await, ["first"]);
    assert_eq!(chart.taken(&[first, second]).await, [""; 0]);

    let entry = chart.states(warfarin, "listed", "ACTIVE", json!({})).await;
    assert_eq!(chart.taken(&[second]).await, ["listed"]);
    // The prescriptions are of the medicine that this entry is about.
    assert_eq!(chart.taken(&[entry]).await, [""; 0]);

    let chart = Chart::new(&demo).await;
    let written = at_once(WRITTEN);
    chart
        .prescribes(warfarin, "prescribed", "TRANSMITTED", written)
        .await;
    let on_hold = chart.states(warfarin, "listed", "ON_HOLD", json!({}));
    let on_hold = on_hold.await;
    assert_eq!(chart.taken(&[]).await, ["prescribed"]);
    assert_eq!(chart.taken(&[on_hold]).await, [""; 0]);
}
