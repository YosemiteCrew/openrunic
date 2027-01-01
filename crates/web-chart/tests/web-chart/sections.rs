//! The visits, the results and the documents of a patient.

use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::clinical::{ClinicalNote, Encounter};
use openrunic_database::tables::orders::{DiagnosticReport, ResultObservation};
use openrunic_database::tables::registration::Document;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Practice, at, practice, region, with};

pub async fn report(practice: &Practice, patient: Uuid, name: &str, different: Value) -> Uuid {
    let row = json!({
        "patientId": patient,
        "status": "FINAL",
        "category": "LAB",
        "code": "58410-2",
        "codeSystem": "http://loinc.org",
        "display": name,
        "effectiveAt": "2026-08-01T09:00:00.000Z",
        "issuedAt": "2026-08-02T09:00:00.000Z",
    });
    practice
        .demo
        .insert::<DiagnosticReport>(&with(row, different))
        .await
        .unwrap()
        .id
}

async fn analyte(practice: &Practice, patient: Uuid, report: Uuid, name: &str, different: Value) {
    let row = json!({
        "patientId": patient,
        "diagnosticReportId": report,
        "status": "FINAL",
        "sequence": 1,
        "loincCode": "718-7",
        "code": "718-7",
        "codeSystem": "http://loinc.org",
        "display": name,
        "effectiveAt": "2026-08-01T09:00:00.000Z",
    });
    practice
        .demo
        .insert::<ResultObservation>(&with(row, different))
        .await
        .unwrap();
}

pub async fn document(practice: &Practice, patient: Uuid, title: &str, different: Value) {
    let row = json!({
        "patientId": patient,
        "category": "11502-2",
        "title": title,
        "storageKey": format!("tenants/runic-demo-practice/documents/{title}.pdf"),
        "contentType": "application/pdf",
        "sha256": "0".repeat(64),
        "byteSize": 1000,
        "source": "SCAN",
        "status": "FILED",
        "receivedAt": "2026-06-01T09:00:00.000Z",
    });
    practice
        .demo
        .insert::<Document>(&with(row, different))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_visit_says_how_far_its_note_is_and_leads_to_it() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let mut notes = Vec::new();
    for (day, state) in [
        ("01", Some("DRAFT")),
        ("02", Some("UNSIGNED")),
        ("03", Some("SIGNED")),
        ("04", None),
    ] {
        let started = format!("2026-08-{day}T09:00:00.000Z");
        notes.push(practice.visit(patient, &started, state).await.1);
    }
    let visitor = practice.clinician(&at(patient, "?tab=visits")).await;
    let table = visitor.find(Role::Table.named("Visits, most recent first"));
    let rows = table.rows();
    let notes_of: Vec<_> = rows
        .iter()
        .map(|row| (row[0].as_str(), row[4].as_str(), row[5].as_str()))
        .collect();
    assert_eq!(
        notes_of,
        [
            ("4 Aug 2026", "No note", "Nothing to open"),
            ("3 Aug 2026", "Signed", "Open note"),
            ("2 Aug 2026", "Unsigned", "Open note"),
            ("1 Aug 2026", "Draft", "Open note"),
        ]
    );
    assert_eq!(
        rows[0][1..4],
        ["Office visit", "Adaeze Okafor", "Cough for a week"]
    );
    let link = visitor.find(Role::Link.named("Open note from 2 Aug 2026"));
    assert_eq!(
        link.attribute("href"),
        Some(format!("/encounters/{}", notes[1].unwrap()).as_str())
    );
}

#[tokio::test]
async fn a_note_is_signed_once_everybody_has_who_has_to() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    // One waits for a second signature, one was added to after it was signed, and one was drafted for its author.
    let cosigned =
        json!({ "cosignerId": practice.provider, "signedAt": "2026-08-03T10:00:00.000Z" });
    let states = [
        ("03", "SIGNED", cosigned),
        ("02", "AMENDED", json!({})),
        ("01", "AI_DRAFT_REVIEW", json!({})),
    ];
    for (day, state, different) in states {
        let started = format!("2026-08-{day}T09:00:00.000Z");
        let (visit, _) = practice.visit(patient, &started, None).await;
        let note = json!({
            "patientId": patient,
            "encounterId": visit,
            "authorId": practice.provider,
            "title": "Office visit note",
            "blocks": [],
            "state": state,
        });
        practice
            .demo
            .insert::<ClinicalNote>(&with(note, different))
            .await
            .unwrap();
    }
    let visitor = practice.clinician(&at(patient, "?tab=visits")).await;
    let rows = visitor
        .find(Role::Table.named("Visits, most recent first"))
        .rows();
    let notes: Vec<_> = rows.iter().map(|row| row[4].as_str()).collect();
    assert_eq!(notes, ["Cosign pending", "Signed", "Draft"]);
}

/// The list has the visits of the sites that somebody works at. The notes of the others are in the chart as well, and whoever
/// reads "No visits recorded" does not look for them.
#[tokio::test]
async fn a_visit_somewhere_else_is_not_told_as_if_there_were_none() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let tabs = |visitor: &Visitor| {
        (
            region(visitor, "Appointments"),
            visitor.find(Role::TabPanel).text(),
        )
    };
    let one = "There is a note of 1 more visit, at a site you do not work at.";
    let two = "There are notes of 2 more visits, at sites you do not work at.";

    let mut visitor = practice.clinician(&at(patient, "?tab=visits")).await;
    let (rail, visits) = tabs(&visitor);
    assert!(!rail.contains("do not work"), "{rail}");
    assert!(visits.contains("No visits recorded"), "{visits}");

    // Two notes about one visit are one visit.
    let today = "2026-08-12T08:00:00.000Z";
    let elsewhere = practice.visit_elsewhere(patient, today).await;
    practice.note(patient, elsewhere, "SIGNED", today).await;
    visitor.reload().await;
    let (rail, visits) = tabs(&visitor);
    assert!(rail.contains(one), "{rail}");
    assert!(
        visits.contains(one) && !visits.contains("No visits recorded"),
        "{visits}"
    );
    visitor.finds_no(Role::Table);
    visitor.open(&at(patient, "")).await;
    let (_, summary) = tabs(&visitor);
    assert!(
        summary.contains("No visit today at the sites you work at."),
        "{summary}"
    );
    assert!(!summary.contains("No history yet"), "{summary}");
    // It stands there below today, and in place of the last visits.
    assert_eq!(summary.matches(one).count(), 2, "{summary}");
    assert!(!summary.contains("No visits recorded"), "{summary}");

    // One that is in the list has a note as well, and is not one more.
    practice
        .visit(patient, "2026-07-30T09:00:00.000Z", Some("SIGNED"))
        .await;
    practice
        .visit_elsewhere(patient, "2026-06-30T09:00:00.000Z")
        .await;
    visitor.open(&at(patient, "?tab=visits")).await;
    let (rail, visits) = tabs(&visitor);
    assert!(
        rail.contains("Last visit 30 Jul 2026") && rail.contains(two),
        "{rail}"
    );
    assert!(visits.contains(two), "{visits}");
    assert_eq!(
        visitor
            .find(Role::Table.named("Visits, most recent first"))
            .rows()
            .len(),
        1
    );
    visitor.open(&at(patient, "")).await;
    let (_, summary) = tabs(&visitor);
    assert!(
        summary.contains("The last recorded one there was 30 Jul 2026."),
        "{summary}"
    );
}

#[tokio::test]
async fn a_visit_without_a_reason_says_that_there_is_none() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let visit = json!({
        "facilityId": practice.facility,
        "patientId": patient,
        "providerId": practice.provider,
        "class": "VIRTUAL",
        "status": "CANCELLED",
        "startedAt": "2026-08-01T09:00:00.000Z",
    });
    practice.demo.insert::<Encounter>(&visit).await.unwrap();
    let visitor = practice.clinician(&at(patient, "?tab=visits")).await;
    let rows = visitor
        .find(Role::Table.named("Visits, most recent first"))
        .rows();
    assert_eq!(rows[0][3], "No reason recorded");
    // It did not take place, so it is not the last visit either.
    assert_eq!(rows[0][1], "Virtual visitCancelled");
    visitor.sees("Last visit Not recorded");
}

#[tokio::test]
async fn a_result_never_claims_to_be_normal_when_nobody_knows_the_limits() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let blood = report(&practice, patient, "Blood count", json!({})).await;
    let low = json!({ "valueNumber": 11.2, "unit": "g/dL", "referenceLow": 12, "referenceHigh": 15.5, "abnormalFlag": "ABNORMAL" });
    analyte(&practice, patient, blood, "Haemoglobin", low).await;
    let unknown = json!({ "sequence": 2, "valueNumber": 4.1, "unit": "mmol/L", "loincCode": null });
    analyte(&practice, patient, blood, "Potassium", unknown).await;
    let normal = json!({ "sequence": 3, "valueNumber": 5, "referenceLow": 4, "referenceHigh": 6 });
    analyte(&practice, patient, blood, "Leucocytes", normal).await;
    let words = json!({ "sequence": 4, "valueText": "Negative" });
    analyte(&practice, patient, blood, "Strep A", words).await;
    let beyond = json!({ "sequence": 5, "valueNumber": 500, "valueText": ">500", "unit": "mg/dL" });
    analyte(&practice, patient, blood, "Glucose", beyond).await;
    let marked = json!({ "sequence": 6, "valueText": "Growth", "referenceRangeText": "No growth", "interpretationCode": "A" });
    analyte(&practice, patient, blood, "Throat swab", marked).await;
    let within = json!({ "sequence": 7, "valueNumber": 142, "unit": "mmol/L", "referenceLow": 135, "referenceHigh": 145, "interpretationCode": "H" });
    analyte(&practice, patient, blood, "Sodium", within).await;
    let below = json!({ "sequence": 8, "valueText": "<5", "unit": "ng/L", "referenceHigh": 14 });
    analyte(&practice, patient, blood, "Troponin T", below).await;
    let fasting = json!({ "sequence": 9, "valueNumber": 5.2, "unit": "mmol/L", "referenceRangeText": "Fasting below 5.6", "effectiveAt": "2026-07-31T07:00:00.000Z" });
    analyte(&practice, patient, blood, "Fasting glucose", fasting).await;
    let visitor = practice.clinician(&at(patient, "?tab=results")).await;
    let rows = visitor
        .find(Role::Table.named("Results, most recent first"))
        .rows();
    let of = |name: &str| rows.iter().find(|row| row[0].starts_with(name)).unwrap();
    assert_eq!(
        of("Haemoglobin")[1..],
        [
            "718-7",
            "11.2 g/dL",
            "12 to 15.5 g/dL",
            "Below range",
            "1 Aug 2026",
            "Awaiting review"
        ]
    );
    assert_eq!(
        of("Potassium")[1..5],
        [
            "Not recorded",
            "4.1 mmol/L",
            "Not recorded",
            "No range recorded"
        ]
    );
    // The number is known, and what it counts is not.
    assert_eq!(of("Leucocytes")[2], "5 (unit not recorded)");
    assert_eq!(of("Strep A")[2], "Negative");
    assert_eq!(of("Strep A")[4], "No range recorded");
    // The laboratory says it with a code, and has sent no flag. A word is neither above nor below anything.
    assert_eq!(
        of("Throat swab")[2..5],
        ["Growth", "No growth", "Flagged by the laboratory"]
    );
    // It knows more than the two limits. That the value is out of them would contradict what stands beside it.
    assert_eq!(of("Sodium")[4], "In rangeFlagged by the laboratory");
    // Nobody has compared the two, and there is something to compare it with.
    assert_eq!(
        of("Troponin T")[2..5],
        ["<5 ng/L", "Up to 14 ng/L", "Not known to be in range"]
    );
    assert_eq!(
        of("Fasting glucose")[2..6],
        [
            "5.2 mmol/L",
            "Fasting below 5.6",
            "Not known to be in range",
            // It was taken on the day before the others.
            "31 Jul 2026"
        ]
    );
    // The machine measures no further than that. It is not the value.
    assert_eq!(of("Glucose")[2], "500 (>500) mg/dL");
}

/// A machine that counts no further than 500 writes ">500", and 500 beside it. The number alone would be a normal value.
#[tokio::test]
async fn a_result_beyond_what_can_be_measured_is_called_what_its_words_say() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let blood = report(&practice, patient, "Blood count", json!({})).await;
    let cases = [
        (
            "Exact",
            json!({ "valueText": "500", "referenceHigh": 500 }),
            "In range",
        ),
        (
            "Beyond",
            json!({ "valueText": ">500", "referenceHigh": 500 }),
            "Above range",
        ),
        (
            "Open",
            json!({ "valueText": ">500", "referenceHigh": 600 }),
            "Not known to be in range",
        ),
        (
            "Less",
            json!({ "valueText": "<500", "referenceHigh": 600 }),
            "In range",
        ),
        (
            "Spoilt",
            json!({ "valueText": "haemolysed", "referenceHigh": 600 }),
            "Not known to be in range",
        ),
        // What the laboratory says itself counts, also where nobody else can compare anything.
        (
            "Normal",
            json!({ "valueText": ">500", "referenceHigh": 600, "interpretationCode": "N" }),
            "In range",
        ),
        (
            "Marked",
            json!({ "valueText": ">500", "referenceHigh": 600, "abnormalFlag": "ABNORMAL" }),
            "Flagged by the laboratory",
        ),
        (
            "Urgent",
            json!({ "valueText": ">500", "referenceHigh": 600, "abnormalFlag": "CRITICAL" }),
            "Critical value",
        ),
        (
            "Unlimited",
            json!({ "interpretationCode": "N" }),
            "In range",
        ),
        // Its code alone can say that the scale ends there, or that the test has failed.
        (
            "Coded",
            json!({ "referenceHigh": 500, "interpretationCode": ">" }),
            "Above range",
        ),
        (
            "Unknown",
            json!({ "referenceHigh": 600, "interpretationCode": ">" }),
            "Not known to be in range",
        ),
        (
            "Failed",
            json!({ "referenceHigh": 600, "interpretationCode": "QCF" }),
            "Not known to be in range",
        ),
        // What is normal from zero on can still be below it, unless somebody says otherwise.
        (
            "Gap",
            json!({ "valueText": "<500", "referenceLow": 0, "referenceHigh": 600 }),
            "Not known to be in range",
        ),
        (
            "Judged",
            json!({
                "valueText": "<500", "referenceLow": 0, "referenceHigh": 600, "interpretationCode": "N",
            }),
            "In range",
        ),
    ];
    for (place, (name, said, _)) in (1..).zip(&cases) {
        let value = json!({ "sequence": place, "valueNumber": 500, "unit": "mg/dL" });
        analyte(&practice, patient, blood, name, with(value, said.clone())).await;
    }
    let visitor = practice.clinician(&at(patient, "?tab=results")).await;
    let rows = visitor
        .find(Role::Table.named("Results, most recent first"))
        .rows();
    let of = |name: &str| rows.iter().find(|row| row[0].starts_with(name)).unwrap();
    for (name, _, state) in cases {
        assert_eq!(of(name)[4], state, "{name}");
    }
    // Whoever reads 500 has to see that it was more.
    assert_eq!(of("Coded")[2], "500 (>500) mg/dL");
}

#[tokio::test]
async fn a_report_without_values_has_a_row_and_one_that_does_not_count_says_so() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let image =
        json!({ "category": "IMAGING", "narrative": "No acute finding.", "status": "PRELIMINARY" });
    report(&practice, patient, "Chest X-ray", image).await;
    let reviewed = json!({ "status": "ENTERED_IN_ERROR", "effectiveAt": null, "reviewedAt": "2026-08-03T09:00:00.000Z" });
    report(&practice, patient, "Urine culture", reviewed.clone()).await;
    let noted = json!({ "narrative": "Healed.", "reviewNote": "Seen again in May." });
    report(&practice, patient, "Wrist X-ray", with(reviewed, noted)).await;
    let visitor = practice.clinician(&at(patient, "?tab=results")).await;
    visitor.find(Role::Tab.named("Results3"));
    let rows = visitor
        .find(Role::Table.named("Results, most recent first"))
        .rows();
    let of = |name: &str| rows.iter().find(|row| row[0].starts_with(name)).unwrap();
    // What somebody here has written is not read as the words of the laboratory.
    let noted = "Healed.Note for the record: Seen again in May.";
    assert_eq!(of("Wrist X-ray")[2], noted);
    assert!(of("Chest X-ray")[0].contains("Preliminary"), "{rows:?}");
    assert_eq!(
        (of("Chest X-ray")[2].as_str(), of("Chest X-ray")[5].as_str()),
        ("No acute finding.", "1 Aug 2026")
    );
    assert!(
        of("Urine culture")[0].contains("Entered in error"),
        "{rows:?}"
    );
    assert_eq!(
        (
            of("Urine culture")[2].as_str(),
            of("Urine culture")[6].as_str()
        ),
        ("No value", "Signed off")
    );
    // When it was taken is not known, and the day on which it came is not told as if it were that.
    assert_eq!(of("Urine culture")[5], "Not recorded");
}

#[tokio::test]
async fn a_report_whose_values_did_not_come_is_not_a_report_without_values() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    let blood = report(&practice, patient, "Blood count", json!({})).await;
    analyte(
        &practice,
        patient,
        blood,
        "Haemoglobin",
        json!({ "valueNumber": 11.2, "unit": "g/dL" }),
    )
    .await;
    practice
        .api
        .is_silent("GET", &openrunic_api_orders::path::analytes(blood));
    let visitor = practice.clinician(&at(patient, "?tab=results")).await;
    visitor.does_not_see("No value");
    visitor
        .find(Role::TabPanel)
        .says("the results of this patient did not load");
}

#[tokio::test]
async fn a_document_says_in_words_that_it_has_run_out_or_soon_will() {
    let practice = practice().await;
    let patient = practice.newcomer(json!({})).await;
    for (title, different) in [
        (
            "Consent",
            json!({ "category": "59284-0", "expiresAt": "2026-05-31T00:00:00.000Z", "source": "PORTAL" }),
        ),
        (
            "Referral",
            json!({ "expiresAt": "2026-10-11T00:00:00.000Z", "source": "FAX" }),
        ),
        ("Plan", json!({ "expiresAt": "2026-10-12T00:00:00.000Z" })),
        (
            "Report",
            json!({ "receivedAt": "2026-07-01T09:00:00.000Z" }),
        ),
        (
            "Mistake",
            json!({ "status": "ENTERED_IN_ERROR", "category": "ZZZ-1", "receivedAt": "2025-07-01T09:00:00.000Z" }),
        ),
    ] {
        document(&practice, patient, title, different).await;
    }
    let visitor = practice.clinician(&at(patient, "?tab=documents")).await;
    let rows = visitor
        .find(Role::Table.named("Documents, most recent first"))
        .rows();
    let of = |name: &str| rows.iter().find(|row| row[0].starts_with(name)).unwrap();
    assert_eq!(rows[0][0], "Report");
    assert_eq!(
        of("Consent")[1..],
        [
            "Consent",
            "1 Jun 2026",
            "Portal upload",
            "Expired 31 May 2026"
        ]
    );
    // Sixty days are left, and from tomorrow on there will be fewer.
    assert_eq!(of("Referral")[3..], ["Inbound fax", "Expires 11 Oct 2026"]);
    assert_eq!(of("Plan")[3..], ["Scan", "12 Oct 2026"]);
    assert_eq!(of("Report")[4], "No expiry");
    assert!(of("Mistake")[0].contains("Entered in error"), "{rows:?}");
    assert_eq!(of("Mistake")[1], "ZZZ-1");
}
