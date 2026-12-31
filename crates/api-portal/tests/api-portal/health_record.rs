//! What a patient is shown of the facts in their chart.

use jiff::SignedDuration;
use openrunic_api_core::testing::Demo;
use openrunic_api_portal::{
    health_record::{
        AllergyAnswer, AllergySeverity, DocumentAnswer, HealthRecordAnswer, ImmunisationAnswer,
        MedicationAnswer, MedicationStatus, ProblemAnswer, ProblemStatus, RangeState, ResultAnswer,
    },
    path, routes,
};
use openrunic_database::tables::{
    clinical::{
        AllergyIntolerance, Condition, Immunization, MedicationRequest, MedicationStatement,
        Observation,
    },
    practice::User,
    registration::Document,
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{add, document, haemoglobin, moment, patient};

fn at(text: &str) -> Instant {
    text.parse().unwrap()
}

#[tokio::test]
async fn the_record_has_the_facts_and_no_explanation_that_nobody_has_written() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let recorded = "2026-02-03T04:05:06.789Z";
    let row = json!({
        "code": "J45.909",
        "display": "Unspecified asthma, uncomplicated",
        "clinicalStatus": "REMISSION",
        "note": "Worries more than it hurts.",
        "recordedAt": recorded,
    });
    let problem: Condition = add(&demo, id, row).await;
    let row = json!({
        "display": "Metformin 500 mg oral tablet",
        "sigText": "Take one tablet daily.",
        "effectiveStart": "2026-01-02",
        "reportedAt": recorded,
    });
    let medicine: MedicationStatement = add(&demo, id, row).await;
    let row = json!({
        "substanceDisplay": "Penicillin V",
        "reactionText": "Rash",
        "severity": "MODERATE",
        "criticality": "HIGH",
        "recordedAt": recorded,
    });
    let allergy: AllergyIntolerance = add(&demo, id, row).await;
    let row = json!({
        "cvxCode": "150",
        "display": "Influenza vaccine, quadrivalent",
        "doseQuantity": 0.5,
        "doseUnit": "mL",
        "administeredAt": recorded,
    });
    let vaccine: Immunization = add(&demo, id, row).await;
    let document: Document = add(&demo, id, document()).await;
    let result: Observation = add(&demo, id, haemoglobin()).await;

    let answer: HealthRecordAnswer = own.get(path::HEALTH_RECORD).await.json().unwrap();
    let text = |text: &str| text.to_owned();
    assert_eq!(
        answer,
        HealthRecordAnswer {
            problems: vec![ProblemAnswer {
                id: problem.id,
                plain: None,
                term: text("Unspecified asthma, uncomplicated"),
                code: text("J45.909"),
                recorded_on: at(recorded),
                status: ProblemStatus::Remission,
                is_confirmed: true,
            }],
            medications: vec![MedicationAnswer {
                id: medicine.id,
                plain: None,
                name: text("Metformin 500 mg oral tablet"),
                strength: None,
                unit: None,
                instruction: Some(text("Take one tablet daily.")),
                prescribed_by: None,
                started_on: at("2026-01-02T00:00:00Z"),
                status: MedicationStatus::Active,
                ends_on: None,
            }],
            allergies: vec![AllergyAnswer {
                id: allergy.id,
                plain: None,
                substance: text("Penicillin V"),
                is_current: true,
                reaction: Some(text("Rash")),
                severity: Some(AllergySeverity::Moderate),
                recorded_on: at(recorded),
            }],
            immunisations: vec![ImmunisationAnswer {
                id: vaccine.id,
                plain: None,
                vaccine: text("Influenza vaccine, quadrivalent"),
                given_on: at(recorded),
                dose_quantity: Some(0.5),
                dose_unit: Some(text("mL")),
            }],
            documents: vec![DocumentAnswer {
                id: document.id,
                plain: None,
                title: text("Consult note"),
                added_on: at("2026-03-05T05:06:07Z"),
                content_type: text("application/pdf"),
                byte_size: 20_480,
            }],
            results: vec![ResultAnswer {
                id: result.id,
                plain: None,
                name: text("Haemoglobin"),
                value: 11.2,
                written: None,
                unit: text("g/dL"),
                reference_range: text("12 to 16"),
                range: RangeState::OutOfRange,
                taken_on: at("2026-03-04T05:06:07Z"),
            }],
        }
    );
}

/// Adds rows that differ in one column, and says which of its values are shown and in which order.
async fn shown<T: openrunic_database::tables::Table>(
    demo: &Demo,
    (column, values): (&str, &[&str]),
    row: impl Fn() -> Value,
    list: &str,
) -> Vec<String> {
    let (id, own) = patient(demo).await;
    for value in values {
        let mut row = row();
        row[column] = json!(value);
        // It is found again by its name.
        for name in ["display", "title"] {
            if row.get(name).is_some() {
                row[name] = json!(value);
            }
        }
        add::<T>(demo, id, row).await;
    }
    let answer = own.get(path::HEALTH_RECORD).await;
    let answer: Value = serde_json::from_str(&answer.text()).unwrap();
    let rows = answer[list].as_array().unwrap().iter();
    let name = |row: &Value| {
        let names = ["term", "name", "vaccine", "title"].iter();
        let name = names.filter_map(|name| row[name].as_str()).next();
        name.unwrap().to_owned()
    };
    let mut names: Vec<_> = rows.map(name).collect();
    names.sort_unstable();
    names
}

/// A patient reads each of these as something they have, take or were given.
#[tokio::test]
async fn what_is_not_true_is_not_shown() {
    let demo = Demo::new(routes()).await.unwrap();
    let states = [
        "CONFIRMED",
        "DIFFERENTIAL",
        "ENTERED_IN_ERROR",
        "PROVISIONAL",
        "REFUTED",
        "UNCONFIRMED",
    ];
    let row = || json!({ "code": "R05", "display": "" });
    let problems = shown::<Condition>(&demo, ("verificationStatus", &states), row, "problems");
    let real = ["CONFIRMED", "DIFFERENTIAL", "PROVISIONAL", "UNCONFIRMED"];
    assert_eq!(problems.await, real);

    let states = [
        "ACTIVE",
        "COMPLETED",
        "ENTERED_IN_ERROR",
        "INTENDED",
        "NOT_TAKEN",
        "ON_HOLD",
        "STOPPED",
        "UNKNOWN",
    ];
    let row = || json!({ "display": "" });
    let medicines = shown::<MedicationStatement>(&demo, ("status", &states), row, "medications");
    let real = ["ACTIVE", "COMPLETED", "ON_HOLD", "STOPPED", "UNKNOWN"];
    assert_eq!(medicines.await, real);

    let states = ["COMPLETED", "ENTERED_IN_ERROR", "NOT_DONE"];
    let given = moment(SignedDuration::from_hours(-24));
    let row = || json!({ "cvxCode": "150", "display": "", "administeredAt": given });
    let vaccines = shown::<Immunization>(&demo, ("status", &states), row, "immunisations");
    assert_eq!(vaccines.await, ["COMPLETED"]);

    let states = ["CORRECTED", "ENTERED_IN_ERROR", "FINAL"];
    let results = shown::<Observation>(&demo, ("status", &states), haemoglobin, "results");
    assert_eq!(results.await, ["CORRECTED", "FINAL"]);
}

/// Somebody who reads the directions of a medicine takes it. So the record says of each whether they are to.
#[tokio::test]
async fn a_medicine_that_is_over_is_not_told_like_one_that_is_still_to_be_taken() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let day = |days: i64| moment(SignedDuration::from_hours(24 * days)).day();
    // Where the day ends last, yesterday can still go on.
    let (over, today, later) = (day(-2), day(0), day(2));
    for (status, last, expected, says_when) in [
        ("ACTIVE", None, "active", true),
        // They still take it on the last day itself.
        ("ACTIVE", Some(today), "active", true),
        ("ACTIVE", Some(later), "active", true),
        ("ACTIVE", Some(over), "finished", true),
        ("COMPLETED", None, "finished", true),
        ("STOPPED", Some(today), "stopped", true),
        ("STOPPED", Some(over), "stopped", true),
        // It would read as if they were to take it until then.
        ("COMPLETED", Some(later), "finished", false),
        ("STOPPED", Some(later), "stopped", false),
        ("ON_HOLD", Some(later), "on-hold", true),
        ("UNKNOWN", Some(later), "unknown", true),
        ("UNKNOWN", Some(over), "finished", true),
    ] {
        let row = json!({ "display": "Warfarin", "status": status, "effectiveEnd": last });
        let row: MedicationStatement = add(&demo, id, row).await;
        let answer: Value = own.get(path::HEALTH_RECORD).await.json().unwrap();
        let mut told = answer["medications"].as_array().unwrap().iter();
        let told = told.find(|told| told["id"] == json!(row.id)).unwrap();
        let said = [&told["status"], &told["endsOn"]];
        let last = last.filter(|_| says_when);
        assert_eq!(said, [&json!(expected), &json!(last)], "{status} {last:?}");
    }
}

/// A prescription changes nothing on the list of their medicines. The list alone would have them leave out what they were
/// just told to take, and nobody knows here whether the prescription is over by now as well.
#[tokio::test]
async fn a_medicine_that_was_prescribed_again_is_a_question_for_the_practice() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let now = moment(SignedDuration::ZERO);
    let at = |days: i64| Instant::from(*now + SignedDuration::from_hours(24 * days));
    let prescriber = demo
        .id_of::<User>("email", "a.okafor@demo.invalid")
        .await
        .unwrap();
    let new = |name: &str, status: &str, signed: Instant| {
        json!({
            "prescriberId": prescriber, "display": name, "sig": {}, "sigText": "One tablet daily.",
            "quantity": 28, "quantityUnit": "tablet", "status": status, "writtenAt": signed,
            "transmittedAt": signed, "updatedAt": signed,
        })
    };
    for (name, status, signed) in [
        ("Warfarin", "TRANSMITTED", at(-10)),
        ("Ramipril", "TRANSMITTED", at(-30)),
        ("Digoxin", "CANCELLED", at(-10)),
        ("Sotalol", "TRANSMITTED", at(-10)),
    ] {
        let _: MedicationRequest = add(&demo, id, new(name, status, signed)).await;
    }
    let list = |name: &str, status: &str, last: i64| {
        json!({
            "display": name, "status": status, "sigText": "Two tablets daily.", "updatedAt": at(-20),
            "reportedAt": at(-60), "effectiveStart": at(-60).day(), "effectiveEnd": at(last).day(),
        })
    };
    let said = |status: &str, how: &str, since: Instant, last: Option<Instant>| json!({ "status": status, "instruction": how, "startedOn": since, "endsOn": last.map(Instant::day) });
    let older = |mut entry: Value| {
        entry["updatedAt"] = json!(at(-30));
        entry["reportedAt"] = json!(at(-90));
        entry
    };
    let since = at(-60).day().begins();
    let (as_listed, as_prescribed) = ("Two tablets daily.", "One tablet daily.");
    for (row, expected) in [
        // It counts for the entry that was changed last, and the older one is what it was.
        (
            list("Warfarin", "STOPPED", -20),
            said("unknown", as_prescribed, at(-10), None),
        ),
        (
            older(list("Warfarin", "COMPLETED", -40)),
            said("finished", as_listed, since, Some(at(-40))),
        ),
        // The list has had the last word since that prescription.
        (
            list("Ramipril", "STOPPED", -20),
            said("stopped", as_listed, since, Some(at(-20))),
        ),
        // That one was taken back.
        (
            list("Digoxin", "STOPPED", -20),
            said("stopped", as_listed, since, Some(at(-20))),
        ),
        // They take it, and the list says so.
        (
            list("Sotalol", "ACTIVE", 20),
            said("active", as_listed, since, Some(at(20))),
        ),
    ] {
        let row: MedicationStatement = add(&demo, id, row).await;
        let answer: Value = own.get(path::HEALTH_RECORD).await.json().unwrap();
        let told = answer["medications"].as_array().unwrap();
        let told = told
            .iter()
            .find(|told| told["id"] == json!(row.id))
            .unwrap();
        for name in ["status", "instruction", "startedOn", "endsOn"] {
            assert_eq!(
                told[name], expected[name],
                "{name} of {}: {told}",
                row.display
            );
        }
    }
}

/// Nobody should read at home, before anybody has talked to them, that they have what a clinician only wants to rule out.
#[tokio::test]
async fn a_suspicion_says_that_it_is_one() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    for (certainty, expected) in [
        ("CONFIRMED", true),
        ("DIFFERENTIAL", false),
        ("PROVISIONAL", false),
        ("UNCONFIRMED", false),
    ] {
        let row = json!({ "code": "C50.9", "display": certainty, "verificationStatus": certainty });
        add::<Condition>(&demo, id, row).await;
        let answer: HealthRecordAnswer = own.get(path::HEALTH_RECORD).await.json().unwrap();
        let told = answer.problems.iter().find(|told| told.term == certainty);
        assert_eq!(told.unwrap().is_confirmed, expected, "{certainty}");
    }
}

/// Somebody who reads that they are over a problem which they still have may stop looking after it.
#[tokio::test]
async fn whether_a_problem_is_over_and_how_bad_a_reaction_was_are_told_as_they_are() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let states = [
        "ACTIVE",
        "INACTIVE",
        "RECURRENCE",
        "RELAPSE",
        "REMISSION",
        "RESOLVED",
    ];
    for state in states {
        let row = json!({ "code": "R05", "display": state, "clinicalStatus": state });
        add::<Condition>(&demo, id, row).await;
    }
    for severity in ["MILD", "MODERATE", "SEVERE"] {
        let row = json!({ "substanceDisplay": severity, "severity": severity });
        add::<AllergyIntolerance>(&demo, id, row).await;
    }
    let answer = own.get(path::HEALTH_RECORD).await;
    let answer: Value = serde_json::from_str(&answer.text()).unwrap();
    for (list, count, name, told) in [
        ("problems", 6, "term", "status"),
        ("allergies", 3, "substance", "severity"),
    ] {
        let rows = answer[list].as_array().unwrap();
        assert_eq!(rows.len(), count);
        for row in rows {
            let written = row[name].as_str().unwrap().to_lowercase();
            assert_eq!(row[told], json!(written));
        }
    }
}

#[tokio::test]
async fn an_allergy_says_whether_it_is_over() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let states = [("ACTIVE", true), ("INACTIVE", false), ("RESOLVED", false)];
    for (state, _) in states {
        let row = json!({ "substanceDisplay": state, "clinicalStatus": state });
        add::<AllergyIntolerance>(&demo, id, row).await;
    }
    let answer: HealthRecordAnswer = own.get(path::HEALTH_RECORD).await.json().unwrap();
    let told = |name: &str| {
        let mut rows = answer.allergies.iter();
        rows.find(|row| row.substance == name).unwrap().is_current
    };
    assert_eq!(
        states.map(|(state, _)| told(state)),
        states.map(|(_, is_current)| is_current)
    );
}

#[tokio::test]
async fn a_document_is_shown_when_it_was_filed_and_is_not_guarded() {
    let demo = Demo::new(routes()).await.unwrap();
    let states = ["ENTERED_IN_ERROR", "FILED", "INBOX", "SUPERSEDED"];
    let filed = shown::<Document>(&demo, ("status", &states), document, "documents");
    assert_eq!(filed.await, ["FILED"]);
    let classes = ["NORMAL", "RESTRICTED", "VERY_RESTRICTED"];
    let open = shown::<Document>(&demo, ("sensitivityClass", &classes), document, "documents");
    assert_eq!(open.await, ["NORMAL"]);
}

#[tokio::test]
async fn a_dose_is_a_number_with_its_unit_or_nothing() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let doses = [
        (json!(0.5), json!("mL")),
        (json!(5), Value::Null),
        (Value::Null, json!("mL")),
    ];
    for (hour, (quantity, unit)) in (1..).zip(&doses) {
        let row = json!({
            "cvxCode": "150",
            "display": "Influenza vaccine",
            "doseQuantity": quantity,
            "doseUnit": unit,
            "administeredAt": moment(SignedDuration::from_hours(-hour)),
        });
        add::<Immunization>(&demo, id, row).await;
    }
    let answer: HealthRecordAnswer = own.get(path::HEALTH_RECORD).await.json().unwrap();
    let vaccines = answer.immunisations.iter();
    let doses: Vec<_> = vaccines
        .map(|given| (given.dose_quantity, given.dose_unit.as_deref()))
        .collect();
    assert_eq!(doses, [(Some(0.5), Some("mL")), (None, None), (None, None)]);
}

/// What the laboratory said counts, whatever the number is. Only when it said nothing is the number compared.
#[tokio::test]
async fn a_result_says_where_it_is_and_not_what_that_means() {
    use RangeState::{InRange, OutOfRange, Unknown};

    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let (low, high) = (json!(12), json!(16));
    let none = Value::Null;
    let cases = [
        (json!("N"), 11.2, &low, &high, "12 to 16", InRange),
        (json!("H"), 13.0, &low, &high, "12 to 16", OutOfRange),
        (json!("HH"), 13.0, &none, &none, "", OutOfRange),
        (json!("L"), 13.0, &none, &none, "", OutOfRange),
        (json!("LL"), 13.0, &none, &none, "", OutOfRange),
        (json!("A"), 13.0, &none, &none, "", OutOfRange),
        (json!("AA"), 13.0, &none, &none, "", OutOfRange),
        (json!("S"), 13.0, &none, &none, "", Unknown),
        (none.clone(), 11.99, &low, &high, "12 to 16", OutOfRange),
        (none.clone(), 12.0, &low, &high, "12 to 16", InRange),
        (none.clone(), 16.0, &low, &high, "12 to 16", InRange),
        (none.clone(), 16.01, &low, &high, "12 to 16", OutOfRange),
        (none.clone(), 13.0, &low, &none, "at least 12", InRange),
        (none.clone(), 11.0, &low, &none, "at least 12", OutOfRange),
        (none.clone(), 13.0, &none, &high, "up to 16", InRange),
        (none.clone(), 17.0, &none, &high, "up to 16", OutOfRange),
    ];
    for (hour, (said, value, low, high, ..)) in (1..).zip(&cases) {
        let mut row = haemoglobin();
        row["interpretationCode"] = said.clone();
        row["valueNumber"] = json!(value);
        row["referenceLow"] = (*low).clone();
        row["referenceHigh"] = (*high).clone();
        row["effectiveAt"] = json!(moment(SignedDuration::from_hours(-hour)));
        add::<Observation>(&demo, id, row).await;
    }
    let answer: HealthRecordAnswer = own.get(path::HEALTH_RECORD).await.json().unwrap();
    let results = answer.results.iter();
    let found: Vec<_> = results
        .map(|result| (result.value, &*result.reference_range, result.range))
        .collect();
    let expected = cases.iter();
    let expected: Vec<_> = expected
        .map(|(_, value, _, _, reference, range)| (*value, *reference, *range))
        .collect();
    assert_eq!(found, expected);
}

#[tokio::test]
async fn a_result_without_a_number_or_its_unit_is_not_shown() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    for missing in ["valueNumber", "unit"] {
        let mut row = haemoglobin();
        row[missing] = Value::Null;
        row["valueText"] = json!("a little low");
        add::<Observation>(&demo, id, row).await;
    }
    let answer: HealthRecordAnswer = own.get(path::HEALTH_RECORD).await.json().unwrap();
    assert_eq!(answer.results, []);
}

#[tokio::test]
async fn the_latest_comes_first_and_a_day_that_is_not_known_is_when_it_was_told() {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    let told = |hours: i64| moment(SignedDuration::from_hours(-hours));
    let (earlier, later) = (told(2), told(1));
    let mut expected: Vec<Uuid> = Vec::new();
    for when in [earlier, later] {
        let row = json!({ "display": "Metformin 500 mg oral tablet", "reportedAt": when });
        let row: MedicationStatement = add(&demo, id, row).await;
        expected.insert(0, row.id);
        let row = json!({ "code": "R05", "display": "Cough", "recordedAt": when });
        add::<Condition>(&demo, id, row).await;
        let row = json!({ "substanceDisplay": "Penicillin V", "recordedAt": when });
        add::<AllergyIntolerance>(&demo, id, row).await;
        let mut row = document();
        row["receivedAt"] = json!(when);
        row["filedAt"] = Value::Null;
        add::<Document>(&demo, id, row).await;
    }
    let answer: HealthRecordAnswer = own.get(path::HEALTH_RECORD).await.json().unwrap();
    let medicines: Vec<Uuid> = answer.medications.iter().map(|taken| taken.id).collect();
    assert_eq!(medicines, expected);
    let latest_first = [later, earlier];
    let days: [Vec<Instant>; 4] = [
        answer
            .medications
            .iter()
            .map(|row| row.started_on)
            .collect(),
        answer.problems.iter().map(|row| row.recorded_on).collect(),
        answer.allergies.iter().map(|row| row.recorded_on).collect(),
        answer.documents.iter().map(|row| row.added_on).collect(),
    ];
    for days in days {
        assert_eq!(days, latest_first);
    }
}

/// What a patient reads of numbers with these things recorded beside them, in the same order.
async fn read_with(number: u8, said: impl IntoIterator<Item = &Value>) -> Vec<ResultAnswer> {
    let demo = Demo::new(routes()).await.unwrap();
    let (id, own) = patient(&demo).await;
    for (hour, said) in (1..).zip(said) {
        let mut row = haemoglobin();
        row["valueNumber"] = json!(number);
        row["effectiveAt"] = json!(moment(SignedDuration::from_hours(-hour)));
        for (field, value) in said.as_object().unwrap() {
            row[field] = value.clone();
        }
        add::<Observation>(&demo, id, row).await;
    }
    let answer = own.get(path::HEALTH_RECORD).await;
    answer.json::<HealthRecordAnswer>().unwrap().results
}

/// Whoever reads only the number takes "<20" for 20, which nobody has measured.
#[tokio::test]
async fn what_was_written_beside_a_number_is_said_when_it_says_something_else() {
    let cases = [
        (json!({ "valueText": "<20" }), Some("<20")),
        (json!({ "valueText": "haemolysed" }), Some("haemolysed")),
        // Somebody can have recorded that as a code.
        (json!({ "valueCode": "HEM" }), Some("HEM")),
        (json!({ "valueText": " 20.0 " }), None),
        (json!({ "valueText": "20 g/dL" }), None),
        (json!({ "valueText": " " }), None),
        (json!({}), None),
        // The laboratory can say it with its code alone,
        (json!({ "interpretationCode": ">" }), Some(">20")),
        // and also beside words that say something else.
        (
            json!({ "valueText": "haemolysed", "interpretationCode": ">" }),
            Some(">20, haemolysed"),
        ),
        (
            json!({ "valueText": "<20", "interpretationCode": ">" }),
            Some(">20, <20"),
        ),
    ];
    let found = read_with(20, cases.iter().map(|(said, _)| said)).await;
    let found = found.iter().map(|one| (one.value, one.written.as_deref()));
    let found: Vec<_> = found.collect();
    assert_eq!(found, cases.map(|(_, written)| (20.0, written)));
}

/// ">16" beside 16 is not a value of 16, which would be as expected. A patient reads the word for it first.
#[tokio::test]
async fn whether_a_value_is_as_expected_depends_on_what_is_written_beside_it() {
    use RangeState::{InRange, OutOfRange, Unknown};
    // It is as expected from 12 to 16.
    let cases = [
        (json!({ "valueText": "16 g/dL" }), InRange),
        (json!({ "valueText": ">16 g/dL" }), OutOfRange),
        (json!({ "valueText": "<16" }), Unknown),
        (json!({ "valueText": "haemolysed" }), Unknown),
        (json!({ "valueCode": "HEM" }), Unknown),
        (json!({ "interpretationCode": ">" }), OutOfRange),
        (json!({ "interpretationCode": "<" }), Unknown),
        (json!({ "interpretationCode": "QCF" }), Unknown),
        // That something is expected from zero on does not say that nothing can be below that.
        (json!({ "valueText": "<16", "referenceLow": 0 }), Unknown),
        (json!({ "valueText": "<16", "referenceLow": null }), InRange),
        // Below 16 and above it at once is not known.
        (
            json!({ "valueText": "<16", "referenceLow": null, "interpretationCode": ">" }),
            Unknown,
        ),
        (
            json!({ "valueText": "<16", "referenceLow": 0, "interpretationCode": "N" }),
            InRange,
        ),
        // What the laboratory says itself counts all the same.
        (
            json!({ "valueText": "<16", "interpretationCode": "N" }),
            InRange,
        ),
        (
            json!({ "valueText": "<16", "interpretationCode": "L" }),
            OutOfRange,
        ),
        (json!({ "interpretationCode": "HU" }), OutOfRange),
    ];
    let found = read_with(16, cases.iter().map(|(said, _)| said)).await;
    let found: Vec<_> = found.iter().map(|one| one.range).collect();
    assert_eq!(found, cases.map(|(_, range)| range));
}
