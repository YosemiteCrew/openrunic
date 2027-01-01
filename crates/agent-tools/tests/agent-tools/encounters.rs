//! `encounters.prepareBrief`.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use openrunic_agent_tools::{
    Error, Request,
    testing::{self, PATIENT, RecordedApi},
    tools,
};
use serde_json::{Value, json};

use super::support::{
    OTHER_PATIENT, OTHER_RECORD, RECORD, asked, clinician, fields, refusal, run, source, with,
    without,
};

/// The visit that is coming up.
fn visit() -> Value {
    json!({
        "id": RECORD,
        "patientId": PATIENT,
        "status": "PLANNED",
        "class": "AMBULATORY",
        "reasonCode": "Z00.00",
        "reasonText": "Annual wellness visit",
        "startedAt": "2026-09-15T10:00:00.000Z",
        "updatedAt": "2026-09-01T10:00:00.000Z"
    })
}

fn past_visit() -> Value {
    json!({
        "id": OTHER_RECORD,
        "patientId": PATIENT,
        "status": "COMPLETED",
        "class": "AMBULATORY",
        "reasonCode": "Z00.01",
        "reasonText": "Follow-up visit",
        "startedAt": "2026-06-01T10:00:00.000Z",
        "updatedAt": "2026-06-01T10:30:00.000Z"
    })
}

fn problem() -> Value {
    json!({
        "id": "problem-1",
        "patientId": PATIENT,
        "code": "I10",
        "codeSystem": "ICD-10-CM",
        "display": "Essential (primary) hypertension",
        "clinicalStatus": "RECURRENCE",
        "verificationStatus": "CONFIRMED",
        "onsetDate": "2025-01-15"
    })
}

fn medicine() -> Value {
    json!({
        "id": "medicine-1",
        "patientId": PATIENT,
        "display": "Lisinopril 10mg tablet",
        "sigText": "Take 1 tablet by mouth daily",
        "source": "PATIENT_REPORTED",
        "effectiveStart": "2025-02-01",
        "effectiveEnd": "2026-08-31"
    })
}

fn prescription() -> Value {
    json!({
        "id": "prescription-1",
        "patientId": PATIENT,
        "display": "Amoxicillin 500 mg oral capsule",
        "sigText": "Take 1 capsule three times daily",
        "status": "TRANSMITTED",
        "writtenAt": "2026-08-30T10:00:00.000Z"
    })
}

fn allergy() -> Value {
    json!({
        "id": "allergy-1",
        "patientId": PATIENT,
        "criticality": "HIGH",
        "substanceDisplay": "Penicillin",
        "reactionText": "Wheezing",
        "severity": "MODERATE"
    })
}

fn vaccination() -> Value {
    json!({
        "id": "immunisation-1",
        "patientId": PATIENT,
        "status": "COMPLETED",
        "display": "Influenza, injectable, quadrivalent",
        "administeredAt": "2025-10-15T10:00:00.000Z"
    })
}

fn blood_pressure() -> Value {
    json!({
        "id": "observation-1",
        "patientId": PATIENT,
        "status": "FINAL",
        "display": "Systolic blood pressure",
        "valueNumber": 138,
        "valueText": null,
        "valueCode": null,
        "unit": "mmHg",
        "interpretationCode": "H",
        "effectiveAt": "2026-08-01T10:00:00.000Z"
    })
}

/// The lists the API has, by the end of their path, and what the message calls each.
const LISTS: [(&str, &str); 7] = [
    ("problems", "problems"),
    ("medications/statements", "medications"),
    ("medications/prescriptions", "prescriptions"),
    ("allergies", "allergies"),
    ("immunisations", "immunisations"),
    ("observations", "observations"),
    ("encounters", "encounters"),
];

/// What an API answers that has this visit, and one row in every list but those given.
fn answers(visit: Value, lists: Value) -> impl Fn(&Request) -> Value + Send + Sync {
    let usual = json!({
        "problems": [problem()],
        "medications/statements": [medicine()],
        "medications/prescriptions": [],
        "allergies": [allergy()],
        "immunisations": [vaccination()],
        "observations": [blood_pressure()],
        "encounters": [visit, past_visit()]
    });
    let lists = with(usual, lists);
    move |request| {
        let path = request.path.strip_prefix("/bff/v0/").unwrap();
        match lists.get(path) {
            Some(rows) => json!({ "data": rows, "page": { "total": 7 } }),
            None => visit.clone(),
        }
    }
}

fn chart(visit: Value, lists: Value) -> Arc<RecordedApi> {
    let answers = answers(visit, lists);
    RecordedApi::new(move |request| Ok(answers(request)))
}

async fn brief(api: &Arc<RecordedApi>) -> Result<Value, Error> {
    let sent = json!({ "encounterId": RECORD });
    run(&tools::encounters_prepare_brief(), clinician(), api, sent).await
}

#[tokio::test]
async fn a_brief_holds_what_is_on_record_and_where_each_of_it_is() {
    let api = chart(visit(), json!({}));
    let brief = brief(&api).await.unwrap();
    let visit = format!("GET /bff/v0/encounters/{RECORD}");
    let list = |path, terms| format!("GET /bff/v0/{path} patientId={PATIENT} {terms} order=desc");
    assert_eq!(
        asked(&api),
        [
            visit.clone(),
            // So is what they suffer from now. An illness that has come back is not `ACTIVE`.
            list("problems", "currentOnly=true pageSize=50 sort=recordedAt"),
            list(
                "medications/statements",
                "status=ACTIVE pageSize=50 sort=reportedAt"
            ),
            // Which of them count beside that list is for the API to say.
            list(
                "medications/prescriptions",
                "besideTheList=true pageSize=50 sort=writtenAt"
            ),
            list(
                "allergies",
                "clinicalStatus=ACTIVE pageSize=50 sort=recordedAt"
            ),
            list("immunisations", "pageSize=20 sort=administeredAt"),
            list("observations", "pageSize=20 sort=effectiveAt"),
            list("encounters", "pageSize=10 sort=startedAt"),
            // And once more, to be sure that it is still what it was.
            visit,
        ]
    );
    let section = |name, card| {
        json!({
            "section": name,
            "state": "present",
            "count": 1,
            "reason": null,
            "items": [card]
        })
    };
    let card = |kind, id, label, field, fields: &[(&str, &str)]| {
        let fields = fields
            .iter()
            .map(|(name, value)| json!({ "name": name, "value": value }));
        json!({
            "type": kind,
            "id": id,
            "label": label,
            "fields": fields.collect::<Vec<_>>(),
            "source": { "resourceType": kind, "resourceId": id, "field": field }
        })
    };
    assert_eq!(
        brief,
        json!({
            "queryRan": format!("encounter brief for {RECORD}"),
            "encounterId": RECORD,
            "patientId": PATIENT,
            "sourceVersion": "2026-09-01T10:00:00.000Z",
            "encounterStatus": "PLANNED",
            "encounterClass": "AMBULATORY",
            "encounterReason": "Annual wellness visit",
            "startedAt": "2026-09-15T10:00:00.000Z",
            "encounter": card(
                "Encounter", RECORD, "Annual wellness visit", "reasonText",
                &[
                    ("status", "PLANNED"),
                    ("class", "AMBULATORY"),
                    ("startedAt", "2026-09-15T10:00:00.000Z"),
                ],
            ),
            "sections": [
                section("active-problems", card(
                    "Problem", "problem-1", "Essential (primary) hypertension", "display",
                    &[
                        ("code", "ICD-10-CM I10"),
                        ("clinicalStatus", "RECURRENCE"),
                        ("verificationStatus", "CONFIRMED"),
                        ("onsetDate", "2025-01-15"),
                    ],
                )),
                section("current-medications", card(
                    "MedicationStatement", "medicine-1", "Lisinopril 10mg tablet", "display",
                    &[
                        ("sigText", "Take 1 tablet by mouth daily"),
                        ("source", "PATIENT_REPORTED"),
                        ("effectiveStart", "2025-02-01"),
                        ("effectiveEnd", "2026-08-31"),
                    ],
                )),
                section("active-allergies", card(
                    "Allergy", "allergy-1", "Penicillin", "substanceDisplay",
                    &[
                        ("criticality", "HIGH"),
                        ("severity", "MODERATE"),
                        ("reactionText", "Wheezing"),
                    ],
                )),
                section("recent-immunisations", card(
                    "Immunisation", "immunisation-1", "Influenza, injectable, quadrivalent",
                    "display",
                    &[("status", "COMPLETED"), ("administeredAt", "2025-10-15T10:00:00.000Z")],
                )),
                section("recent-observations", card(
                    "Observation", "observation-1", "Systolic blood pressure", "display",
                    &[
                        ("status", "FINAL"),
                        ("value", "138 mmHg"),
                        ("interpretationCode", "H"),
                        ("effectiveAt", "2026-08-01T10:00:00.000Z"),
                    ],
                )),
                // The visit itself is among the latest, and is not one of those before it.
                section("recent-encounters", card(
                    "Encounter", OTHER_RECORD, "Follow-up visit", "reasonText",
                    &[
                        ("status", "COMPLETED"),
                        ("class", "AMBULATORY"),
                        ("startedAt", "2026-06-01T10:00:00.000Z"),
                    ],
                ))
            ]
        })
    );
}

/// Whoever reads that there are no current medicines may prescribe a second time what was prescribed here.
#[tokio::test]
async fn what_was_prescribed_here_is_among_the_current_medicines() {
    let lists = json!({ "medications/prescriptions": [prescription()] });
    for (listed, count) in [(json!([]), 1), (json!([medicine()]), 2)] {
        let lists = with(lists.clone(), json!({ "medications/statements": listed }));
        let brief = brief(&chart(visit(), lists)).await.unwrap();
        let section = &brief["sections"][1];
        assert_eq!(
            (&section["section"], &section["count"]),
            (&json!("current-medications"), &json!(count))
        );
        let card = &section["items"][count - 1];
        assert_eq!(card["label"], "Amoxicillin 500 mg oral capsule");
        let shown = [
            "sigText: Take 1 capsule three times daily",
            "status: TRANSMITTED",
            "writtenAt: 2026-08-30T10:00:00.000Z",
        ];
        assert_eq!(fields(card), shown);
        assert_eq!(source(card), "MedicationRequest/prescription-1/display");
    }
}

/// 210 mmHg that were written into the wrong chart are nobody's blood pressure.
#[tokio::test]
async fn what_was_never_measured_is_not_in_a_brief() {
    let in_state = |status: &str| with(blood_pressure(), json!({ "status": status }));
    for (status, count) in [
        ("REGISTERED", 1),
        ("PRELIMINARY", 1),
        ("CORRECTED", 1),
        ("CANCELLED", 0),
        ("ENTERED_IN_ERROR", 0),
    ] {
        let lists = json!({ "observations": [in_state(status)] });
        let brief = brief(&chart(visit(), lists)).await.unwrap();
        assert_eq!(brief["sections"][4]["count"], count, "{status}");
    }
}

#[tokio::test]
async fn every_record_of_a_list_is_shown_and_not_only_the_latest() {
    let diabetes = with(
        problem(),
        json!({ "id": "problem-2", "display": "Type 2 diabetes" }),
    );
    let undated = with(diabetes, json!({ "onsetDate": null }));
    let api = chart(visit(), json!({ "problems": [problem(), undated] }));
    let section = &brief(&api).await.unwrap()["sections"][0];
    assert_eq!(section["count"], 2);
    assert_eq!(source(&section["items"][0]), "Problem/problem-1/display");
    assert_eq!(source(&section["items"][1]), "Problem/problem-2/display");
    // What is not on record is left out, and not shown as nothing.
    let known = [
        "code: ICD-10-CM I10",
        "clinicalStatus: RECURRENCE",
        "verificationStatus: CONFIRMED",
    ];
    assert_eq!(fields(&section["items"][1]), known);
}

#[tokio::test]
async fn a_line_that_nobody_filled_in_is_left_out() {
    let api = chart(
        visit(),
        json!({
            "medications/statements": [with(medicine(), json!({ "sigText": null, "effectiveStart": null, "effectiveEnd": null }))],
            "allergies": [with(allergy(), json!({ "severity": null, "reactionText": null }))],
            "observations": [with(blood_pressure(), json!({ "interpretationCode": null, "unit": null }))]
        }),
    );
    let sections = &brief(&api).await.unwrap()["sections"];
    let lines = |section: usize| fields(&sections[section]["items"][0]);
    assert_eq!(lines(1), ["source: PATIENT_REPORTED"]);
    assert_eq!(lines(2), ["criticality: HIGH"]);
    assert_eq!(
        lines(4),
        [
            "status: FINAL",
            "value: 138",
            "effectiveAt: 2026-08-01T10:00:00.000Z"
        ]
    );
}

#[tokio::test]
async fn an_observation_shows_what_was_measured_as_it_is_stored() {
    let unmeasured = with(
        blood_pressure(),
        json!({ "valueNumber": null, "unit": null }),
    );
    for (observation, value) in [
        (
            with(blood_pressure(), json!({ "valueNumber": 98.6 })),
            Some("98.6 mmHg"),
        ),
        (
            with(blood_pressure(), json!({ "valueNumber": 120.0 })),
            Some("120 mmHg"),
        ),
        (
            with(blood_pressure(), json!({ "valueNumber": 0 })),
            Some("0 mmHg"),
        ),
        // Whoever reads only the number takes "<20" for 20.
        (
            with(
                blood_pressure(),
                json!({ "valueNumber": 20, "valueText": "<20" }),
            ),
            Some("20 (<20) mmHg"),
        ),
        (
            with(
                blood_pressure(),
                json!({ "valueNumber": 20, "interpretationCode": "<" }),
            ),
            Some("20 (<20) mmHg"),
        ),
        (
            with(
                blood_pressure(),
                json!({ "valueNumber": 20, "valueText": " 20.0" }),
            ),
            Some("20 mmHg"),
        ),
        (
            with(
                blood_pressure(),
                json!({ "valueNumber": 20, "valueText": " " }),
            ),
            Some("20 mmHg"),
        ),
        (
            with(
                blood_pressure(),
                json!({ "valueNumber": 20, "valueText": "20 mmHg" }),
            ),
            Some("20 mmHg"),
        ),
        (
            with(blood_pressure(), json!({ "valueCode": "MOVED" })),
            Some("138 (MOVED) mmHg"),
        ),
        // Written out, because an exponent is easily overlooked.
        (
            with(blood_pressure(), json!({ "valueNumber": 1e-7 })),
            Some("0.0000001 mmHg"),
        ),
        (
            with(unmeasured.clone(), json!({ "valueText": "Clear" })),
            Some("Clear"),
        ),
        (
            with(unmeasured.clone(), json!({ "valueCode": "POS" })),
            Some("POS"),
        ),
        (
            with(
                unmeasured.clone(),
                json!({ "valueCode": "POS", "valueText": "1:40" }),
            ),
            Some("1:40"),
        ),
        (unmeasured, None),
    ] {
        let api = chart(visit(), json!({ "observations": [observation] }));
        let brief = brief(&api).await.unwrap();
        let lines = fields(&brief["sections"][4]["items"][0]);
        let shown = lines.iter().find_map(|line| line.strip_prefix("value: "));
        assert_eq!(shown, value);
    }
}

#[tokio::test]
async fn a_visit_goes_by_its_reason_and_by_its_class_when_it_has_none() {
    for (missing, reason, label, field) in [
        (
            json!({}),
            json!("Annual wellness visit"),
            "Follow-up visit",
            "reasonText",
        ),
        (
            json!({ "reasonText": null }),
            json!("Z00.00"),
            "Z00.01",
            "reasonCode",
        ),
        (
            json!({ "reasonText": null, "reasonCode": null }),
            Value::Null,
            "AMBULATORY",
            "class",
        ),
    ] {
        let past = with(past_visit(), missing.clone());
        let api = chart(with(visit(), missing), json!({ "encounters": [past] }));
        let brief = brief(&api).await.unwrap();
        assert_eq!(brief["encounterReason"], reason);
        let card = &brief["sections"][5]["items"][0];
        assert_eq!(card["label"], label);
        assert_eq!(source(card), format!("Encounter/{OTHER_RECORD}/{field}"));
    }
}

#[tokio::test]
async fn a_part_with_nothing_in_it_says_so() {
    // Somebody is here for the first time, and the visit itself is all there is.
    let nothing = json!({
        "problems": [],
        "medications/statements": [],
        "medications/prescriptions": [],
        "allergies": [],
        "immunisations": [],
        "observations": [],
        "encounters": [visit()]
    });
    let brief = brief(&chart(visit(), nothing)).await.unwrap();
    let empty = |name: &str| {
        json!({
            "section": name,
            "state": "empty",
            "count": 0,
            "reason": format!("No {} recorded.", name.replace('-', " ")),
            "items": []
        })
    };
    let names = [
        "active-problems",
        "current-medications",
        "active-allergies",
        "recent-immunisations",
        "recent-observations",
        "recent-encounters",
    ];
    assert_eq!(brief["sections"], json!(names.map(empty)));
    // An answer that names no record is not shown, so there is one to name.
    let itself = format!("Encounter/{RECORD}/reasonText");
    assert_eq!(source(&brief["encounter"]), itself);
}

#[tokio::test]
async fn a_row_of_another_chart_ends_the_turn_whichever_list_it_is_in() {
    let usual = [
        problem(),
        medicine(),
        prescription(),
        allergy(),
        vaccination(),
        blood_pressure(),
        past_visit(),
    ];
    for ((path, what), row) in LISTS.into_iter().zip(usual) {
        let other = with(row.clone(), json!({ "patientId": OTHER_PATIENT }));
        let lists = json!({ path: [row, other] });
        let error = brief(&chart(visit(), lists)).await.unwrap_err();
        assert!(error.ends_turn(), "{path}");
        assert_eq!(error.code(), "AGENT_COMPARTMENT_VIOLATION");
        assert_eq!(
            error.to_string(),
            format!(
                "encounters.prepareBrief read {what} outside the encounter's chart. The turn was \
                 aborted."
            )
        );
    }
}

#[tokio::test]
async fn a_list_that_looks_different_is_refused() {
    for (path, what) in LISTS {
        let lists = json!({ path: [{ "id": "row-1", "patientId": PATIENT }] });
        let error = brief(&chart(visit(), lists)).await.unwrap_err();
        assert_eq!(error.code(), "AGENT_TOOL_OUTPUT_INVALID");
        assert_eq!(
            error.to_string(),
            format!(
                "encounters.prepareBrief read {what} the API described differently than expected."
            )
        );
    }
    let classless = without(visit(), &["class"]);
    let error = brief(&chart(classless, json!({}))).await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "encounters.prepareBrief read an encounter the API described differently than expected."
    );
}

#[tokio::test]
async fn a_brief_is_never_missing_a_part_without_saying_so() {
    for (path, _) in LISTS {
        let answers = answers(visit(), json!({}));
        let api = RecordedApi::new(move |request| {
            if request.path == format!("/bff/v0/{path}") {
                return Err(refusal(request, 403));
            }
            Ok(answers(request))
        });
        let brief = brief(&api).await;
        assert!(
            matches!(brief, Err(Error::Refused { status: 403, .. })),
            "{path}"
        );
    }
}

#[tokio::test]
async fn an_encounter_that_changed_in_between_is_not_described() {
    let changes_after = |count: usize| {
        let reads = AtomicUsize::new(0);
        RecordedApi::new(move |request| {
            if request.path != format!("/bff/v0/encounters/{RECORD}") {
                return Ok(json!({ "data": [], "page": { "total": 0 } }));
            }
            let read = reads.fetch_add(1, Ordering::Relaxed);
            let version = if read < count { "08:00:00" } else { "08:00:01" };
            let version = format!("2026-09-12T{version}.000Z");
            Ok(with(visit(), json!({ "updatedAt": version })))
        })
    };
    let api = changes_after(1);
    let error = brief(&api).await.unwrap_err();
    assert_eq!(error.code(), "AGENT_TOOL_FAILED");
    assert!(!error.ends_turn());
    assert_eq!(
        error.to_string(),
        "The encounter changed while it was being read. Ask again for its current state."
    );
    assert_eq!(api.calls().len(), 9);

    let brief = brief(&changes_after(2)).await.unwrap();
    assert_eq!(brief["sourceVersion"], "2026-09-12T08:00:00.000Z");
}

#[tokio::test]
async fn an_encounter_is_only_shown_while_its_chart_is_open() {
    let elsewhere = with(visit(), json!({ "patientId": OTHER_PATIENT }));
    let nothing = json!({
        "problems": [],
        "medications/statements": [],
        "medications/prescriptions": [],
        "allergies": [],
        "immunisations": [],
        "observations": [],
        "encounters": []
    });
    // With rows of the open chart in the lists, and with none.
    for lists in [json!({}), nothing] {
        let error = brief(&chart(elsewhere.clone(), lists)).await.unwrap_err();
        assert!(error.ends_turn());
        assert_eq!(error.code(), "AGENT_COMPARTMENT_VIOLATION");
    }

    let api = chart(visit(), json!({}));
    let sent = json!({ "encounterId": RECORD });
    let tool = tools::encounters_prepare_brief();
    let error = run(&tool, testing::principal(), &api, sent)
        .await
        .unwrap_err();
    assert!(error.ends_turn());
    assert_eq!(asked(&api), [""; 0]);
}

#[tokio::test]
async fn an_identifier_means_the_same_in_capitals() {
    let api = chart(visit(), json!({}));
    let sent = json!({ "encounterId": RECORD.to_uppercase() });
    let brief = run(&tools::encounters_prepare_brief(), clinician(), &api, sent).await;
    assert_eq!(asked(&api)[0], format!("GET /bff/v0/encounters/{RECORD}"));
    assert_eq!(brief.unwrap()["sections"][5]["count"], 1);
}
