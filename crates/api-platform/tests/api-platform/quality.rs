//! The quality measures: who is counted, who is not, and when there is no rate at all.

use std::{pin::pin, sync::Arc, time::Duration};

use openrunic_api_core::{
    Caller, Json, Method, Permission, Principal, Problem, Route, Shared, needs,
    testing::{Demo, Person},
};
use openrunic_api_platform::{
    path,
    quality::{MeasureAnswer, MeasuresAnswer, MostPatients, ReportAnswer},
    routes,
};
use openrunic_database::{
    Filter,
    tables::{
        clinical::{Condition, Observation, Procedure},
        orders::{DiagnosticReport, ResultObservation},
        records::{TerminologyCode, ValueSet},
        registration::Patient,
        scheduling::Appointment,
    },
};
use openrunic_fhir::system::{APPOINTMENT_TYPE, LOINC};
use openrunic_quality::value_sets::{
    DIABETES, DIASTOLIC_BLOOD_PRESSURE, END_STAGE_RENAL_DISEASE, HBA1C_LABORATORY_TEST,
    HOSPICE_CARE, HYPERTENSION, OUTPATIENT_ENCOUNTER, PALLIATIVE_CARE, PREGNANCY,
    SYSTOLIC_BLOOD_PRESSURE,
};
use serde_json::{Value, json};
use tokio::{sync::Notify, time::timeout};
use uuid::Uuid;

use crate::support::{entries, practice, refused, sites, told};

/// A code system that nobody publishes.
const SYSTEM: &str = "https://example.invalid/codes";

/// The one code that each value set has here. No row of the demo practice has any of them.
const MEANT: [(&str, &str, &str); 10] = [
    (HYPERTENSION, SYSTEM, "HTN"),
    (DIABETES, SYSTEM, "DM"),
    (SYSTOLIC_BLOOD_PRESSURE, SYSTEM, "SBP"),
    (DIASTOLIC_BLOOD_PRESSURE, SYSTEM, "DBP"),
    (HBA1C_LABORATORY_TEST, LOINC, "EXAMPLE-A1C"),
    (OUTPATIENT_ENCOUNTER, APPOINTMENT_TYPE, "EXAMPLE-VISIT"),
    (PREGNANCY, SYSTEM, "PREG"),
    (END_STAGE_RENAL_DISEASE, SYSTEM, "ESRD"),
    (HOSPICE_CARE, SYSTEM, "HOSP"),
    (PALLIATIVE_CARE, SYSTEM, "PALL"),
];

const YEAR: &str = "periodStart=2026-01-01T00:00:00.000Z&periodEnd=2027-01-01T00:00:00.000Z";

/// A practice that has loaded what both measures read.
struct Measured {
    demo: Demo,
    site: Uuid,
    provider: Uuid,
}

impl Measured {
    async fn new() -> Self {
        Self::where_one_means("", json!({})).await
    }

    /// The same practice, in which one of the value sets has these rules instead.
    async fn where_one_means(set: &str, rules: Value) -> Self {
        let demo = practice().await;
        for (url, system, code) in MEANT {
            load(&demo, system, code, json!({})).await;
            let rule = json!({ "system": system, "codes": [code] });
            let rules = if url == set {
                rules.clone()
            } else {
                json!({ "include": [rule] })
            };
            define(&demo, url, with(json!({ "url": url }), rules)).await;
        }
        let [site, _] = sites(&demo).await;
        let provider = demo.signed_in_as("clinician").user;
        Self {
            demo,
            site,
            provider,
        }
    }

    /// Somebody of 56 whom no measure is about yet.
    async fn patient(&self) -> Uuid {
        let new = json!({
            "mrn": Uuid::new_v4(),
            "givenName": "Exampla",
            "familyName": "Newcomer",
            "birthDate": "1970-02-03",
        });
        self.demo.insert::<Patient>(&new).await.unwrap().id
    }

    async fn visit(&self, patient: Uuid, different: Value) {
        let new = json!({
            "patientId": patient,
            "facilityId": self.site,
            "providerId": self.provider,
            "typeCode": "EXAMPLE-VISIT",
            "typeDisplay": "Office visit",
            "start": "2026-03-01T09:00:00Z",
            "end": "2026-03-01T09:30:00Z",
            "durationMinutes": 30,
        });
        let new = with(new, different);
        self.demo.insert::<Appointment>(&new).await.unwrap();
    }

    async fn diagnosis(&self, patient: Uuid, different: Value) {
        let new = json!({
            "patientId": patient,
            "code": "HTN",
            "codeSystem": SYSTEM,
            "display": "Raised blood pressure",
            "verificationStatus": "CONFIRMED",
            "onsetDate": "2020-01-01",
            "recordedAt": "2020-01-01T09:00:00Z",
        });
        let new = with(new, different);
        self.demo.insert::<Condition>(&new).await.unwrap();
    }

    async fn reading(&self, patient: Uuid, code: &str, value: u16, different: Value) {
        let new = with(reading(patient, code, value), different);
        self.demo.insert::<Observation>(&new).await.unwrap();
    }

    /// A report of a laboratory with one value in it, which is an HbA1c unless something else is said.
    async fn result(&self, patient: Uuid, value: f64, report: Value, analyte: Value) {
        let new = json!({
            "patientId": patient,
            "code": "EXAMPLE-PANEL",
            "display": "Glycated haemoglobin",
            "issuedAt": "2026-06-02T09:00:00Z",
        });
        let new = with(new, report);
        let report: DiagnosticReport = self.demo.insert(&new).await.unwrap();
        let new = json!({
            "diagnosticReportId": report.id,
            "patientId": patient,
            "sequence": 0,
            "code": "EXAMPLE-A1C",
            "codeSystem": LOINC,
            "display": "HbA1c",
            "valueNumber": value,
            "unit": "%",
            "effectiveAt": "2026-06-01T09:00:00Z",
        });
        let new = with(new, analyte);
        self.demo.insert::<ResultObservation>(&new).await.unwrap();
    }

    async fn procedure(&self, patient: Uuid, code: &str, different: Value) {
        let new = json!({
            "patientId": patient,
            "code": code,
            "codeSystem": SYSTEM,
            "display": code,
            "status": "COMPLETED",
            "performedStart": "2026-04-01T09:00:00Z",
        });
        let new = with(new, different);
        self.demo.insert::<Procedure>(&new).await.unwrap();
    }

    /// Somebody whose blood pressure is raised and was well under control in June.
    async fn under_control(&self) -> Uuid {
        let patient = self.patient().await;
        self.diagnosis(patient, json!({})).await;
        self.visit(patient, json!({})).await;
        self.reading(patient, "SBP", 128, json!({})).await;
        self.reading(patient, "DBP", 78, json!({})).await;
        patient
    }

    fn admin(&self) -> Person<'_> {
        self.demo.signed_in_as("admin")
    }

    async fn report(&self, measure: &str) -> ReportAnswer {
        told(&self.admin().get(&asked(measure)).await, 200)
    }

    /// How many have raised blood pressure, how many of them are excluded, how many are under control, and
    /// how many nothing is known about.
    async fn counted(&self) -> [u32; 4] {
        let report = self.report("CMS165").await;
        [
            report.denominator,
            report.denominator_exclusion,
            report.numerator,
            report.numerator_unknown,
        ]
    }
}

fn asked(measure: &str) -> String {
    format!("{}?{YEAR}", path::measure_report(measure))
}

fn reading(patient: Uuid, code: &str, value: u16) -> Value {
    json!({
        "patientId": patient,
        "status": "FINAL",
        "code": code,
        "codeSystem": SYSTEM,
        "display": code,
        "valueNumber": value,
        "unit": "mm[Hg]",
        "effectiveAt": "2026-06-01T09:00:00Z",
    })
}

fn with(mut row: Value, different: Value) -> Value {
    let different = different.as_object().unwrap().clone();
    row.as_object_mut().unwrap().extend(different);
    row
}

async fn load(demo: &Demo, system: &str, code: &str, different: Value) {
    let new = json!({ "system": system, "code": code, "display": code });
    demo.insert::<TerminologyCode>(&with(new, different))
        .await
        .unwrap();
}

async fn define(demo: &Demo, url: &str, definition: Value) {
    let new = json!({ "url": url, "definition": definition });
    demo.insert::<ValueSet>(&new).await.unwrap();
}

async fn measures(demo: &Demo) -> Vec<MeasureAnswer> {
    let answer = demo.signed_in_as("admin").get(path::MEASURES).await;
    told::<MeasuresAnswer>(&answer, 200).data
}

#[tokio::test]
async fn a_measure_says_what_it_is_waiting_for() {
    let demo = practice().await;
    let fresh = measures(&demo).await;
    let named: Vec<_> = fresh.iter().map(|measure| measure.id.as_str()).collect();
    assert_eq!(named, ["CMS165", "CMS122"]);
    for measure in &fresh {
        assert!(!measure.computable && !measure.missing_value_sets.is_empty());
        assert!(!measure.title.is_empty());
        assert_eq!(measure.version, "2026");
    }
    // More patients with their blood pressure under control are better, more with diabetes out of
    // control are not.
    assert_eq!(
        [fresh[0].higher_is_better, fresh[1].higher_is_better],
        [true, false]
    );
    assert!(
        fresh[0]
            .missing_value_sets
            .contains(&HYPERTENSION.to_owned())
    );
    assert!(!fresh[0].missing_value_sets.contains(&DIABETES.to_owned()));

    // One whose rules cannot be read is as good as none, here and in the report.
    for url in &fresh[0].missing_value_sets {
        let definition = if url == HYPERTENSION {
            json!({ "include": "everything" })
        } else {
            json!({ "url": url, "include": [{ "system": SYSTEM, "codes": ["EXAMPLE"] }] })
        };
        define(&demo, url, definition).await;
    }
    let waiting = measures(&demo).await.remove(0);
    assert_eq!(
        (waiting.computable, waiting.missing_value_sets),
        (false, vec![HYPERTENSION.to_owned()])
    );
    let answer = demo.signed_in_as("admin").get(&asked("CMS165")).await;
    let sentence = "This deployment has not loaded the value sets CMS165 reads";
    assert_eq!(
        refused(&answer, 409),
        [format!("{sentence}: {HYPERTENSION}")]
    );

    let ready = Measured::new().await;
    for measure in measures(&ready.demo).await {
        assert_eq!(
            (measure.computable, measure.missing_value_sets),
            (true, vec![])
        );
    }
}

/// No chart is opened for a report that cannot be made.
#[tokio::test]
async fn there_is_no_rate_from_an_incomplete_list_of_codes() {
    let demo = practice().await;
    let before = entries(&demo).await;
    let answer = demo.signed_in_as("admin").get(&asked("CMS165")).await;
    let missing = measures(&demo).await.remove(0).missing_value_sets;
    let missing = missing.join(", ");
    let sentence = "This deployment has not loaded the value sets CMS165 reads";
    assert_eq!(refused(&answer, 409), [format!("{sentence}: {missing}")]);
    assert_eq!(entries(&demo).await, before);
}

/// What belongs to a family of codes, or to a whole system, is known only from what is loaded. When that is nothing, nobody
/// is found who has any of it.
#[tokio::test]
async fn a_value_set_with_a_rule_that_selects_nothing_is_missing() {
    let listed = json!({ "system": SYSTEM, "codes": ["HOSP"] });
    let family = json!({ "system": SYSTEM, "parentCode": "NOBODY" });
    let unloaded = json!({ "system": SYSTEM, "codes": ["NOT-LOADED"] });
    for rules in [
        json!({ "include": [{ "system": "https://example.invalid/nothing" }] }),
        json!({ "include": [{ "system": SYSTEM, "version": "1999" }] }),
        json!({ "include": [family] }),
        // One rule of two is half of the codes.
        json!({ "include": [listed, family] }),
        // Which family a code belongs to is not in the list.
        json!({ "include": [with(unloaded.clone(), json!({ "parentCode": "NOBODY" }))] }),
        json!({ "include": [unloaded], "exclude": [family] }),
        json!({ "include": [unloaded], "exclude": [{ "system": SYSTEM, "version": "1999" }] }),
    ] {
        let measured = Measured::where_one_means(HOSPICE_CARE, rules.clone()).await;
        for measure in measures(&measured.demo).await {
            assert_eq!(
                (measure.computable, measure.missing_value_sets),
                (false, vec![HOSPICE_CARE.to_owned()]),
                "{rules}"
            );
            let answer = measured.admin().get(&asked(&measure.id)).await;
            let sentence = refused(&answer, 409).remove(0);
            assert!(
                sentence.ends_with(&format!("reads: {HOSPICE_CARE}")),
                "{sentence}"
            );
        }
    }
}

#[tokio::test]
async fn a_patient_with_blood_pressure_under_control_is_counted() {
    let measured = Measured::new().await;
    measured.under_control().await;
    // Somebody whose blood pressure is not raised was there as well, and is not counted.
    let well = measured.patient().await;
    measured.visit(well, json!({})).await;
    let before = entries(&measured.demo).await;
    let report: Value = told(&measured.admin().get(&asked("CMS165")).await, 200);
    let title = &measures(&measured.demo).await[0].title;
    assert_eq!(
        report,
        json!({
            "measureId": "CMS165",
            "title": title,
            "version": "2026",
            "higherIsBetter": true,
            "periodStart": "2026-01-01T00:00:00.000Z",
            "periodEnd": "2027-01-01T00:00:00.000Z",
            "initialPopulation": 2,
            "denominator": 1,
            "denominatorExclusion": 0,
            "denominatorException": 0,
            "numerator": 1,
            "numeratorUnknown": 0,
            "performanceRate": 1,
        })
    );
    // Whose charts were read for it is written down like any other look into them.
    let shown = measured.demo.trail().await.unwrap().remove(before);
    assert_eq!(shown.action, "phi.read");
    assert!(shown.metadata.unwrap()["patientIds"].is_array());
}

/// Nobody is under control just because nobody has looked.
#[tokio::test]
async fn a_patient_without_a_reading_counts_against_the_practice() {
    let measured = Measured::new().await;
    let patient = measured.patient().await;
    measured.diagnosis(patient, json!({})).await;
    measured.visit(patient, json!({})).await;
    let report = measured.report("CMS165").await;
    assert_eq!((report.numerator, report.numerator_unknown), (0, 1));
    assert_eq!(report.performance_rate, Some(0.0));
    // For the other measure nobody is counted, and there is no share of nobody.
    let report = measured.report("CMS122").await;
    assert_eq!((report.denominator, report.performance_rate), (0, None));
    assert!(!report.higher_is_better);
}

/// A diagnosis that turned out to be wrong, a visit that was called off and a reading of somebody else
/// are in the chart so that everybody can see what happened. They are not what the measure asks about.
#[tokio::test]
async fn what_was_taken_back_does_not_count() {
    let measured = Measured::new().await;
    for status in ["REFUTED", "ENTERED_IN_ERROR"] {
        let patient = measured.patient().await;
        measured
            .diagnosis(patient, json!({ "verificationStatus": status }))
            .await;
        measured.visit(patient, json!({})).await;
    }
    for status in ["CANCELLED", "NOSHOW", "ENTERED_IN_ERROR"] {
        let patient = measured.patient().await;
        measured.diagnosis(patient, json!({})).await;
        measured.visit(patient, json!({ "status": status })).await;
    }
    assert_eq!(measured.counted().await, [0, 0, 0, 0]);
    for status in ["CANCELLED", "ENTERED_IN_ERROR"] {
        let patient = measured.patient().await;
        measured.diagnosis(patient, json!({})).await;
        measured.visit(patient, json!({ "status": "BOOKED" })).await;
        for code in ["SBP", "DBP"] {
            let taken_back = json!({ "status": status });
            measured.reading(patient, code, 100, taken_back).await;
        }
    }
    assert_eq!(measured.counted().await, [2, 0, 0, 2]);
}

/// What is recorded with a number is a part of it: the sign, a remark, the unit, and whether it is final. Only a number
/// that stands by itself shows a pressure that is under control.
#[tokio::test]
async fn a_blood_pressure_counts_with_all_that_is_recorded_with_it() {
    let measured = Measured::new().await;
    // How many more are under control, and of how many more nobody knows it.
    let (under_control, too_high, unknown) = ([1, 0], [0, 0], [0, 1]);
    for (value, different, expected) in [
        (100, json!({ "valueText": "100 mmHg" }), under_control),
        (100, json!({ "status": "AMENDED" }), under_control),
        (100, json!({ "status": "PRELIMINARY" }), unknown),
        (100, json!({ "status": "REGISTERED" }), unknown),
        (100, json!({ "valueText": "<100" }), unknown),
        (100, json!({ "valueText": "<90" }), unknown),
        (100, json!({ "valueText": "the cuff slipped" }), unknown),
        (200, json!({ "valueText": ">200" }), too_high),
        (24, json!({ "unit": "kPa" }), unknown),
        (
            100,
            json!({ "valueNumber": null, "valueText": "refused" }),
            unknown,
        ),
    ] {
        let [counted, _, numerator, nothing_known] = measured.counted().await;
        let patient = measured.patient().await;
        measured.diagnosis(patient, json!({})).await;
        measured.visit(patient, json!({})).await;
        let case = format!("{value} {different}");
        measured.reading(patient, "SBP", value, different).await;
        measured.reading(patient, "DBP", 70, json!({})).await;
        let after = measured.counted().await;
        assert_eq!(after[0] - counted, 1, "{case}");
        let more = [after[2] - numerator, after[3] - nothing_known];
        assert_eq!(more, expected, "{case}");
    }
}

/// Somebody in hospice care is not treated by numbers any more.
#[tokio::test]
async fn hospice_care_takes_a_patient_out_of_the_measure() {
    let measured = Measured::new().await;
    for status in ["PREPARATION", "NOT_DONE", "ENTERED_IN_ERROR"] {
        let patient = measured.under_control().await;
        let never = json!({ "status": status });
        measured.procedure(patient, "HOSP", never).await;
    }
    assert_eq!(measured.counted().await, [3, 0, 3, 0]);
    let patient = measured.under_control().await;
    measured.procedure(patient, "HOSP", json!({})).await;
    let patient = measured.under_control().await;
    let still = json!({ "status": "IN_PROGRESS" });
    measured.procedure(patient, "PALL", still).await;
    let patient = measured.under_control().await;
    let years_ago = json!({ "performedStart": "2025-12-31T23:59:59Z" });
    measured.procedure(patient, "HOSP", years_ago).await;
    assert_eq!(measured.counted().await, [6, 2, 4, 0]);
}

/// It goes on for months. Whoever was in it when the year began is not treated by numbers in that year either.
#[tokio::test]
async fn hospice_care_that_began_before_the_period_and_goes_on_in_it_counts() {
    let measured = Measured::new().await;
    let mut excluded = 0;
    for (number, (care, counts)) in (1..).zip([
        (json!({ "status": "IN_PROGRESS" }), true),
        (json!({ "status": "ON_HOLD" }), true),
        (json!({ "performedEnd": "2026-01-01T00:00:00Z" }), true),
        (json!({ "performedEnd": "2026-03-04T09:00:00Z" }), true),
        (json!({ "performedEnd": "2025-12-31T23:59:59Z" }), false),
        // An end that is known counts more than a state that nobody has changed.
        (
            json!({ "status": "IN_PROGRESS", "performedEnd": "2025-12-01T09:00:00Z" }),
            false,
        ),
        // Nobody has said when it was over, and it is.
        (json!({ "status": "COMPLETED" }), false),
        (
            json!({ "status": "IN_PROGRESS", "performedStart": "2027-01-01T00:00:00Z" }),
            false,
        ),
    ]) {
        let patient = measured.under_control().await;
        let care = with(json!({ "performedStart": "2025-11-01T09:00:00Z" }), care);
        measured.procedure(patient, "HOSP", care.clone()).await;
        excluded += u32::from(counts);
        assert_eq!(measured.counted().await[..2], [number, excluded], "{care}");
    }
}

/// Not the day the row was made: a practice that brought its charts along from somewhere else would
/// otherwise have no patient with a diagnosis from before.
#[tokio::test]
async fn a_diagnosis_without_a_first_day_counts_from_when_it_was_written_down() {
    let measured = Measured::new().await;
    for recorded in ["2020-01-01T09:00:00Z", "2027-01-01T09:00:00Z"] {
        let patient = measured.patient().await;
        let undated = json!({
            "onsetDate": null,
            "recordedAt": recorded,
            "createdAt": "2028-01-01T00:00:00Z",
        });
        measured.diagnosis(patient, undated).await;
        measured.visit(patient, json!({})).await;
    }
    // The other one was written down after the period.
    assert_eq!(measured.counted().await[0], 1);
}

/// The last reading decides, and it is the last one of all and not of the first few hundred.
#[tokio::test]
async fn every_reading_is_looked_at() {
    let measured = Measured::new().await;
    let patient = measured.under_control().await;
    let practice = measured.demo.open().await.unwrap();
    for minute in 0..600 {
        let at = format!("2026-05-01T{:02}:{:02}:00Z", minute / 60, minute % 60);
        let high = with(reading(patient, "SBP", 190), json!({ "effectiveAt": at }));
        practice.insert::<Observation>(&high).await.unwrap();
    }
    practice.commit().await.unwrap();
    assert_eq!(measured.counted().await, [1, 0, 1, 0]);
    let at = json!({ "effectiveAt": "2026-07-01T09:00:00Z" });
    measured.reading(patient, "SBP", 190, at.clone()).await;
    measured.reading(patient, "DBP", 110, at).await;
    assert_eq!(measured.counted().await, [1, 0, 0, 0]);
    // What was read before the period or at its end is about another year.
    for at in ["2025-12-31T23:59:59Z", "2027-01-01T00:00:00Z"] {
        let at = json!({ "effectiveAt": at });
        measured.reading(patient, "SBP", 100, at.clone()).await;
        measured.reading(patient, "DBP", 60, at).await;
    }
    assert_eq!(measured.counted().await, [1, 0, 0, 0]);
}

/// What a laboratory has found stands below its report, and not among the readings of the practice.
#[tokio::test]
async fn what_a_laboratory_has_found_counts_like_a_reading_of_the_practice() {
    let measured = Measured::new().await;
    let nothing = || json!({});
    let own_code = json!({ "code": "GLY", "codeSystem": SYSTEM });
    let with_loinc = with(own_code.clone(), json!({ "loincCode": "EXAMPLE-A1C" }));
    let state = |status: &str| json!({ "status": status });
    let beside = |words: &str| json!({ "valueText": words });
    let coded = |code: &str| json!({ "interpretationCode": code });
    // How many more are out of control, and of how many of those nobody knows it.
    let (under_control, out_of_control, unknown) = ([0, 0], [1, 0], [1, 1]);
    for (value, report, analyte, expected) in [
        (6.4, nothing(), nothing(), under_control),
        (10.2, nothing(), nothing(), out_of_control),
        (6.4, nothing(), with_loinc, under_control),
        (6.4, nothing(), own_code, unknown),
        (6.4, state("CORRECTED"), state("CORRECTED"), under_control),
        (6.4, nothing(), state("AMENDED"), under_control),
        (6.4, state("CANCELLED"), nothing(), unknown),
        (6.4, state("ENTERED_IN_ERROR"), nothing(), unknown),
        (6.4, nothing(), state("CANCELLED"), unknown),
        (6.4, nothing(), state("ENTERED_IN_ERROR"), unknown),
        // What is not final can still become something else.
        (6.4, nothing(), state("PRELIMINARY"), unknown),
        (6.4, nothing(), state("REGISTERED"), unknown),
        // A sign says what the value can have been. The limit is 9, and one that is 9 is not above it.
        (14.0, nothing(), beside(">14"), out_of_control),
        (9.0, nothing(), beside(">9"), out_of_control),
        (9.0, nothing(), beside("≥9"), unknown),
        (8.0, nothing(), beside(">8.0"), unknown),
        (4.0, nothing(), beside("<4.0"), under_control),
        (9.0, nothing(), beside("≤9"), under_control),
        (12.0, nothing(), beside("<=12"), unknown),
        (14.0, nothing(), coded(">"), out_of_control),
        // Nobody knows what was measured when a remark or a failed test takes the number back, or a sign contradicts it.
        (6.4, nothing(), beside("haemolysed"), unknown),
        (6.4, nothing(), json!({ "valueCode": "HEM" }), unknown),
        (6.4, nothing(), coded("QCF"), unknown),
        (6.4, nothing(), beside("<4"), unknown),
        (14.0, nothing(), with(beside("<14"), coded(">")), unknown),
        (46.0, nothing(), json!({ "unit": "mmol/mol" }), unknown),
        (
            6.4,
            nothing(),
            json!({ "effectiveAt": "2025-12-31T23:59:59Z" }),
            unknown,
        ),
    ] {
        let before = measured.report("CMS122").await;
        let patient = measured.patient().await;
        measured.diagnosis(patient, json!({ "code": "DM" })).await;
        measured.visit(patient, json!({})).await;
        let case = format!("{value} {report} {analyte}");
        measured.result(patient, value, report, analyte).await;
        let after = measured.report("CMS122").await;
        assert_eq!(after.denominator - before.denominator, 1, "{case}");
        let more = [
            after.numerator - before.numerator,
            after.numerator_unknown - before.numerator_unknown,
        ];
        assert_eq!(more, expected, "{case}");
    }

    // The most recent day decides, and on one day the lowest value, whoever has measured it.
    for (own, laboratory, more) in [
        ((11, "05-01T09"), (6.4, "06-01T09"), 0),
        ((11, "06-01T09"), (6.4, "05-01T09"), 1),
        ((11, "06-01T15"), (6.4, "06-01T09"), 0),
        ((6, "06-01T09"), (10.2, "06-01T15"), 0),
    ] {
        let before = measured.report("CMS122").await.numerator;
        let patient = measured.patient().await;
        measured.diagnosis(patient, json!({ "code": "DM" })).await;
        measured.visit(patient, json!({})).await;
        let at = |hour: &str| json!({ "effectiveAt": format!("2026-{hour}:00:00Z") });
        let (value, hour) = own;
        let here = with(at(hour), json!({ "codeSystem": LOINC, "unit": "%" }));
        measured.reading(patient, "EXAMPLE-A1C", value, here).await;
        let (value, hour) = laboratory;
        measured.result(patient, value, nothing(), at(hour)).await;
        let after = measured.report("CMS122").await.numerator;
        assert_eq!(
            after - before,
            more,
            "{own:?} here and {laboratory:?} there"
        );
    }

    // So does the most recent test when no number came of it.
    let before = measured.report("CMS122").await;
    let patient = measured.patient().await;
    measured.diagnosis(patient, json!({ "code": "DM" })).await;
    measured.visit(patient, json!({})).await;
    let earlier = json!({ "effectiveAt": "2026-05-01T09:00:00Z" });
    measured.result(patient, 6.4, nothing(), earlier).await;
    let spoilt = with(beside("not enough blood"), json!({ "valueNumber": null }));
    measured.result(patient, 6.4, nothing(), spoilt).await;
    let after = measured.report("CMS122").await;
    let more = [
        after.numerator - before.numerator,
        after.numerator_unknown - before.numerator_unknown,
    ];
    assert_eq!(more, unknown);
}

/// A code that is left out is a patient who is not counted, and nobody would notice. So a rule is
/// followed through every code it selects, in every system, and also through those that are not in use
/// any more. What it lists counts as it stands there.
#[tokio::test]
async fn a_value_set_means_every_code_that_its_rules_select() {
    let other = "https://example.invalid/other";
    let rules = json!({
        "include": [
            { "system": SYSTEM, "parentCode": "CIRC", "version": "2026" },
            { "system": other, "codes": ["B-1", "B-2", "B-3", "B-4"] },
            { "system": other, "codes": ["B-5"], "version": "2026" },
        ],
        "exclude": [{ "system": other, "codes": ["B-2", "B-4"] }],
    });
    let measured = Measured::where_one_means(HYPERTENSION, rules).await;
    let demo = &measured.demo;
    let practice = demo.open().await.unwrap();
    for number in 0..250 {
        let new = json!({
            "system": SYSTEM,
            "code": format!("C-{number}"),
            "display": format!("{number:03}"),
            "parentCode": "CIRC",
            "version": "2026",
            "isActive": number != 249,
        });
        practice.insert::<TerminologyCode>(&new).await.unwrap();
    }
    practice.commit().await.unwrap();
    let family = |parent: &str, version: &str| json!({ "parentCode": parent, "version": version });
    load(demo, SYSTEM, "OLD", family("CIRC", "2025")).await;
    load(demo, SYSTEM, "LUNG", family("RESP", "2026")).await;
    load(demo, other, "B-1", json!({})).await;
    load(demo, other, "B-2", json!({})).await;
    load(demo, other, "B-5", json!({ "version": "2025" })).await;
    load(demo, other, "C-1", family("CIRC", "2026")).await;
    for (system, code, is_meant) in [
        (SYSTEM, "C-0", true),
        (SYSTEM, "C-249", true),
        (other, "B-1", true),
        (other, "B-2", false),
        // Nobody has loaded these two.
        (other, "B-3", true),
        (other, "B-4", false),
        (other, "B-5", true),
        (other, "C-1", false),
        (SYSTEM, "OLD", false),
        (SYSTEM, "LUNG", false),
        (SYSTEM, "B-1", false),
        (SYSTEM, "C-250", false),
    ] {
        let before = measured.counted().await[0];
        let patient = measured.patient().await;
        let named = json!({ "codeSystem": system, "code": code });
        measured.diagnosis(patient, named).await;
        measured.visit(patient, json!({})).await;
        let after = measured.counted().await[0];
        assert_eq!(after - before, u32::from(is_meant), "{code} of {system}");
    }
}

/// The report is about the practice, whoever asks and wherever a patient is seen.
#[tokio::test]
async fn a_report_is_about_every_facility() {
    let measured = Measured::new().await;
    let [springfield, river] = sites(&measured.demo).await;
    for site in [springfield, river] {
        let patient = measured.patient().await;
        measured.diagnosis(patient, json!({})).await;
        measured.visit(patient, json!({ "facilityId": site })).await;
    }
    let nowhere = measured.demo.signed_in(Principal {
        facilities: vec![],
        ..measured.demo.principal("admin")
    });
    let report: ReportAnswer = told(&nowhere.get(&asked("CMS165")).await, 200);
    assert_eq!(report.denominator, 2);
    for role in ["clinician", "biller", "auditor", "read-only"] {
        let person = measured.demo.signed_in_as(role);
        assert_eq!(person.get(&asked("CMS165")).await.status, 403, "{role}");
        assert_eq!(person.get(path::MEASURES).await.status, 403, "{role}");
    }
}

#[tokio::test]
async fn a_report_needs_a_measure_and_a_time() {
    let measured = Measured::new().await;
    let admin = measured.admin();
    assert_eq!(
        refused(&admin.get(&asked("CMS999")).await, 404),
        ["No such quality measure."]
    );
    for name in ["cms165", "CMS1", "CMS12345", "165", "xCMS165"] {
        assert_eq!(
            refused(&admin.get(&asked(name)).await, 400),
            [
                "The id path parameter is not valid.",
                "id: Invalid string: must match pattern /^CMS\\d{2,4}$/"
            ],
            "{name}"
        );
    }
    let address = path::measure_report("CMS165");
    for (from, to) in [("2027", "2026"), ("2026", "2026")] {
        let period = format!("periodStart={from}-01-01T00:00:00Z&periodEnd={to}-01-01T00:00:00Z");
        assert_eq!(
            refused(&admin.get(&format!("{address}?{period}")).await, 422),
            [
                "The measurement period must end after it starts.",
                "periodEnd: must be after periodStart"
            ]
        );
    }
    let without = refused(&admin.get(&address).await, 400);
    assert_eq!(without.len(), 3, "{without:?}");
}

/// Says that somebody is busy, and is told when that is over.
#[derive(Default)]
struct Signals {
    busy: Notify,
    over: Notify,
}

/// Has the turn of the practice, as a check of the audit trail has it for minutes.
async fn check(caller: &mut Caller, signals: Shared<Signals>) -> Result<Json<()>, Problem> {
    caller.take_turn(caller.principal().practice).await?;
    signals.busy.notify_one();
    signals.over.notified().await;
    Ok(Json(()))
}

/// Each of them has a connection to the database for as long as it takes, and that can be minutes.
#[tokio::test]
async fn whatever_reads_the_whole_practice_waits_for_its_turn() {
    let signals = Arc::new(Signals::default());
    let mut routes = routes();
    let route = Route::unlisted(Method::GET, "/check", needs(Permission::AuditRead, check));
    routes.push(route.with(Arc::clone(&signals)));
    let demo = Demo::new(routes).await.unwrap();
    let admin = demo.signed_in_as("admin");
    // The value sets of the measure are not loaded here, so its report is a 409 when its turn has come.
    for (address, status) in [(asked("CMS165"), 409), (path::VERIFICATION.to_owned(), 200)] {
        let next = async {
            signals.busy.notified().await;
            let mut next = pin!(admin.get(&address));
            let early = timeout(Duration::from_millis(500), &mut next).await;
            signals.over.notify_one();
            assert!(early.is_err(), "{address} did not wait");
            next.await
        };
        let (_, answer) = tokio::join!(admin.get("/check"), next);
        assert_eq!(answer.status, status, "{address}: {answer}");
        assert!(!answer.text().contains("Somebody is busy"), "{answer}");
    }
}

/// A report about the first ones would be about nobody in particular.
#[tokio::test]
async fn a_practice_with_too_many_patients_gets_no_report() {
    let patients = practice().await.rows::<Patient>(&Filter::default()).await;
    let patients = patients.unwrap().len();
    for (most, expected) in [(patients, None), (patients - 1, Some(patients - 1))] {
        let most = Arc::new(MostPatients(u64::try_from(most).unwrap()));
        let routes = routes()
            .into_iter()
            .map(|route| route.with(Arc::clone(&most)));
        let demo = Demo::new(routes.collect()).await.unwrap();
        let answer = demo.signed_in_as("admin").get(&asked("CMS165")).await;
        let sentence = refused(&answer, 409).remove(0);
        // With few enough of them it is the value sets that are missing.
        match expected {
            None => assert!(
                sentence.starts_with("This deployment has not loaded"),
                "{sentence}"
            ),
            Some(most) => assert_eq!(
                sentence,
                format!(
                    "This organisation has {patients} patients and this endpoint reports over at \
                     most {most}."
                )
            ),
        }
    }
}
