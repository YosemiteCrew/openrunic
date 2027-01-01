//! What came back about a patient: the reports with their results and studies, and the numbers that samples
//! and studies are known by elsewhere.

use openrunic_api_core::testing::Demo;
use openrunic_database::{
    Filter,
    tables::{
        orders::{DiagnosticReport, ImagingStudy, ResultObservation, Specimen},
        registration::Patient,
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    practice::practice,
    support::{copy, demo, found, get, ids, newcomer, sites, trail_since},
};

/// A report of the demo practice with its first result, to make others from.
async fn known(demo: &Demo) -> (DiagnosticReport, ResultObservation) {
    let report: DiagnosticReport = demo.rows(&Filter::default()).await.unwrap().remove(0);
    let theirs = Filter::default().is("diagnosticReportId", report.id);
    let result = demo.rows(&theirs).await.unwrap().remove(0);
    (report, result)
}

/// What a report says is in it, by the name of the field.
fn named(report: &Value, field: &str) -> Vec<String> {
    let references = report[field].as_array().into_iter().flatten();
    references
        .map(|one| one["reference"].as_str().unwrap().to_owned())
        .collect()
}

/// A panel with one result too few looks like a smaller panel.
#[tokio::test]
async fn a_report_names_all_of_its_results_in_their_order() {
    let demo = demo().await;
    let (report, result) = known(&demo).await;
    let long = copy(&demo, &report, json!({})).await;
    let mut expected = Vec::new();
    // More of them than one page of anything holds, and not in their order.
    for sequence in (1..=60).rev() {
        let changes = json!({ "diagnosticReportId": long.id, "sequence": sequence });
        let result = copy(&demo, &result, changes).await;
        expected.insert(0, format!("Observation/{}", result.id));
    }
    let person = demo.signed_in_as("clinician");
    let read = get(&person, &format!("/fhir/DiagnosticReport/{}", long.id)).await;
    assert_eq!(named(&read, "result"), expected);
    let list = format!(
        "/fhir/DiagnosticReport?_count=100&patient={}",
        report.patient_id
    );
    let page = found(&get(&person, &list).await);
    let on_page = |id: Uuid| {
        let mut page = page.iter();
        page.find(|report| report["id"] == id.to_string()).unwrap()
    };
    assert_eq!(on_page(long.id), &read);
    let theirs = Filter::default().is("diagnosticReportId", report.id);
    let theirs: Vec<ResultObservation> = demo.rows(&theirs).await.unwrap();
    let results = named(on_page(report.id), "result");
    assert_eq!(results.len(), theirs.len());
    for result in theirs {
        assert!(results.contains(&format!("Observation/{}", result.id)));
    }
}

/// A patient reads only the values that somebody stands by. A report that is critical with nothing critical in it would tell
/// them that there is one more.
#[tokio::test]
async fn a_report_is_as_far_from_normal_as_what_its_reader_sees_in_it() {
    let demo = demo().await;
    let (report, result) = known(&demo).await;
    let me = demo.principal("patient-portal").own_chart.unwrap();
    let normal = json!({ "patientId": me, "encounterId": null, "status": "FINAL", "abnormalFlag": "NORMAL" });
    let report = copy(&demo, &report, normal).await;
    for (sequence, status, flag) in [
        (1, "FINAL", "ABNORMAL"),
        (2, "PRELIMINARY", "CRITICAL"),
        (3, "ENTERED_IN_ERROR", "CRITICAL"),
    ] {
        let value = json!({
            "diagnosticReportId": report.id,
            "patientId": me,
            "sequence": sequence,
            "status": status,
            "abnormalFlag": flag,
        });
        copy(&demo, &result, value).await;
    }
    let address = format!("/fhir/DiagnosticReport/{}", report.id);
    for (reader, results, flag) in [
        ("clinician", 3, "CRITICAL"),
        ("patient-portal", 1, "ABNORMAL"),
    ] {
        let read = get(&demo.signed_in_as(reader), &address).await;
        assert_eq!(named(&read, "result").len(), results, "{reader}");
        assert_eq!(read["extension"][0]["valueCode"], flag, "{reader}");
    }
}

/// Everybody who may read a report could read the note in its text. It has a place of its own now, and that is for the same
/// people.
#[tokio::test]
async fn whoever_reads_a_report_reads_what_was_written_when_it_was_signed() {
    let demo = demo().await;
    let (report, _) = known(&demo).await;
    let me = demo.principal("patient-portal").own_chart.unwrap();
    let noted = json!({ "url": "https://openrunic.org/fhir/StructureDefinition/review-note",
        "valueString": "Tell them by phone." });
    let signed = |status: &str| {
        json!({
            "patientId": me,
            "encounterId": null,
            "status": status,
            "narrative": "Nothing out of the ordinary.",
            "reviewedAt": "2026-08-15T09:30:00.000Z",
            "reviewNote": "Tell them by phone.",
        })
    };
    let final_one = copy(&demo, &report, signed("FINAL")).await;
    let preliminary = copy(&demo, &report, signed("PRELIMINARY")).await.id;
    // Up to 0.6 the note was at the end of the text, and it still is.
    let before = json!({
        "narrative": "Nothing out of the ordinary.\n\nNote for the record: Tell them by phone.",
        "reviewNote": null,
    });
    let before = copy(&demo, &final_one, before).await.id;
    for (reader, of_a_preliminary_one) in [("clinician", 200), ("patient-portal", 404)] {
        let person = demo.signed_in_as(reader);
        let address = |report: Uuid| format!("/fhir/DiagnosticReport/{report}");
        let read = get(&person, &address(final_one.id)).await;
        assert_eq!(
            read["conclusion"], "Nothing out of the ordinary.",
            "{reader}"
        );
        assert!(
            read["extension"].as_array().unwrap().contains(&noted),
            "{reader}"
        );

        let read = get(&person, &address(before)).await;
        let text = "Nothing out of the ordinary.\n\nNote for the record: Tell them by phone.";
        assert_eq!(read["conclusion"], text, "{reader}");
        assert!(!read.to_string().contains("review-note"), "{reader}");

        let answer = person.get(&address(preliminary)).await;
        assert_eq!(answer.status, of_a_preliminary_one, "{reader}");
    }
}

/// A study says itself which report it is about, and an old one can name the report of another patient.
#[tokio::test]
async fn a_report_names_the_studies_it_is_about_and_none_of_somebody_else() {
    let demo = practice().await;
    let [here, _] = sites(&demo).await;
    let (report, _) = known(&demo).await;
    let nobodys = newcomer(&demo, here).await;
    let film = async |patient: Uuid, of: Option<Uuid>, uid: &str| {
        let row = json!({
            "patientId": patient,
            "diagnosticReportId": of,
            "studyInstanceUid": uid,
            "modalities": ["CT"],
            "status": "AVAILABLE",
            "startedAt": "2026-08-10T10:00:00.000Z",
        });
        demo.insert::<ImagingStudy>(&row).await.unwrap().id
    };
    let others = Filter::default().is_none_of("id", [report.patient_id]);
    let another: Patient = demo.rows(&others).await.unwrap().remove(0);
    let beside = copy(&demo, &report, json!({ "patientId": another.id })).await;
    let theirs = film(report.patient_id, Some(report.id), "2.25.11").await;
    let of_another = film(another.id, Some(beside.id), "2.25.12").await;
    film(report.patient_id, None, "2.25.13").await;
    film(nobodys.id, Some(report.id), "2.25.14").await;
    film(another.id, Some(report.id), "2.25.15").await;

    let person = demo.signed_in_as("clinician");
    let before = demo.trail().await.unwrap().len();
    let read = get(&person, &format!("/fhir/DiagnosticReport/{}", report.id)).await;
    let expected = [format!("ImagingStudy/{theirs}")];
    assert_eq!(named(&read, "imagingStudy"), expected);
    // Whoever looks up later who has seen a study must not find somebody who saw another one.
    let mut written = trail_since(&demo, before).await.into_iter();
    let entry = written.find(|entry| entry.action == "phi.read").unwrap();
    let shown = entry.metadata.unwrap();
    let shown = shown["targets"].as_array().unwrap().iter();
    let studies: Vec<_> = shown.filter(|row| row["type"] == "ImagingStudy").collect();
    let expected = json!({ "type": "ImagingStudy", "id": theirs, "patientId": report.patient_id });
    assert_eq!(studies, [&expected]);
    // Neither does a page come to nothing because of it.
    let page = found(&get(&person, "/fhir/DiagnosticReport?_count=100").await);
    assert!(page.len() > 2 && page.contains(&read), "{page:#?}");
    let of_others = page.iter().filter(|other| other["id"] != read["id"]);
    for other in of_others {
        let is_beside = other["id"] == beside.id.to_string();
        let expected = is_beside.then(|| format!("ImagingStudy/{of_another}"));
        assert_eq!(
            named(other, "imagingStudy"),
            Vec::from_iter(expected),
            "{other}"
        );
    }
}

/// The lab can take days. Whoever looks for the results of a day means the day the sample was taken.
#[tokio::test]
async fn a_report_is_found_by_the_day_it_is_about() {
    let demo = demo().await;
    let (report, _) = known(&demo).await;
    let of = async |effective: Option<&str>, issued: &str| {
        let changes = json!({ "effectiveAt": effective, "issuedAt": issued });
        copy(&demo, &report, changes).await.id.to_string()
    };
    let slow = of(Some("2019-03-04T09:00:00Z"), "2019-03-06T09:00:00Z").await;
    let without = of(None, "2019-03-06T10:00:00Z").await;
    let person = demo.signed_in_as("clinician");
    for (date, expected) in [
        ("2019-03-04", vec![&slow]),
        ("2019-03-05", vec![]),
        // Not every report says it. Those are found by the day they were issued.
        ("2019-03-06", vec![&without]),
        ("lt2019-03-05", vec![&slow]),
        // The one that was issued last comes first, as in a search for all of them.
        ("lt2019-03-07", vec![&without, &slow]),
    ] {
        let list = format!(
            "/fhir/DiagnosticReport?patient={}&date={date}",
            report.patient_id
        );
        let page = get(&person, &list).await;
        assert_eq!(ids(&page).iter().collect::<Vec<_>>(), expected, "{date}");
    }
}

/// How often each way to ask for a number finds the one resource that has it.
async fn by_number(demo: &Demo, kind: &str, patient: Uuid, sought: &[&str]) -> Vec<u64> {
    let person = demo.signed_in_as("clinician");
    let mut totals = Vec::new();
    for sought in sought {
        let sought: String = url::form_urlencoded::byte_serialize(sought.as_bytes()).collect();
        let list = format!("/fhir/{kind}?patient={patient}&accession={sought}");
        let total = get(&person, &list).await["total"].as_u64().unwrap();
        totals.push(total);
    }
    totals
}

/// The number is the one the resource shows, with the system it stands there with.
#[tokio::test]
async fn a_sample_is_found_by_the_number_the_lab_gave_it() {
    let demo = demo().await;
    let numbered = Filter::default().is_set("accessionNumber", true);
    let sample: Specimen = demo.rows(&numbered).await.unwrap().remove(0);
    let changes = json!({ "accessionNumber": "Demo-7" });
    let sample = copy(&demo, &sample, changes).await;
    let person = demo.signed_in_as("clinician");
    let read = get(&person, &format!("/fhir/Specimen/{}", sample.id)).await;
    let shown = &read["accessionIdentifier"];
    assert_eq!(shown["value"], "Demo-7");
    let with_system = format!("{}|Demo-7", shown["system"].as_str().unwrap());
    let sought = [
        "Demo-7",
        &with_system,
        "demo-7",
        "Demo",
        "|Demo-7",
        "https://example.org/numbers|Demo-7",
    ];
    let found = by_number(&demo, "Specimen", sample.patient_id, &sought).await;
    assert_eq!(found, [1, 1, 0, 0, 0, 0]);
}

/// Nobody can say who gave out the number of a study, so the resource names no system for it.
#[tokio::test]
async fn a_study_is_found_by_the_number_that_its_order_has_too() {
    let demo = demo().await;
    let (report, _) = known(&demo).await;
    let row = json!({
        "patientId": report.patient_id,
        "studyInstanceUid": "2.25.1",
        "accessionNumber": "Demo-7",
        "modalities": ["CT"],
        "status": "AVAILABLE",
        "startedAt": "2026-08-10T10:00:00.000Z",
    });
    let study: ImagingStudy = demo.insert(&row).await.unwrap();
    let person = demo.signed_in_as("clinician");
    let read = get(&person, &format!("/fhir/ImagingStudy/{}", study.id)).await;
    let identifiers = read["identifier"].as_array().unwrap();
    let shown = identifiers.iter().find(|one| one["value"] == "Demo-7");
    assert_eq!(shown.unwrap().get("system"), None);
    let sought = [
        "Demo-7",
        "|Demo-7",
        "demo-7",
        "https://example.org/numbers|Demo-7",
    ];
    let found = by_number(&demo, "ImagingStudy", report.patient_id, &sought).await;
    assert_eq!(found, [1, 1, 0, 0]);
}
