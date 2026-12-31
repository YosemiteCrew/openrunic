//! What visits, notes, problems, allergies, immunisations and observations have in common: one is
//! recorded, read, changed and found in a list, and all of it is written down.

use std::collections::BTreeSet;

use openrunic_api_clinical::{path, routes};
use openrunic_api_core::{
    Page, openapi,
    testing::{Answered, Demo, Person},
};
use openrunic_database::{
    Filter,
    tables::{
        clinical::{AllergyIntolerance, ClinicalNote, Condition, Immunization, Observation},
        forms::FormSubmission,
        scheduling::Appointment,
    },
};
use openrunic_schema::Instant;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::support::{
    Chart, actions, days_ago, demo, entries_of, exampla, join_care_team, newcomer, nurseman, site,
    testina,
};

pub type Fields = Map<String, Value>;

/// One of the six kinds of records.
pub struct Kind {
    /// Where they are.
    pub path: &'static str,
    /// What the audit trail calls their table.
    pub table: &'static str,
    /// How the name of what is done with one begins in the audit trail.
    pub action: &'static str,
    /// The least there is to say about one.
    pub least: Fields,
    /// What is there without being said.
    pub filled_in: Fields,
    /// Everything there is to say about one.
    pub everything: Fields,
    /// Everything about one that can be changed.
    pub change: Fields,
    /// Every way to narrow a list of them.
    pub narrowings: Vec<Narrowing>,
}

/// A way to narrow a list: the parameter, what is asked for, the column, and what is there in a record that
/// is only just not asked for.
type Narrowing = (&'static str, Value, &'static str, Value);

fn fields(value: Value) -> Fields {
    let Value::Object(fields) = value else {
        panic!("{value} has no fields");
    };
    fields
}

/// These fields, with others added or put in the place of some of them.
fn with(fields: &Fields, others: Value) -> Fields {
    let mut all = fields.clone();
    all.extend(self::fields(others));
    all
}

fn without(fields: &Fields, names: &[&str]) -> Fields {
    let mut rest = fields.clone();
    rest.retain(|name, _| !names.contains(&name.as_str()));
    rest
}

/// The six kinds, with records about Testina and a visit that is in her chart.
pub async fn kinds(demo: &Demo) -> [Kind; 6] {
    let clinician = demo.principal("clinician");
    let clinician = Uuid::parse_str(&clinician.subject).unwrap();
    let nurse = nurseman(demo).await;
    let Chart {
        patient,
        site: springfield,
        provider,
        visit,
        ..
    } = Chart::of(demo, testina(demo).await, clinician).await;
    let other = Chart::of(demo, exampla(demo).await, clinician).await;
    let another_visit = Chart::of(demo, patient, clinician).await.visit;
    let booking = json!({
        "facilityId": springfield,
        "patientId": patient,
        "providerId": provider,
        "typeCode": "FOLLOWUP",
        "typeDisplay": "Follow-up",
        "start": days_ago(30),
        "end": days_ago(30),
        "durationMinutes": 20,
    });
    let booking = demo.insert::<Appointment>(&booking).await.unwrap().id;
    let theirs = Filter::default().is("patientId", patient);
    let form = demo.rows::<FormSubmission>(&theirs).await.unwrap()[0].id;

    let about = |other: Uuid| ("patientId", json!(patient), "patientId", json!(other));
    let at = |other: Uuid| ("encounterId", json!(visit), "encounterId", json!(other));
    let same = |name, asked: &str, other: &str| (name, json!(asked), name, json!(other));
    let (before, first, next) = (
        "2026-08-13T08:59:59.999Z",
        "2026-08-13T09:00:00.000Z",
        "2026-08-13T09:00:00.001Z",
    );
    // It is there at the moment a window opens, and not any more at the moment it closes.
    let from = |column| ("from", json!(first), column, json!(before));
    let to = |column| ("to", json!(next), column, json!(next));

    let a_visit = fields(json!({
        "facilityId": springfield,
        "patientId": patient,
        "providerId": provider,
        "startedAt": first,
    }));
    let a_note = fields(json!({
        "patientId": patient,
        "encounterId": visit,
        "authorId": provider,
        "title": "Progress note",
        "blocks": [{ "type": "paragraph", "text": "Feels well.", "marks": [1, null] }],
    }));
    let a_problem = fields(json!({ "patientId": patient, "code": "J45.909", "display": "Asthma" }));
    let an_allergy = fields(json!({ "patientId": patient, "substanceDisplay": "Penicillin V" }));
    let a_dose = fields(json!({
        "patientId": patient,
        "cvxCode": "150",
        "display": "Influenza vaccine",
        "administeredAt": first,
    }));
    let an_observation = fields(json!({
        "patientId": patient,
        "code": "72166-2",
        "display": "Tobacco smoking status",
        "valueText": "Never smoked",
        "effectiveAt": first,
    }));
    [
        Kind {
            path: path::ENCOUNTERS,
            table: "Encounter",
            action: "encounter",
            everything: with(
                &a_visit,
                json!({
                    "appointmentId": booking,
                    "class": "VIRTUAL",
                    "status": "IN_PROGRESS",
                    "reasonCode": "R05",
                    "reasonText": "Cough",
                    "endedAt": "2026-08-13T09:30:00.000Z",
                }),
            ),
            least: a_visit,
            filled_in: fields(json!({
                "appointmentId": null,
                "class": "AMBULATORY",
                "status": "PLANNED",
                "reasonCode": null,
                "reasonText": null,
                "endedAt": null,
                "signedAt": null,
                "signedById": null,
            })),
            change: fields(json!({
                "status": "ON_HOLD",
                "class": "HOME",
                "providerId": nurse,
                "reasonCode": "R06",
                "reasonText": "Short of breath",
                "endedAt": "2026-08-13T10:00:00.000Z",
            })),
            narrowings: vec![
                about(other.patient),
                (
                    "facilityId",
                    json!(springfield),
                    "facilityId",
                    json!(site(demo, "RIV").await),
                ),
                ("providerId", json!(provider), "providerId", json!(nurse)),
                same("status", "IN_PROGRESS", "PLANNED"),
                from("startedAt"),
                to("startedAt"),
            ],
        },
        Kind {
            path: path::NOTES,
            table: "ClinicalNote",
            action: "note",
            everything: with(
                &a_note,
                json!({ "state": "UNSIGNED", "cosignerId": clinician }),
            ),
            least: a_note,
            filled_in: fields(json!({
                "state": "DRAFT",
                "cosignerId": null,
                "cosignedAt": null,
                "signedAt": null,
                "signedById": null,
                "lockedAt": null,
            })),
            change: fields(json!({
                "title": "Progress note, revised",
                "blocks": [{ "type": "heading", "text": "Plan" }, {}],
                "state": "AI_DRAFT_REVIEW",
                "cosignerId": nurse,
            })),
            narrowings: vec![
                about(other.patient),
                at(another_visit),
                ("authorId", json!(provider), "authorId", json!(nurse)),
                same("state", "UNSIGNED", "DRAFT"),
            ],
        },
        Kind {
            path: path::PROBLEMS,
            table: "Condition",
            action: "condition",
            everything: with(
                &a_problem,
                json!({
                    "encounterId": visit,
                    "category": "DENTAL",
                    "codeSystem": "http://snomed.info/sct",
                    "snomedCode": "195967001",
                    "clinicalStatus": "RECURRENCE",
                    "verificationStatus": "PROVISIONAL",
                    "onsetDate": "2020-04-01",
                    "abatementDate": "2026-01-15",
                    "severityCode": "255604002",
                    "bodySiteCode": "39607008",
                    "note": "Well controlled on an inhaled steroid.",
                }),
            ),
            least: a_problem,
            filled_in: fields(json!({
                "encounterId": null,
                "category": "PROBLEM_LIST_ITEM",
                "codeSystem": "http://hl7.org/fhir/sid/icd-10-cm",
                "snomedCode": null,
                "clinicalStatus": "ACTIVE",
                "verificationStatus": "CONFIRMED",
                "onsetDate": null,
                "abatementDate": null,
                "severityCode": null,
                "bodySiteCode": null,
                "note": null,
                "recordedById": null,
            })),
            change: fields(json!({
                "category": "SURGERY",
                "display": "Mild intermittent asthma",
                "clinicalStatus": "RESOLVED",
                "verificationStatus": "REFUTED",
                "abatementDate": "2026-08-13",
                "severityCode": "6736007",
                "bodySiteCode": "3341006",
                "note": "Resolved at follow-up.",
            })),
            narrowings: vec![
                about(other.patient),
                at(another_visit),
                same("category", "DENTAL", "PROBLEM_LIST_ITEM"),
                same("clinicalStatus", "RECURRENCE", "ACTIVE"),
                (
                    "currentOnly",
                    json!("true"),
                    "verificationStatus",
                    json!("REFUTED"),
                ),
                same("code", "J45.909", "J45.90"),
            ],
        },
        Kind {
            path: path::ALLERGIES,
            table: "AllergyIntolerance",
            action: "allergy",
            everything: with(
                &an_allergy,
                json!({
                    "type": "INTOLERANCE",
                    "category": "FOOD",
                    "criticality": "LOW",
                    "clinicalStatus": "INACTIVE",
                    "substanceCode": "7980",
                    "substanceCodeSystem": "http://www.nlm.nih.gov/research/umls/rxnorm",
                    "reactionCodes": ["247472004", "271807003"],
                    "reactionText": "Hives",
                    "severity": "MODERATE",
                    "onsetDate": "2019-06-02",
                    "note": "Reported by the patient.",
                }),
            ),
            least: an_allergy,
            filled_in: fields(json!({
                "type": "ALLERGY",
                "category": "MEDICATION",
                "criticality": "UNABLE_TO_ASSESS",
                "clinicalStatus": "ACTIVE",
                "substanceCode": null,
                "substanceCodeSystem": null,
                "reactionCodes": [],
                "reactionText": null,
                "severity": null,
                "onsetDate": null,
                "note": null,
                "recordedById": null,
            })),
            change: fields(json!({
                "clinicalStatus": "RESOLVED",
                "criticality": "HIGH",
                "category": "BIOLOGIC",
                "severity": "SEVERE",
                "reactionCodes": [],
                "reactionText": "Swelling",
                "note": "Rechecked at review.",
            })),
            narrowings: vec![
                about(other.patient),
                same("clinicalStatus", "INACTIVE", "ACTIVE"),
                same("criticality", "LOW", "HIGH"),
            ],
        },
        Kind {
            path: path::IMMUNISATIONS,
            table: "Immunization",
            action: "immunisation",
            everything: with(
                &a_dose,
                json!({
                    "encounterId": visit,
                    "status": "NOT_DONE",
                    "mvxCode": "TST",
                    "ndcCode": "00000-0000-02",
                    "lotNumber": "LOT-1",
                    "expirationDate": "2027-03-31",
                    "siteCode": "LD",
                    "routeCode": "IM",
                    "doseQuantity": 0.5,
                    "doseUnit": "mL",
                    "administeredById": nurse,
                    "visDate": "2026-01-02",
                    "refusalReasonCode": "IMMUNE",
                }),
            ),
            least: a_dose,
            filled_in: fields(json!({
                "encounterId": null,
                "status": "COMPLETED",
                "mvxCode": null,
                "ndcCode": null,
                "lotNumber": null,
                "expirationDate": null,
                "siteCode": null,
                "routeCode": null,
                "doseQuantity": null,
                "doseUnit": null,
                "administeredById": null,
                "visDate": null,
                "refusalReasonCode": null,
                "reportedToRegistryAt": null,
            })),
            change: fields(json!({
                "status": "ENTERED_IN_ERROR",
                "lotNumber": "LOT-4417",
                "expirationDate": "2027-04-30",
                "siteCode": "RD",
                "routeCode": "SC",
                "refusalReasonCode": "PATOBJ",
                "reportedToRegistryAt": "2026-08-13T12:00:00.000Z",
            })),
            narrowings: vec![
                about(other.patient),
                at(another_visit),
                same("cvxCode", "150", "15"),
                from("administeredAt"),
                to("administeredAt"),
            ],
        },
        Kind {
            path: path::OBSERVATIONS,
            table: "Observation",
            action: "observation",
            everything: with(
                &an_observation,
                json!({
                    "encounterId": visit,
                    "category": "LABORATORY",
                    "status": "PRELIMINARY",
                    "loincCode": "8867-4",
                    "codeSystem": "http://snomed.info/sct",
                    "valueNumber": 72.5,
                    "valueCode": "271636001",
                    "valueBoolean": false,
                    "unit": "/min",
                    "referenceLow": 60,
                    "referenceHigh": 100,
                    "interpretationCode": "N",
                    "bodySiteCode": "368209003",
                    "issuedAt": "2026-08-13T09:05:00.000Z",
                    "performerId": nurse,
                    "formSubmissionId": form,
                }),
            ),
            least: an_observation,
            filled_in: fields(json!({
                "encounterId": null,
                "category": "VITAL_SIGNS",
                "status": "FINAL",
                "loincCode": null,
                "codeSystem": "http://loinc.org",
                "valueNumber": null,
                "valueCode": null,
                "valueBoolean": null,
                "unit": null,
                "referenceLow": null,
                "referenceHigh": null,
                "interpretationCode": null,
                "bodySiteCode": null,
                "issuedAt": null,
                "performerId": null,
                "formSubmissionId": null,
            })),
            change: fields(json!({
                "status": "CORRECTED",
                "valueNumber": 68.25,
                "valueText": "Regular",
                "valueCode": "61086009",
                "valueBoolean": true,
                "unit": "{beats}/min",
                "referenceLow": 55.5,
                "referenceHigh": 90,
                "interpretationCode": "H",
                "issuedAt": "2026-08-13T09:30:00.000Z",
            })),
            narrowings: vec![
                about(other.patient),
                at(another_visit),
                same("category", "LABORATORY", "VITAL_SIGNS"),
                same("code", "72166-2", "72166"),
                same("loincCode", "8867-4", "8867"),
                from("effectiveAt"),
                to("effectiveAt"),
            ],
        },
    ]
}

/// Somebody records it. The answer has the record, and where it is.
async fn record(person: &Person<'_>, kind: &Kind, new: &Fields) -> (String, Fields) {
    let answer = person.post(kind.path, new).await;
    assert_eq!(answer.status, 201, "{}: {answer}", kind.path);
    (answer.header("location").to_owned(), answer.json().unwrap())
}

/// The record without what the server says about it by itself.
fn said(record: &Fields) -> Fields {
    without(record, &["id", "recordedAt", "createdAt", "updatedAt"])
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

#[tokio::test]
async fn what_nobody_says_is_filled_in() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    for kind in kinds(&demo).await {
        let (one, record) = record(&clinician, &kind, &kind.least).await;
        assert_eq!(one, format!("{}/{}", kind.path, text(&record["id"])));
        assert_eq!(clinician.get(&one).await.json::<Fields>().unwrap(), record);

        let expected = with(&kind.least, kind.filled_in.into());
        assert_eq!(said(&record), expected, "{}", kind.path);
        for name in ["recordedAt", "createdAt", "updatedAt"] {
            let Some(at) = record.get(name) else { continue };
            let at: Instant = text(at).parse().unwrap();
            assert!(
                (*Instant::now() - *at).as_secs() < 60,
                "{}: {name} is {at}",
                kind.path
            );
        }
    }
}

#[tokio::test]
async fn everything_that_is_said_is_kept() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    for kind in kinds(&demo).await {
        let (one, record) = record(&clinician, &kind, &kind.everything).await;
        assert_eq!(clinician.get(&one).await.json::<Fields>().unwrap(), record);
        let expected = with(&kind.filled_in, kind.everything.into());
        assert_eq!(said(&record), expected, "{}", kind.path);
    }
}

#[tokio::test]
async fn a_change_is_about_what_it_mentions_and_nothing_else() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    for kind in kinds(&demo).await {
        let (one, mut record) = record(&clinician, &kind, &kind.everything).await;
        for (name, value) in &kind.change {
            assert_ne!(
                record[name], *value,
                "{}: {name} is that already",
                kind.path
            );
            let answer = clinician.patch(&one, &json!({ name: value })).await;
            assert_eq!(answer.status, 200, "{}: {name}: {answer}", kind.path);
            let changed: Fields = answer.json().unwrap();
            let at = &changed["updatedAt"];
            assert!(
                text(at) > text(&record["updatedAt"]),
                "{}: {name}",
                kind.path
            );
            // What was said about a value that was wrong is not true of the right one.
            let was_wrong = kind.table == "Observation" && !record[name].is_null();
            let lost: &[&str] = match name.as_str() {
                "valueBoolean" | "valueCode" | "valueNumber" if was_wrong => &[
                    "interpretationCode",
                    "valueBoolean",
                    "valueCode",
                    "valueText",
                ],
                "unit" | "valueText" if was_wrong => &["interpretationCode"],
                _ => &[],
            };
            for column in lost {
                record = with(&record, json!({ *column: null }));
            }
            record = with(&record, json!({ name: value, "updatedAt": at }));
            assert_eq!(changed, record, "{}: {name}", kind.path);
        }
        assert_eq!(clinician.get(&one).await.json::<Fields>().unwrap(), record);
    }
}

#[tokio::test]
async fn everything_that_can_be_changed_can_be_changed_at_once() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    for kind in kinds(&demo).await {
        let (one, before) = record(&clinician, &kind, &kind.everything).await;
        let answer = clinician.patch(&one, &kind.change).await;
        assert_eq!(answer.status, 200, "{}: {answer}", kind.path);
        let changed: Fields = answer.json().unwrap();
        let expected = with(&before, kind.change.into());
        assert_eq!(said(&changed), said(&expected), "{}", kind.path);
    }
}

/// Another patient, another visit or another code is another record, and somebody has read this one
/// already.
#[tokio::test]
async fn what_a_record_is_about_cannot_be_changed() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    for kind in kinds(&demo).await {
        let (one, record) = record(&clinician, &kind, &kind.everything).await;
        let (known, new) = kind.change.iter().next().unwrap();
        for (name, value) in record
            .iter()
            .filter(|(name, _)| !kind.change.contains_key(*name))
        {
            // Something that can be changed is next to it, so it is this one that is refused.
            let answer = clinician
                .patch(&one, &json!({ name: value, known: new }))
                .await;
            assert_eq!(answer.status, 422, "{}: {name}: {answer}", kind.path);
            let said = answer.problem().unwrap().errors;
            assert_eq!(said.len(), 1, "{}: {said:?}", kind.path);
            assert_eq!(
                said[0].message,
                format!("Unrecognized key: \"{name}\""),
                "{}",
                kind.path
            );
        }
        let nothing = clinician.patch(&one, &json!({})).await;
        assert_eq!(nothing.status, 422, "{}: {nothing}", kind.path);
        assert_eq!(clinician.get(&one).await.json::<Fields>().unwrap(), record);
    }
}

/// Each of them is one step away from a record that is fine, so it is this step that is refused. It does not
/// get in with a change either.
#[tokio::test]
async fn what_cannot_be_is_refused_and_the_answer_says_where() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let long = |length| "x".repeat(length);
    let wrong: [Vec<(&str, Value)>; 6] = [
        vec![
            ("facilityId", json!({ "facilityId": "not-an-identifier" })),
            ("class", json!({ "class": "INPATIENT" })),
            ("status", json!({ "status": "FINISHED" })),
            ("reasonCode", json!({ "reasonCode": "" })),
            ("reasonCode", json!({ "reasonCode": long(65) })),
            ("reasonText", json!({ "reasonText": long(257) })),
            ("startedAt", json!({ "startedAt": "2026-08-13" })),
            ("endedAt", json!({ "endedAt": "2026-08-13T08:59:59.999Z" })),
        ],
        vec![
            ("blocks", json!({ "blocks": "not a list of blocks" })),
            ("blocks.0", json!({ "blocks": ["not a block"] })),
            ("blocks", json!({ "blocks": vec![json!({}); 501] })),
            ("title", json!({ "title": "" })),
            ("title", json!({ "title": long(257) })),
            ("state", json!({ "state": "FINALISED" })),
            ("state", json!({ "state": "SIGNED" })),
            ("state", json!({ "state": "AMENDED" })),
        ],
        vec![
            ("code", json!({ "code": long(65) })),
            ("clinicalStatus", json!({ "clinicalStatus": "BETTER" })),
            (
                "verificationStatus",
                json!({ "verificationStatus": "PROBABLY" }),
            ),
            ("onsetDate", json!({ "onsetDate": "2026-02-30" })),
            (
                "abatementDate",
                json!({ "onsetDate": "2026-01-02", "abatementDate": "2026-01-01" }),
            ),
            ("note", json!({ "note": long(20_001) })),
        ],
        vec![
            ("criticality", json!({ "criticality": "MAYBE" })),
            ("severity", json!({ "severity": "FATAL" })),
            ("reactionCodes", json!({ "reactionCodes": vec!["1"; 65] })),
            ("reactionCodes.1", json!({ "reactionCodes": ["1", ""] })),
        ],
        vec![
            ("status", json!({ "status": "GIVEN" })),
            ("doseQuantity", json!({ "doseQuantity": 0 })),
            ("doseQuantity", json!({ "doseQuantity": -0.5 })),
            // There is no room for so little of it, and it would be kept as nothing.
            ("doseQuantity", json!({ "doseQuantity": 0.000_4 })),
            ("doseQuantity", json!({ "doseQuantity": 100_000 })),
            ("doseUnit", json!({ "doseUnit": long(33) })),
        ],
        vec![
            ("category", json!({ "category": "WEATHER" })),
            ("unit", json!({ "valueNumber": 72 })),
            (
                "valueNumber",
                json!({ "valueNumber": "72", "unit": "/min" }),
            ),
            ("valueNumber", json!({ "valueNumber": 1e12, "unit": "1" })),
            (
                "valueNumber",
                json!({ "valueNumber": 0.000_000_4, "unit": "1" }),
            ),
            (
                "valueNumber",
                json!({ "valueNumber": -0.000_000_4, "unit": "1" }),
            ),
            (
                "referenceHigh",
                json!({ "referenceLow": 100, "referenceHigh": 60 }),
            ),
            ("referenceHigh", json!({ "referenceHigh": 1e12 })),
            ("referenceLow", json!({ "referenceLow": -1e12 })),
        ],
    ];
    let refused = |answer: Answered| {
        assert_eq!(answer.status, 422, "{answer}");
        let problem = answer.problem().unwrap();
        assert_eq!(problem.detail, "The request body failed validation.");
        let said = problem.errors.into_iter().map(|issue| issue.path);
        said.collect::<Vec<_>>()
    };
    for (kind, wrong) in kinds(&demo).await.iter().zip(wrong) {
        let post = async |body: Fields| refused(clinician.post(kind.path, &body).await);
        let (one, before) = record(&clinician, kind, &kind.least).await;
        for (field, wrong) in wrong {
            let body = with(&kind.least, wrong.clone());
            assert_eq!(post(body).await, [field], "{}: {wrong}", kind.path);
            // Where a note can go from where it is has tests of its own.
            let names = keys(wrong.as_object().unwrap());
            if field != "state" && names.is_subset(&keys(&kind.change)) {
                let said = refused(clinician.patch(&one, &wrong).await);
                assert_eq!(said, [field], "{one}: {wrong}");
            }
        }
        let after = clinician.get(&one).await.json::<Fields>().unwrap();
        assert_eq!(after, before, "{}", kind.path);
        // Whatever is in the least there is to say has to be said. An observation without what came out
        // says so where the number would be.
        for name in kind.least.keys() {
            let field = if name == "valueText" {
                "valueNumber"
            } else {
                name
            };
            let body = without(&kind.least, &[name]);
            assert_eq!(post(body).await, [field], "{}", kind.path);
        }
        // Nobody can say which practice it is for.
        let elsewhere = with(&kind.least, json!({ "tenantId": Uuid::now_v7() }));
        assert_eq!(post(elsewhere).await, [""], "{}", kind.path);
    }
}

/// The last step before that is not refused.
#[tokio::test]
async fn what_can_just_be_is_kept() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let long = |length| "x".repeat(length);
    let right: [Vec<Value>; 6] = [
        vec![
            json!({ "endedAt": "2026-08-13T09:00:00.000Z" }),
            json!({ "reasonCode": long(64), "reasonText": long(256) }),
        ],
        vec![
            json!({ "blocks": [], "title": long(256) }),
            json!({ "blocks": vec![json!({}); 500], "state": "AI_DRAFT_REVIEW" }),
            json!({ "state": "ENTERED_IN_ERROR" }),
        ],
        vec![
            json!({ "onsetDate": "2026-01-01", "abatementDate": "2026-01-01" }),
            json!({ "abatementDate": "2026-01-01" }),
            // Nobody but the practice knows all of its codes.
            json!({ "code": "a code of our own", "note": long(20_000) }),
        ],
        vec![json!({ "reactionCodes": vec!["1"; 64] })],
        vec![
            json!({ "doseQuantity": 0.001 }),
            json!({ "doseQuantity": 99_999.999 }),
        ],
        vec![
            json!({ "valueNumber": 999_999_999_999_i64, "unit": "1" }),
            json!({ "valueNumber": 0.000_001, "unit": "1" }),
            json!({ "valueNumber": -40.5, "unit": "Cel" }),
            json!({ "referenceLow": 60, "referenceHigh": 60 }),
            json!({ "referenceHigh": 60 }),
        ],
    ];
    for (kind, right) in kinds(&demo).await.iter().zip(right) {
        for right in right {
            let (_, record) = record(&clinician, kind, &with(&kind.least, right.clone())).await;
            assert_eq!(with(&record, right), record, "{}", kind.path);
        }
    }
}

/// The column has three digits behind the point. What is left of a dose after that is still a dose.
#[tokio::test]
async fn a_dose_is_kept_to_a_thousandth() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let [_, _, _, _, doses, _] = kinds(&demo).await;
    for (sent, kept) in [
        (0.000_5, 0.001),
        (0.062_5, 0.063),
        (99_999.999_4, 99_999.999),
    ] {
        let dose = with(&doses.least, json!({ "doseQuantity": sent }));
        let (_, record) = record(&clinician, &doses, &dose).await;
        assert_eq!(record["doseQuantity"], json!(kept), "{sent}");
    }
}

#[tokio::test]
async fn a_vaccine_that_was_given_after_all_has_no_reason_why_it_was_not() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let refused = json!({
        "patientId": testina(&demo).await, "status": "NOT_DONE", "cvxCode": "115", "display": "Tetanus",
        "administeredAt": "2026-08-12T09:10:00.000Z", "refusalReasonCode": "PATOBJ",
    });
    for (change, reason) in [
        (
            json!({ "status": "COMPLETED", "siteCode": "LD" }),
            Value::Null,
        ),
        (
            json!({ "status": "COMPLETED", "refusalReasonCode": "PATOBJ" }),
            Value::Null,
        ),
        // It is still a vaccine that nobody has given.
        (json!({ "status": "ENTERED_IN_ERROR" }), json!("PATOBJ")),
        (json!({ "refusalReasonCode": "IMMUNE" }), json!("IMMUNE")),
    ] {
        let dose = clinician.post(path::IMMUNISATIONS, &refused).await;
        let dose: Value = dose.json().unwrap();
        let address = path::immunisation(text(&dose["id"]));
        let answer = clinician.patch(&address, &change).await;
        let changed: Value = answer.json().unwrap();
        assert_eq!(changed["refusalReasonCode"], reason, "{change}");
    }
}

/// The registry has what the record said when it was told. So whoever takes a dose back, or puts its lot right, has something
/// to tell it again.
#[tokio::test]
async fn a_dose_that_is_changed_after_it_was_reported_waits_to_be_reported_again() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let given = json!({
        "patientId": testina(&demo).await, "cvxCode": "115", "display": "Tetanus",
        "administeredAt": "2026-08-12T09:10:00.000Z",
    });
    let (first, second) = (
        json!("2026-08-13T12:00:00.000Z"),
        json!("2026-08-14T12:00:00.000Z"),
    );
    for (change, reported) in [
        (json!({ "status": "ENTERED_IN_ERROR" }), Value::Null),
        (json!({ "lotNumber": "LOT-4417" }), Value::Null),
        // Whoever says when the registry was told means this change.
        (
            json!({ "lotNumber": "LOT-4417", "reportedToRegistryAt": second }),
            second.clone(),
        ),
        (json!({ "reportedToRegistryAt": second }), second.clone()),
    ] {
        let dose: Value = clinician
            .post(path::IMMUNISATIONS, &given)
            .await
            .json()
            .unwrap();
        let address = path::immunisation(text(&dose["id"]));
        let told = json!({ "reportedToRegistryAt": first });
        let told: Value = clinician.patch(&address, &told).await.json().unwrap();
        assert_eq!(told["reportedToRegistryAt"], first);
        let changed: Value = clinician.patch(&address, &change).await.json().unwrap();
        assert_eq!(changed["reportedToRegistryAt"], reported, "{change}");
    }
}

/// What came back is there again, and what was ruled out is not there whatever its state says.
#[tokio::test]
async fn what_a_patient_has_now_is_one_question() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = newcomer(&demo).await;
    join_care_team(&demo, patient, clinician.user).await;
    let mut now = Vec::new();
    let mut all = Vec::new();
    for (state, certainty, is_current) in [
        ("ACTIVE", "CONFIRMED", true),
        ("RECURRENCE", "CONFIRMED", true),
        ("RELAPSE", "CONFIRMED", true),
        ("ACTIVE", "UNCONFIRMED", true),
        ("ACTIVE", "PROVISIONAL", true),
        ("ACTIVE", "DIFFERENTIAL", true),
        ("ACTIVE", "REFUTED", false),
        ("RELAPSE", "ENTERED_IN_ERROR", false),
        ("REMISSION", "CONFIRMED", false),
        ("INACTIVE", "CONFIRMED", false),
        ("RESOLVED", "CONFIRMED", false),
    ] {
        let new = json!({
            "patientId": patient, "code": "J45.909", "display": format!("{state} {certainty}"),
            "clinicalStatus": state, "verificationStatus": certainty,
        });
        let answer = clinician.post(path::PROBLEMS, &new).await;
        assert_eq!(answer.status, 201, "{answer}");
        all.push(new["display"].clone());
        if is_current {
            now.push(new["display"].clone());
        }
    }
    for (more, expected) in [
        ("&currentOnly=true", &now),
        ("&currentOnly=false", &all),
        ("", &all),
    ] {
        let address = format!(
            "{}?patientId={patient}&pageSize=50&order=asc{more}",
            path::PROBLEMS
        );
        let page: Value = clinician.get(&address).await.json().unwrap();
        let found: BTreeSet<_> = page["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| text(&row["display"]))
            .collect();
        assert_eq!(found, expected.iter().map(text).collect(), "{more}");
        assert_eq!(page["page"]["total"], expected.len(), "{more}");
    }
}

/// A charge says for which of the diagnoses of its visit it is, by their numbers.
#[tokio::test]
async fn no_diagnosis_joins_those_of_a_visit_afterwards_or_leaves_them() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let [_, _, problems, ..] = kinds(&demo).await;
    let at_a_visit = with(
        &problems.least,
        json!({ "encounterId": problems.everything["encounterId"] }),
    );
    for (from, to, status) in [
        ("ENCOUNTER_DIAGNOSIS", "SURGERY", 422),
        ("PROBLEM_LIST_ITEM", "ENCOUNTER_DIAGNOSIS", 422),
        ("ENCOUNTER_DIAGNOSIS", "ENCOUNTER_DIAGNOSIS", 200),
        ("SURGERY", "PROBLEM_LIST_ITEM", 200),
    ] {
        let of_this_kind = |least: &Fields| with(least, json!({ "category": from }));
        let change = json!({ "category": to });
        let (one, before) = record(&clinician, &problems, &of_this_kind(&at_a_visit)).await;
        let answer = clinician.patch(&one, &change).await;
        assert_eq!(answer.status, status, "{from} to {to}: {answer}");
        if status == 422 {
            assert_eq!(answer.problem().unwrap().errors[0].path, "category");
            assert_eq!(clinician.get(&one).await.json::<Fields>().unwrap(), before);
        }
        // Nothing points at one that names no visit.
        let (one, _) = record(&clinician, &problems, &of_this_kind(&problems.least)).await;
        assert_eq!(
            clinician.patch(&one, &change).await.status,
            200,
            "{from} to {to}"
        );
    }
}

/// An asthma that was over in January and is back in August is not over. Whoever reads the chart elsewhere takes a last day
/// for its end.
#[tokio::test]
async fn a_problem_that_has_come_back_has_no_last_day() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let [_, _, problems, ..] = kinds(&demo).await;
    let over = json!({ "clinicalStatus": "RESOLVED", "abatementDate": "2026-01-15" });
    for (change, last_day) in [
        (json!({ "clinicalStatus": "ACTIVE" }), Value::Null),
        (json!({ "clinicalStatus": "RECURRENCE" }), Value::Null),
        (json!({ "clinicalStatus": "RELAPSE" }), Value::Null),
        (
            json!({ "clinicalStatus": "REMISSION" }),
            json!("2026-01-15"),
        ),
        (json!({ "clinicalStatus": "INACTIVE" }), json!("2026-01-15")),
        (json!({ "note": "Seen again." }), json!("2026-01-15")),
        // Whoever names a day means it.
        (
            json!({ "clinicalStatus": "ACTIVE", "abatementDate": "2026-08-01" }),
            json!("2026-08-01"),
        ),
    ] {
        let (one, _) = record(&clinician, &problems, &with(&problems.least, over.clone())).await;
        let answer = clinician.patch(&one, &change).await;
        assert_eq!(answer.status, 200, "{answer}");
        let kept = clinician.get(&one).await.json::<Fields>().unwrap();
        assert_eq!(kept["abatementDate"], last_day, "{change}");
    }
}

/// The day it began cannot be changed, so whatever says when it was over is held against what is there.
#[tokio::test]
async fn a_problem_is_not_over_before_it_began() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let [_, _, problems, ..] = kinds(&demo).await;
    let began = with(&problems.least, json!({ "onsetDate": "2026-01-15" }));
    let (one, before) = record(&clinician, &problems, &began).await;
    let day_before = json!({ "abatementDate": "2026-01-14" });
    let answer = clinician.patch(&one, &day_before).await;
    assert_eq!(answer.status, 422, "{answer}");
    let said = answer.problem().unwrap().errors.remove(0);
    assert_eq!(said.path, "abatementDate");
    assert_eq!(said.message, "abatementDate must not precede onsetDate");
    assert_eq!(clinician.get(&one).await.json::<Fields>().unwrap(), before);

    let same_day = json!({ "abatementDate": "2026-01-15" });
    let answer = clinician.patch(&one, &same_day).await;
    assert_eq!(answer.status, 200, "{answer}");
    // Of many a problem nobody knows when it began.
    let (one, _) = record(&clinician, &problems, &problems.least).await;
    let answer = clinician.patch(&one, &day_before).await;
    assert_eq!(answer.status, 200, "{answer}");
}

/// There is one character that no column keeps. Whoever sends it is told where it was: in a text, deep inside
/// a note, or in what somebody looks for.
#[tokio::test]
async fn a_text_that_cannot_be_kept_is_refused_wherever_it_is() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let odd = "\u{0}";
    let texts = [
        "reasonText",
        "title",
        "note",
        "reactionText",
        "lotNumber",
        "valueText",
    ];
    let deep = "blocks.0.text";
    let blocks = json!({ "blocks": [{ "text": [{ "deep": odd }] }] });
    let mut answers = Vec::new();
    for (kind, name) in kinds(&demo).await.iter().zip(texts) {
        let (one, before) = record(&clinician, kind, &kind.least).await;
        let mut texts = vec![(name, json!({ name: odd }))];
        if kind.path == path::NOTES {
            texts.push((deep, blocks.clone()));
        }
        for (at, text) in texts {
            let new = with(&kind.least, text.clone());
            answers.push((422, at, clinician.post(kind.path, &new).await));
            answers.push((422, at, clinician.patch(&one, &text).await));
        }
        assert_eq!(clinician.get(&one).await.json::<Fields>().unwrap(), before);
    }
    let patient = testina(&demo).await;
    let note = Chart::of(&demo, patient, clinician.user).await.signed;
    let answer = clinician.post(&path::addenda(note), &blocks).await;
    answers.push((422, deep, answer));
    for (list, filter) in [
        (path::PROBLEMS, "code"),
        (path::IMMUNISATIONS, "cvxCode"),
        (path::OBSERVATIONS, "code"),
        (path::OBSERVATIONS, "loincCode"),
    ] {
        let answer = clinician.get(&format!("{list}?{filter}=%00")).await;
        answers.push((400, filter, answer));
    }
    for (status, at, answer) in answers {
        assert_eq!(answer.status, status, "{answer}");
        let said = answer.problem().unwrap().errors;
        let said: Vec<_> = said
            .iter()
            .map(|issue| (issue.path.as_str(), issue.message.as_str()))
            .collect();
        let message = "Invalid string: must not contain a null character";
        assert_eq!(said, [(at, message)], "{answer}");
    }
}

/// Something that is not there does not get into a chart, whoever says it is. The answer names the field,
/// and nothing of the record is kept.
#[tokio::test]
async fn a_record_cannot_point_at_something_that_is_not_there() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let pointers: [&[&str]; 6] = [
        &["providerId", "appointmentId"],
        &["encounterId", "authorId"],
        &["encounterId"],
        &[],
        &["encounterId"],
        &["encounterId", "formSubmissionId"],
    ];
    for (kind, pointers) in kinds(&demo).await.iter().zip(pointers) {
        let nobody = with(&kind.least, json!({ "patientId": Uuid::now_v7() }));
        let answer = clinician.post(kind.path, &nobody).await;
        assert_eq!(answer.status, 404, "{}: {answer}", kind.path);
        assert_eq!(answer.problem().unwrap().detail, "No such patient.");
        let (one, before) = record(&clinician, kind, &kind.least).await;
        for &pointer in pointers {
            let nowhere = json!({ pointer: Uuid::now_v7() });
            let body = with(&kind.everything, nowhere.clone());
            let (answer, entries) = entries_of(&demo, clinician.post(kind.path, &body)).await;
            assert!(entries.is_empty(), "{:?}", actions(&entries));
            let mut answers = vec![answer];
            if kind.change.contains_key(pointer) {
                answers.push(clinician.patch(&one, &nowhere).await);
            }
            for answer in answers {
                assert_eq!(answer.status, 422, "{}: {pointer}: {answer}", kind.path);
                let said = answer.problem().unwrap().errors;
                assert_eq!(said.len(), 1, "{}: {said:?}", kind.path);
                assert_eq!(said[0].path, pointer, "{}", kind.path);
                assert_eq!(said[0].message, "there is no such record", "{}", kind.path);
            }
        }
        let after = clinician.get(&one).await.json::<Fields>().unwrap();
        assert_eq!(after, before, "{}", kind.path);
    }
}

/// The names in a list that the audit trail keeps.
fn names(list: &Value) -> BTreeSet<&str> {
    list.as_array().unwrap().iter().map(text).collect()
}

fn keys(fields: &Fields) -> BTreeSet<&str> {
    fields.keys().map(String::as_str).collect()
}

#[tokio::test]
async fn what_is_recorded_or_changed_is_written_down_with_who_did_it() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    for kind in kinds(&demo).await {
        let ((one, record), entries) =
            entries_of(&demo, record(&clinician, &kind, &kind.everything)).await;
        assert_eq!(actions(&entries), [format!("{}.created", kind.action)]);
        let entry = &entries[0];
        assert_eq!(entry.actor_id, clinician.user.to_string());
        assert_eq!(
            (entry.outcome.as_str(), entry.breakglass),
            ("success", false)
        );
        assert_eq!(entry.purpose_of_use.as_deref(), Some("TREAT"));
        assert_eq!(entry.target_type, kind.table);
        assert_eq!(json!(entry.target_id), record["id"]);
        // It is found by the patient, by the visit and by the site.
        let place = json!([entry.patient_id, entry.encounter_id, entry.facility_id]);
        let there = |name| record.get(name).cloned().unwrap_or_default();
        let expected = json!([
            there("patientId"),
            there("encounterId"),
            there("facilityId")
        ]);
        assert_eq!(place, expected, "{}", kind.path);
        // It says which columns were written, and nothing of what is in them.
        let written = names(&entry.metadata.as_ref().unwrap()["fields"]);
        let columns = without(&record, &["id", "createdAt", "updatedAt"]);
        assert_eq!(written, keys(&columns), "{}", kind.path);

        let (_, entries) = entries_of(&demo, clinician.patch(&one, &kind.change)).await;
        let changed = format!("{}.updated", kind.action);
        assert_eq!(
            actions(&entries),
            ["chart.access", changed.as_str(), "phi.read"]
        );
        let entry = &entries[1];
        assert_eq!(json!(entry.target_id), record["id"]);
        let place = json!([entry.patient_id, entry.encounter_id, entry.facility_id]);
        assert_eq!(place, expected, "{}", kind.path);
        let written = names(&entry.metadata.as_ref().unwrap()["fields"]);
        assert_eq!(written, keys(&kind.change), "{}", kind.path);
    }
}

/// Which records with one of these identifiers are on the page.
fn among<'a>(page: &'a Page<Fields>, ids: &BTreeSet<&str>) -> BTreeSet<&'a str> {
    let on_it = page.data.iter().map(|record| text(&record["id"]));
    on_it.filter(|id| ids.contains(id)).collect()
}

/// With one record for each filter that is only just not asked for, a filter that is forgotten, that looks
/// at another column or that is wrong at the edge of a window shows one too many or one too few.
#[tokio::test]
async fn every_filter_of_a_list_leaves_out_what_was_not_asked_for() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let document = openapi::document(&routes()).unwrap();
    for kind in kinds(&demo).await {
        // A booking has one visit and no more, and here every record has to have everything else alike.
        let alike = without(&kind.everything, &["appointmentId", "endedAt"]);
        let mut ids = Vec::new();
        let others = kind
            .narrowings
            .iter()
            .map(|(.., column, other)| json!({ *column: other }));
        for step in [json!({})].into_iter().chain(others) {
            let new = with(&alike, step);
            let id = if new["patientId"] == alike["patientId"] {
                let (_, record) = record(&clinician, &kind, &new).await;
                text(&record["id"]).to_owned()
            } else {
                // It names a visit of somebody else. Only one that was there before can do that.
                add(&demo, kind.path, &new).await
            };
            ids.push(id);
        }
        let all: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
        let (asked_for, others) = ids.split_first().unwrap();

        let mut together = format!("{}?pageSize=100", kind.path);
        for ((name, asked, ..), other) in kind.narrowings.iter().zip(others) {
            let filter = format!("&{name}={}", text(asked));
            let page = clinician
                .get(&format!("{}?pageSize=100{filter}", kind.path))
                .await;
            let page: Page<Fields> = page.json().unwrap();
            let mut expected = all.clone();
            expected.remove(other.as_str());
            assert_eq!(among(&page, &all), expected, "{}: {name}", kind.path);
            together += &filter;
        }
        let page: Page<Fields> = clinician.get(&together).await.json().unwrap();
        let found: Vec<_> = page.data.iter().map(|record| text(&record["id"])).collect();
        assert_eq!(
            (found, page.page.total),
            (vec![asked_for.as_str()], 1),
            "{}",
            kind.path
        );

        // There is no filter that was not tried.
        let parameters = document["paths"][kind.path]["get"]["parameters"]
            .as_array()
            .unwrap();
        let names = parameters.iter().map(|parameter| text(&parameter["name"]));
        let others = ["page", "pageSize", "leaveOutClosed", "sort", "order"];
        let filters: BTreeSet<_> = names.filter(|name| !others.contains(name)).collect();
        let tried: BTreeSet<_> = kind.narrowings.iter().map(|(name, ..)| *name).collect();
        assert_eq!(filters, tried, "{}", kind.path);
    }
}

/// Adds a record at a moment that the API does not let anybody choose, or as the API would.
async fn add(demo: &Demo, path: &str, record: &Fields) -> String {
    let id = match path {
        path::NOTES => demo.insert::<ClinicalNote>(record).await.unwrap().id,
        path::PROBLEMS => demo.insert::<Condition>(record).await.unwrap().id,
        path::ALLERGIES => demo.insert::<AllergyIntolerance>(record).await.unwrap().id,
        path::IMMUNISATIONS => demo.insert::<Immunization>(record).await.unwrap().id,
        path::OBSERVATIONS => demo.insert::<Observation>(record).await.unwrap().id,
        path => {
            let answer = demo.signed_in_as("clinician").post(path, record).await;
            return text(&answer.json::<Value>().unwrap()["id"]).to_owned();
        }
    };
    id.to_string()
}

#[tokio::test]
async fn a_list_goes_either_way_by_everything_it_can_be_sorted_by() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = exampla(&demo).await;
    let columns = [
        "startedAt",
        "signedAt",
        "recordedAt",
        "recordedAt",
        "administeredAt",
        "effectiveAt",
    ];
    for (kind, column) in kinds(&demo).await.iter().zip(columns) {
        // The order in which they are written down is not the order in which they happened, and two of
        // them happened at the same moment.
        let mut ids = Vec::new();
        let (late, soon) = (days_ago(3), days_ago(5));
        for at in [late, soon, late] {
            let about = json!({ "patientId": patient, column: at });
            ids.push(add(&demo, kind.path, &with(&kind.least, about)).await);
        }
        let [first, early, third] = ids.try_into().unwrap();
        let of_these = [&first, &early, &third];
        let sorted = async |query: &str| -> Vec<String> {
            let path = format!("{}?patientId={patient}&pageSize=100{query}", kind.path);
            let page: Page<Fields> = clinician.get(&path).await.json().unwrap();
            let ids = page
                .data
                .iter()
                .map(|record| text(&record["id"]).to_owned());
            ids.filter(|id| of_these.contains(&id)).collect()
        };
        let rising = [&early, &first, &third];
        // What is equal stays in the order in which it was written down, whichever way the list goes.
        let falling = [&first, &third, &early];
        assert_eq!(
            sorted(&format!("&sort={column}")).await,
            rising.map(Clone::clone)
        );
        assert_eq!(
            sorted(&format!("&sort={column}&order=asc")).await,
            rising.map(Clone::clone)
        );
        assert_eq!(
            sorted(&format!("&sort={column}&order=desc")).await,
            falling.map(Clone::clone)
        );
        let written = [&first, &early, &third];
        assert_eq!(sorted("&sort=createdAt").await, written.map(Clone::clone));
        let backwards = [&third, &early, &first];
        assert_eq!(
            sorted("&sort=createdAt&order=desc").await,
            backwards.map(Clone::clone)
        );
        // Without a word about it, notes come as they were begun and everything else as it happened.
        let usual = if kind.path == path::NOTES {
            written
        } else {
            rising
        };
        assert_eq!(sorted("").await, usual.map(Clone::clone), "{}", kind.path);
    }
}

#[tokio::test]
async fn a_page_says_which_one_it_is_and_of_how_many() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let page = async |query: &str| -> (Vec<Value>, Value) {
        let page = clinician.get(&format!("{}?{query}", path::PROBLEMS)).await;
        let page: Page<Fields> = page.json().unwrap();
        let ids = page
            .data
            .iter()
            .map(|record| record["id"].clone())
            .collect();
        (ids, serde_json::to_value(page.page).unwrap())
    };
    let (first, which) = page("").await;
    assert_eq!(first.len(), 25);
    assert_eq!(
        which,
        json!({ "page": 1, "pageSize": 25, "total": 30, "totalPages": 2 })
    );
    let (last, which) = page("page=2").await;
    assert_eq!(last.len(), 5);
    assert_eq!(
        which,
        json!({ "page": 2, "pageSize": 25, "total": 30, "totalPages": 2 })
    );
    let (beyond, which) = page("page=9&pageSize=7").await;
    assert!(beyond.is_empty());
    assert_eq!(
        which,
        json!({ "page": 9, "pageSize": 7, "total": 30, "totalPages": 5 })
    );

    // All of these were recorded at the same moment, and the pages still have each of them once.
    let mut turned = Vec::new();
    for number in 1..=5 {
        turned.extend(
            page(&format!("page={number}&pageSize=7&order=desc"))
                .await
                .0,
        );
    }
    assert_eq!(turned, [first, last].concat());
}
