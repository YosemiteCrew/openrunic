//! What the program that somebody orders with is told, and when it is told nothing.

use openrunic_api_core::{
    Method, Principal,
    axum::{body::Body, extract::Request},
    testing::{Answered, Demo, Person},
};
use openrunic_api_exchange::path;
use openrunic_database::tables::clinical::{
    AllergyIntolerance, MedicationRequest, MedicationStatement,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    demo, detail, entries, newcomer, noted, patient_of_the_clinician, takes_care, with,
};

const CALL: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";
const CHECKED: &str = "\n\nChecked: allergy, duplicate-therapy. \
    **Not checked: drug-drug, dose-range, pregnancy.**";

/// A question about this patient, with these medicines in the draft.
fn asks(hook: &str, patient: Uuid, medicines: &[Value]) -> Value {
    let draft = |concept: &Value| {
        let order = json!({
            "resourceType": "MedicationRequest", "medicationCodeableConcept": concept,
        });
        json!({ "resource": order })
    };
    let drafts: Vec<_> = medicines.iter().map(draft).collect();
    json!({
        "hook": hook,
        "hookInstance": CALL,
        "context": {
            "userId": "Practitioner/1",
            "patientId": patient,
            "draftOrders": { "resourceType": "Bundle", "entry": drafts },
        },
    })
}

fn named(name: &str) -> Value {
    json!({ "text": name })
}

async fn cards(person: &Person<'_>, service: &str, question: &Value) -> Vec<Value> {
    let answer = person.post(&path::service(service), question).await;
    assert_eq!(answer.status, 200, "{service}: {answer}");
    assert_eq!(answer.header("content-type"), "application/json");
    let answer: Value = answer.json().unwrap();
    let fields: Vec<_> = answer.as_object().unwrap().keys().collect();
    assert_eq!(fields, ["cards"]);
    answer["cards"].as_array().unwrap().clone()
}

async fn allergic(demo: &Demo, patient: Uuid, changes: Value) {
    let row = json!({
        "patientId": patient,
        "substanceCode": "7980",
        "substanceDisplay": "Penicillin",
        "category": "MEDICATION",
        "criticality": "HIGH",
        "clinicalStatus": "ACTIVE",
        "reactionText": "Anaphylaxis",
    });
    demo.insert::<AllergyIntolerance>(&with(row, changes))
        .await
        .unwrap();
}

async fn takes(demo: &Demo, patient: Uuid, changes: Value) {
    let row = json!({
        "patientId": patient,
        "rxnormCode": "860975",
        "display": "Metformin 500 mg oral tablet",
        "status": "ACTIVE",
    });
    demo.insert::<MedicationStatement>(&with(row, changes))
        .await
        .unwrap();
}

/// A program reads this before it is set up with anything, so it has to be there for everybody.
#[tokio::test]
async fn anybody_can_read_what_there_is_to_ask() {
    let demo = demo().await;
    let answer = demo.stranger().get(path::SERVICES).await;
    assert_eq!(answer.status, 200, "{answer}");
    assert_eq!(answer.header("cache-control"), "public, max-age=300");
    assert_eq!(answer.header("content-type"), "application/json");
    let prefetch = json!({
        "patient": "Patient/{{context.patientId}}",
        "allergies":
            "AllergyIntolerance?patient={{context.patientId}}&clinical-status=active",
    });
    let expected = json!({ "services": [
        {
            "id": "allergy-summary",
            "hook": "patient-view",
            "title": "High-criticality allergies",
            "description": "Shows the allergies a clinician should know about before doing \
                anything else on this chart. Silent when there are none.",
            "prefetch": prefetch,
            "usageRequirements": "Requires the encounter.read permission on the calling token.",
        },
        {
            "id": "order-select-safety",
            "hook": "order-select",
            "title": "Medication safety at selection",
            "description": "Screens a medication being chosen against the recorded allergies, the \
                current medication list and what this practice has prescribed, while an alternative \
                is still cheap to pick.",
            "prefetch": prefetch,
        },
        {
            "id": "order-sign-safety",
            "hook": "order-sign",
            "title": "Medication safety at signing",
            "description": "The last screening before an order is committed: each draft in the \
                signing bundle against the recorded allergies, the current medication list and what \
                this practice has prescribed. The drafts are not held against each other.",
            "prefetch": prefetch,
        },
    ]});
    assert_eq!(answer.json::<Value>().unwrap(), expected);
}

#[tokio::test]
async fn every_service_that_is_offered_answers() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let offered: Value = clinician.get(path::SERVICES).await.json().unwrap();
    let offered = offered["services"].as_array().unwrap();
    assert_eq!(offered.len(), 3);
    for service in offered {
        let hook = service["hook"].as_str().unwrap();
        let question = asks(hook, patient, &[]);
        let id = service["id"].as_str().unwrap();
        assert_eq!(cards(&clinician, id, &question).await, [] as [Value; 0]);
    }
}

/// A card that is always there is not read any more on the day it matters.
#[tokio::test]
async fn opening_a_chart_says_something_only_about_a_dangerous_allergy() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let question = asks("patient-view", patient, &[]);
    for harmless in [
        json!({ "criticality": "LOW" }),
        json!({ "criticality": "UNABLE_TO_ASSESS" }),
        json!({ "category": "FOOD", "criticality": "LOW" }),
        json!({ "category": "ENVIRONMENT", "clinicalStatus": "RESOLVED" }),
        json!({ "clinicalStatus": "RESOLVED" }),
        json!({ "clinicalStatus": "INACTIVE" }),
    ] {
        allergic(&demo, patient, harmless).await;
    }
    let said = cards(&clinician, "allergy-summary", &question).await;
    assert_eq!(said, [] as [Value; 0]);

    allergic(
        &demo,
        patient,
        json!({ "recordedAt": "2026-01-02T00:00:00.000Z" }),
    )
    .await;
    let shellfish = json!({
        "substanceCode": null, "substanceDisplay": "Iodine", "reactionText": null,
        "recordedAt": "2026-01-01T00:00:00.000Z", "category": "BIOLOGIC",
    });
    allergic(&demo, patient, shellfish).await;
    let expected = json!({
        "summary": "High-criticality allergy recorded: Penicillin, Iodine",
        "detail": format!("- **Penicillin** - Anaphylaxis\n- **Iodine**{CHECKED}"),
        "indicator": "warning",
        "source": {
            "label": "openrunic clinical safety",
            "url": "https://github.com/YosemiteCrew/openrunic",
        },
    });
    assert_eq!(
        cards(&clinician, "allergy-summary", &question).await,
        [expected]
    );
}

/// Whoever opens a chart is about to put on gloves as often as to prescribe. An allergy to latex or to peanuts is no reason
/// to warn of an antibiotic, and is one to be told of.
#[tokio::test]
async fn a_dangerous_allergy_is_named_whatever_it_is_to() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let latex = json!({
        "substanceCode": null, "substanceDisplay": "Latex", "category": "ENVIRONMENT",
        "recordedAt": "2026-01-02T00:00:00.000Z",
    });
    let peanut = json!({
        "substanceCode": null, "substanceDisplay": "Peanut", "category": "FOOD",
        "reactionText": "Throat swelling", "recordedAt": "2026-01-01T00:00:00.000Z",
    });
    for allergy in [latex, peanut] {
        allergic(&demo, patient, allergy).await;
    }
    let question = asks("patient-view", patient, &[]);
    let said = cards(&clinician, "allergy-summary", &question).await;
    let [card] = said.as_slice() else {
        panic!("{said:?}");
    };
    let detail = format!("- **Latex** - Anaphylaxis\n- **Peanut** - Throat swelling{CHECKED}");
    assert_eq!(card["detail"], detail);
    let summary = "High-criticality allergy recorded: Latex, Peanut";
    assert_eq!(
        (&card["summary"], &card["indicator"]),
        (&json!(summary), &json!("warning"))
    );

    let drafts = [named("Latex ointment"), named("Peanut oil ointment")];
    let question = asks("order-sign", patient, &drafts);
    let said = cards(&clinician, "order-sign-safety", &question).await;
    assert_eq!(said, [] as [Value; 0]);
}

/// Some programs send the identifier, and others the reference with it. Read as an identifier the reference
/// is nobody, and nobody has an allergy.
#[tokio::test]
async fn the_patient_can_be_named_in_either_way() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    allergic(&demo, patient, json!({})).await;
    for name in [
        format!("{patient}"),
        format!("Patient/{patient}"),
        format!("https://ehr.example.org/fhir/Patient/{patient}"),
    ] {
        let mut question = asks("patient-view", patient, &[]);
        question["context"]["patientId"] = json!(name);
        assert_eq!(
            cards(&clinician, "allergy-summary", &question).await.len(),
            1,
            "{name}"
        );
    }
}

#[tokio::test]
async fn a_medicine_the_patient_must_not_have_is_stopped_before_it_is_signed() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    allergic(&demo, patient, json!({})).await;
    let by_code = json!({
        "coding": [{ "code": "7980", "display": "Penicillin V Potassium 500mg" }],
    });
    for (service, hook) in [
        ("order-select-safety", "order-select"),
        ("order-sign-safety", "order-sign"),
    ] {
        let said = cards(
            &clinician,
            service,
            &asks(hook, patient, std::slice::from_ref(&by_code)),
        )
        .await;
        assert_eq!(said.len(), 1, "{service}");
        let summary = said[0]["summary"].as_str().unwrap();
        assert!(summary.contains("Penicillin"), "{summary}");
        assert_eq!(said[0]["indicator"], "critical");
        assert_eq!(said[0]["source"]["label"], "openrunic clinical safety");
        let detail = said[0]["detail"].as_str().unwrap();
        assert!(
            detail.ends_with(CHECKED) && detail.contains("Penicillin"),
            "{detail}"
        );
        let question = asks(hook, patient, &[named("Metformin 500mg")]);
        assert_eq!(
            cards(&clinician, service, &question).await,
            [] as [Value; 0]
        );
    }
}

/// Somebody who signs four medicines has to see which of them it is.
#[tokio::test]
async fn there_is_a_card_for_each_finding_in_the_order_of_the_drafts() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    allergic(&demo, patient, json!({ "criticality": "LOW" })).await;
    takes(&demo, patient, json!({})).await;
    takes(
        &demo,
        patient,
        json!({ "status": "COMPLETED", "rxnormCode": "1191", "display": "Aspirin" }),
    )
    .await;
    let metformin = json!({ "coding": [{ "code": "860975", "display": "Metformin 1000 mg" }] });
    let drafts = [
        named("Amoxicillin 500mg"),
        named("Aspirin"),
        metformin,
        named("Penicillin V Potassium"),
    ];
    let said = cards(
        &clinician,
        "order-sign-safety",
        &asks("order-sign", patient, &drafts),
    )
    .await;
    let said: Vec<_> = said
        .iter()
        .map(|card| {
            (
                card["indicator"].as_str().unwrap(),
                card["summary"].as_str().unwrap(),
            )
        })
        .collect();
    let expected = [
        ("info", "Amoxicillin"),
        ("critical", "duplicates"),
        ("info", "Penicillin V Potassium"),
    ];
    assert_eq!(said.len(), expected.len(), "{said:?}");
    for ((indicator, summary), (expected, about)) in said.iter().zip(expected) {
        assert_eq!(*indicator, expected, "{said:?}");
        assert!(summary.contains(about), "{said:?}");
    }
}

/// Somebody who orders in another program does not see what was prescribed here.
#[tokio::test]
async fn what_the_practice_has_prescribed_is_not_ordered_twice() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let naproxen = json!({
        "patientId": patient, "prescriberId": clinician.user, "rxnormCode": "198013",
        "display": "Naproxen 250 mg oral tablet", "sig": {}, "sigText": "One tablet twice daily",
        "quantity": 60, "quantityUnit": "tablet", "refills": 0, "status": "TRANSMITTED",
    });
    let naproxen: MedicationRequest = demo.insert(&naproxen).await.unwrap();
    let again = json!({ "coding": [{ "code": "198013", "display": "Naproxen 250 mg" }] });
    for (service, hook) in [
        ("order-select-safety", "order-select"),
        ("order-sign-safety", "order-sign"),
    ] {
        let mut question = asks(hook, patient, std::slice::from_ref(&again));
        let said = cards(&clinician, service, &question).await;
        assert_eq!(said.len(), 1, "{service}");
        assert_eq!(said[0]["indicator"], "critical");
        let summary = "Naproxen 250 mg duplicates Naproxen 250 mg oral tablet, which this patient is already \
            taking or has been prescribed.";
        assert_eq!(said[0]["summary"], summary);
        // A program that reads its orders from here signs the one that is here already.
        question["context"]["draftOrders"]["entry"][0]["resource"]["id"] = json!(naproxen.id);
        let said = cards(&clinician, service, &question).await;
        assert_eq!(said, [] as [Value; 0], "{service}");
    }
}

/// An empty name is part of every name, so it would be found in every allergy there is.
#[tokio::test]
async fn an_order_without_a_medicine_in_it_is_left_out() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    allergic(&demo, patient, json!({})).await;
    let mut question = asks(
        "order-sign",
        patient,
        &[
            json!({ "coding": [{ "system": "http://snomed.info/sct", "code": "7980" }] }),
            json!({ "coding": [{ "code": " " }] }),
            json!({ "coding": [{ "code": "in" }] }),
            json!({ "text": "" }),
            json!({ "text": "  " }),
            json!({ "text": 7 }),
            json!({ "coding": "7980" }),
            json!({}),
            json!("Penicillin"),
        ],
    );
    let entries = question["context"]["draftOrders"]["entry"]
        .as_array_mut()
        .unwrap();
    entries.push(json!({ "resource": {
        "resourceType": "ServiceRequest", "medicationCodeableConcept": { "text": "Penicillin" },
    }}));
    entries.push(json!({ "resource": {
        "resourceType": "MedicationRequest", "medicationReference": { "reference": "Medication/1" },
    }}));
    entries.push(json!({ "resource": "Penicillin" }));
    let said = cards(&clinician, "order-sign-safety", &question).await;
    assert_eq!(said, [] as [Value; 0]);
}

/// The same digits are some other medicine in another system.
#[tokio::test]
async fn a_code_counts_when_it_is_from_rxnorm() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let nameless = json!({ "substanceDisplay": "Substance 7980" });
    allergic(&demo, patient, nameless).await;
    let rxnorm = "http://www.nlm.nih.gov/research/umls/rxnorm";
    let snomed = "http://snomed.info/sct";
    let coding = |system: &str, code: &str, display: &str| json!({ "system": system, "code": code, "display": display });
    for (concept, found) in [
        (
            json!({ "coding": [coding(rxnorm, "7980", "Tablet")] }),
            Some("Tablet"),
        ),
        (
            json!({ "coding": [coding(snomed, "7980", "Tablet")] }),
            None,
        ),
        (
            json!({ "coding": [coding(snomed, "1", "Other"), coding(rxnorm, "7980", "Tablet")] }),
            Some("Tablet"),
        ),
        (
            json!({ "text": "Some tablet", "coding": [{ "code": "7980" }] }),
            Some("Some tablet"),
        ),
        // Many programs send no name, and the allergy has the same code.
        (
            json!({ "coding": [{ "code": "7980" }] }),
            Some("RxNorm 7980"),
        ),
        (
            json!({ "coding": [{ "code": "7980" }, coding(snomed, "1", "Other")] }),
            Some("Other"),
        ),
    ] {
        let question = asks("order-sign", patient, std::slice::from_ref(&concept));
        let said = cards(&clinician, "order-sign-safety", &question).await;
        assert_eq!(
            said.len(),
            usize::from(found.is_some()),
            "{concept}: {said:?}"
        );
        if let Some(name) = found {
            let summary = said[0]["summary"].as_str().unwrap();
            assert!(summary.contains(name), "{concept}: {summary}");
        }
    }
}

#[tokio::test]
async fn a_question_that_cannot_be_answered_is_refused() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let asked = async |service: &str, body: &Value| -> (u16, String) {
        let answer = clinician.post(&path::service(service), body).await;
        (answer.status, detail(&answer))
    };
    let sign = asks("order-sign", patient, &[]);
    let said = "This server serves no CDS service called nonsense. See /cds-services for the ones \
        it does.";
    assert_eq!(asked("nonsense", &sign).await, (404, said.to_owned()));
    // With no drafts in it this would say that nothing is the matter.
    let said = "order-sign-safety answers the order-sign hook; this request names patient-view.";
    let view = asks("patient-view", patient, &[]);
    assert_eq!(
        asked("order-sign-safety", &view).await,
        (400, said.to_owned())
    );
    let missing = json!({ "hook": "patient-view" });
    assert_eq!(asked("allergy-summary", &missing).await.0, 400);
    let mut nobody = view.clone();
    nobody["context"]
        .as_object_mut()
        .unwrap()
        .remove("patientId");
    let said = "`context.patientId` is required for the patient-view hook.";
    assert_eq!(
        asked("allergy-summary", &nobody).await,
        (400, said.to_owned())
    );

    let not_json = Request::builder()
        .method(Method::POST)
        .uri(path::service("allergy-summary"))
        .body(Body::from("not json"))
        .unwrap();
    let answer: Answered = clinician.send(not_json).await;
    assert_eq!(answer.status, 400, "{answer}");
    assert_eq!(detail(&answer), "The request body is not valid JSON.");

    let most = vec![named("Metformin"); 200];
    let question = asks("order-sign", patient, &most);
    assert_eq!(
        cards(&clinician, "order-sign-safety", &question).await,
        [] as [Value; 0]
    );
    let question = asks("order-sign", patient, &vec![named("Metformin"); 201]);
    let said = "A request can have 200 draft orders at most.";
    assert_eq!(
        asked("order-sign-safety", &question).await,
        (400, said.to_owned())
    );
}

/// No card says that there is nothing to say about this patient, which is an answer about them.
#[tokio::test]
async fn nothing_is_said_about_somebody_whom_one_does_not_look_after() {
    let (demo, other) = (demo().await, crate::support::demo().await);
    let clinician = demo.signed_in_as("clinician");
    let patient = newcomer(&demo, json!({})).await.id;
    let elsewhere = newcomer(&other, json!({})).await.id;
    let portal = demo.signed_in_as("patient-portal");
    let own = demo.principal("patient-portal").own_chart.unwrap();
    for (person, about) in [
        (&clinician, patient.to_string()),
        (&clinician, elsewhere.to_string()),
        (&clinician, Uuid::now_v7().to_string()),
        (&clinician, "somebody".to_owned()),
        (&portal, patient.to_string()),
    ] {
        for (service, hook) in [
            ("allergy-summary", "patient-view"),
            ("order-sign-safety", "order-sign"),
        ] {
            let mut question = asks(hook, patient, &[]);
            question["context"]["patientId"] = json!(about);
            let answer = person.post(&path::service(service), &question).await;
            assert_eq!(answer.status, 404, "{about}: {answer}");
            assert_eq!(detail(&answer), "No such patient.");
        }
    }
    assert!(entries(&demo, "cds.invoked").await.is_empty());
    takes_care(&demo, clinician.user, patient).await;
    let question = asks("patient-view", patient, &[]);
    assert_eq!(
        cards(&clinician, "allergy-summary", &question).await,
        [] as [Value; 0]
    );
    let question = asks("patient-view", own, &[]);
    cards(&portal, "allergy-summary", &question).await;
}

/// A question about a decision is a look into the chart, so it takes what looking into the chart takes.
#[tokio::test]
async fn whoever_may_not_read_the_chart_is_not_answered() {
    let demo = demo().await;
    let patient = patient_of_the_clinician(&demo).await;
    let question = asks("patient-view", patient, &[]);
    let service = path::service("allergy-summary");
    let answer = demo.stranger().post(&service, &question).await;
    assert_eq!(answer.status, 401, "{answer}");
    let keeper = demo.signed_in(Principal {
        roles: vec!["stock-keeper".to_owned()],
        ..demo.principal("clinician")
    });
    let answer = keeper.post(&service, &question).await;
    assert_eq!(answer.status, 403, "{answer}");
    assert!(detail(&answer).contains("encounter.read"), "{answer}");
}

/// With the number of the call a card that somebody was shown can be found again.
#[tokio::test]
async fn it_is_written_down_what_was_asked_and_what_was_not_used() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    allergic(&demo, patient, json!({})).await;
    let drafts = [named("Penicillin V"), named("Amoxicillin")];
    let question = asks("order-sign", patient, &drafts);
    cards(&clinician, "order-sign-safety", &question).await;
    let entry = entries(&demo, "cds.invoked").await.pop().unwrap();
    assert_eq!(entry.target_type, "CdsService");
    assert_eq!(entry.target_id.as_deref(), Some("order-sign-safety"));
    assert_eq!(entry.patient_id, Some(patient));
    let expected = json!({ "hook": "order-sign", "hookInstance": CALL, "cards": 2 });
    assert_eq!(noted(&entry), expected);

    // Nothing is fetched from the address that comes along. It is written down that somebody offered one.
    let mut question = asks("patient-view", patient, &[]);
    question["fhirServer"] = json!("http://ehr.example.org/fhir\u{0}\n");
    question["prefetch"] = json!({ "patient": { "resourceType": "Patient" } });
    question["context"]["encounterId"] = json!("e".repeat(3_000));
    cards(&clinician, "allergy-summary", &question).await;
    let entry = entries(&demo, "cds.invoked").await.pop().unwrap();
    let expected = json!({
        "hook": "patient-view",
        "hookInstance": CALL,
        "cards": 1,
        "encounterId": "e".repeat(2_000),
        "offeredFhirServer": "http://ehr.example.org/fhir",
        "followed": false,
        "prefetchOffered": true,
        "used": false,
    });
    assert_eq!(noted(&entry), expected);
}
