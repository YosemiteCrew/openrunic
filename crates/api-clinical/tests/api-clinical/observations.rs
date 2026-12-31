//! What an observation has to say, and what of it has to fit together.

use openrunic_api_clinical::{observations::ObservationAnswer, path};
use openrunic_api_core::testing::{Answered, Demo};
use openrunic_database::tables::clinical::{Condition, Encounter, Observation};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::support::{Chart, days_ago, demo, exampla, nurseman, testina};

/// An observation about Exampla, with these fields.
async fn observed(demo: &Demo, fields: Value) -> Uuid {
    let new = with(json!({ "patientId": exampla(demo).await }), fields);
    demo.insert::<Observation>(&new).await.unwrap().id
}

fn with(observation: Value, fields: Value) -> Value {
    let mut all = json!({ "code": "8867-4", "display": "Heart rate", "effectiveAt": days_ago(1) });
    for more in [observation, fields] {
        all.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
    }
    all
}

/// The one field that is wrong, and why.
fn refused(answer: &Answered) -> (String, String) {
    assert_eq!(answer.status, 422, "{answer}");
    let mut said = answer.problem().unwrap().errors;
    assert_eq!(said.len(), 1, "{said:?}");
    let issue = said.remove(0);
    (issue.path, issue.message)
}

fn is(field: &str, message: &str) -> (String, String) {
    (field.to_owned(), message.to_owned())
}

const HAS_A_UNIT: &str = "a numeric observation must carry a UCUM unit";
const RIGHT_WAY_ROUND: &str = "referenceHigh must not be below referenceLow";

/// Any one of the four is enough. A smoking status is a code and has neither a number nor a unit, and no is
/// an answer as good as yes.
#[tokio::test]
async fn what_came_out_is_a_number_or_words_or_a_code_or_a_yes_or_a_no() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = json!({ "patientId": exampla(&demo).await });
    for came_out in [
        json!({ "valueNumber": 72, "unit": "/min" }),
        json!({ "valueText": "Regular" }),
        json!({ "valueCode": "266919005" }),
        json!({ "valueBoolean": true }),
        json!({ "valueBoolean": false }),
    ] {
        let answer = clinician
            .post(path::OBSERVATIONS, &with(patient.clone(), came_out.clone()))
            .await;
        assert_eq!(answer.status, 201, "{came_out}: {answer}");
        let there: Map<String, Value> = answer.json().unwrap();
        for name in [
            "valueNumber",
            "valueText",
            "valueCode",
            "valueBoolean",
            "unit",
        ] {
            let said = came_out.get(name).cloned().unwrap_or_default();
            assert_eq!(
                json!(there[name].as_f64()),
                json!(said.as_f64()),
                "{came_out}: {name}"
            );
            assert_eq!(there[name].is_null(), said.is_null(), "{came_out}: {name}");
        }
    }
    let nothing = clinician
        .post(path::OBSERVATIONS, &with(patient, json!({})))
        .await;
    assert_eq!(
        refused(&nothing),
        is("valueNumber", "an observation must carry a value")
    );
}

/// Seventy-two of what?
#[tokio::test]
async fn a_number_still_has_a_unit_after_a_change() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let one = path::observation(observed(&demo, json!({ "valueText": "Regular" })).await);
    let number = json!({ "valueNumber": 72 });
    assert_eq!(
        refused(&clinician.patch(&one, &number).await),
        is("unit", HAS_A_UNIT)
    );
    let both = json!({ "valueNumber": 72, "unit": "/min" });
    assert_eq!(clinician.patch(&one, &both).await.status, 200);
    // From now on the unit is there.
    let answer = clinician.patch(&one, &json!({ "valueNumber": 74 })).await;
    let there: ObservationAnswer = answer.json().unwrap();
    assert_eq!(
        (there.value_number, there.unit.as_deref()),
        (Some(74.0), Some("/min"))
    );
}

/// A saturation of 84 % was critical, and the 97 % that it should have been are not.
#[tokio::test]
async fn what_was_said_about_a_wrong_value_goes_with_it() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let first = json!({
        "valueNumber": 84, "unit": "%", "valueText": "84", "valueCode": "low", "interpretationCode": "LL",
    });
    let words = |text: Option<&str>, code: Option<&str>, meaning: Option<&str>| {
        [text, code, meaning].map(|word| word.map(ToOwned::to_owned))
    };
    let as_it_was = words(Some("84"), Some("low"), Some("LL"));
    let nothing = words(None, None, None);
    for (change, expected) in [
        (json!({ "valueNumber": 97 }), nothing.clone()),
        (
            json!({ "valueCode": "fine" }),
            words(None, Some("fine"), None),
        ),
        // 84 % was critical, and 84 mmHg may be what it should be.
        (
            json!({ "unit": "mm[Hg]" }),
            words(Some("84"), Some("low"), None),
        ),
        (
            json!({ "valueNumber": 97, "valueText": "97 after rest", "interpretationCode": "N" }),
            words(Some("97 after rest"), None, Some("N")),
        ),
        (
            json!({ "valueText": "84 at rest" }),
            words(Some("84 at rest"), Some("low"), None),
        ),
        // The same number is no other value, and a state says nothing about it.
        (json!({ "valueNumber": 84 }), as_it_was.clone()),
        (
            json!({ "valueNumber": 84, "valueCode": "low", "valueText": "84", "unit": "%" }),
            as_it_was.clone(),
        ),
        (json!({ "status": "ENTERED_IN_ERROR" }), as_it_was),
    ] {
        let one = path::observation(observed(&demo, first.clone()).await);
        let answer = clinician.patch(&one, &change).await;
        assert_eq!(answer.status, 200, "{change}: {answer}");
        let there: ObservationAnswer = answer.json().unwrap();
        let there = [
            there.value_text,
            there.value_code,
            there.interpretation_code,
        ];
        assert_eq!(there, expected, "{change}");
    }
    // Whoever smokes no longer smokes daily.
    let smokes = json!({ "valueBoolean": true, "valueText": "Daily", "interpretationCode": "A" });
    let one = path::observation(observed(&demo, smokes).await);
    let answer = clinician
        .patch(&one, &json!({ "valueBoolean": false }))
        .await;
    let there: ObservationAnswer = answer.json().unwrap();
    assert_eq!(there.value_boolean, Some(false));
    assert_eq!((there.value_text, there.interpretation_code), (None, None));

    // What nobody had measured before is no wrong value.
    let one = path::observation(observed(&demo, json!({ "valueText": "Regular" })).await);
    let measured = json!({ "valueNumber": 72, "unit": "/min" });
    let answer = clinician.patch(&one, &measured).await;
    let there: ObservationAnswer = answer.json().unwrap();
    assert_eq!(there.value_text.as_deref(), Some("Regular"));
}

#[tokio::test]
async fn what_is_usual_still_begins_before_it_ends_after_a_change() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let range = json!({ "valueText": "Regular", "referenceLow": 60, "referenceHigh": 100 });
    let one = path::observation(observed(&demo, range).await);
    for change in [
        json!({ "referenceLow": 100.5 }),
        json!({ "referenceHigh": 59.5 }),
        json!({ "referenceLow": 10, "referenceHigh": 9 }),
    ] {
        let answer = clinician.patch(&one, &change).await;
        assert_eq!(
            refused(&answer),
            is("referenceHigh", RIGHT_WAY_ROUND),
            "{change}"
        );
    }
    for change in [
        json!({ "referenceLow": 100 }),
        json!({ "referenceHigh": 120 }),
        json!({ "referenceLow": 10, "referenceHigh": 20 }),
    ] {
        let answer = clinician.patch(&one, &change).await;
        assert_eq!(answer.status, 200, "{change}: {answer}");
    }
}

/// Otherwise nobody could ever say that it is wrong.
#[tokio::test]
async fn what_was_recorded_wrongly_can_still_be_marked_as_entered_in_error() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let Chart { site, provider, .. } =
        Chart::of(&demo, testina(&demo).await, nurseman(&demo).await).await;
    let patient = exampla(&demo).await;
    let upside_down = json!({ "valueNumber": 72, "referenceLow": 100, "referenceHigh": 60 });
    let before_it_began = json!({
        "facilityId": site,
        "patientId": patient,
        "providerId": provider,
        "startedAt": days_ago(1),
        "endedAt": days_ago(2),
    });
    let over_before = json!({
        "patientId": patient,
        "code": "J06.9",
        "display": "Common cold",
        "onsetDate": "2026-02-01",
        "abatementDate": "2026-01-01",
    });
    let visit = demo.insert::<Encounter>(&before_it_began).await.unwrap().id;
    let problem = demo.insert::<Condition>(&over_before).await.unwrap().id;
    for (path, field) in [
        (
            path::observation(observed(&demo, upside_down).await),
            "status",
        ),
        (path::encounter(visit), "status"),
        (path::problem(problem), "verificationStatus"),
    ] {
        let answer = clinician
            .patch(&path, &json!({ field: "ENTERED_IN_ERROR" }))
            .await;
        assert_eq!(answer.status, 200, "{path}: {answer}");
        assert_eq!(answer.json::<Value>().unwrap()[field], "ENTERED_IN_ERROR");
    }
}

/// The columns of the database say how many digits there are.
#[tokio::test]
async fn a_number_is_kept_with_as_many_digits_as_there_is_room_for() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = json!({ "patientId": exampla(&demo).await, "unit": "1" });
    for (sent, kept) in [
        (1.234_567_8, 1.234_568),
        (-40.5, -40.5),
        (150.0, 150.0),
        (0.0, 0.0),
        (-0.0, 0.0),
        (999_999_999_999.0, 999_999_999_999.0),
    ] {
        let new = with(
            patient.clone(),
            json!({ "valueNumber": sent, "referenceLow": sent }),
        );
        let answer = clinician.post(path::OBSERVATIONS, &new).await;
        let there: ObservationAnswer = answer.json().unwrap();
        assert_eq!(
            (there.value_number, there.reference_low),
            (Some(kept), Some(kept)),
            "{sent}"
        );
        assert!(
            there.value_number.unwrap().is_sign_negative() == (kept < 0.0),
            "{sent}"
        );
    }
}
