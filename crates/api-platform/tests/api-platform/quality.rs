//! The quality measures: who is counted, who is not, and when there is no rate at all.

use std::sync::Arc;

use openrunic_api_core::{
    Principal,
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
        records::{TerminologyCode, ValueSet},
        registration::Patient,
        scheduling::Appointment,
    },
};
use openrunic_fhir::system::APPOINTMENT_TYPE;
use openrunic_quality::value_sets::{
    DIABETES, DIASTOLIC_BLOOD_PRESSURE, END_STAGE_RENAL_DISEASE, HBA1C_LABORATORY_TEST,
    HOSPICE_CARE, HYPERTENSION, OUTPATIENT_ENCOUNTER, PALLIATIVE_CARE, PREGNANCY,
    SYSTOLIC_BLOOD_PRESSURE,
};
use serde_json::{Value, json};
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
    (HBA1C_LABORATORY_TEST, SYSTEM, "A1C"),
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
        let demo = practice().await;
        for (url, system, code) in MEANT {
            load(&demo, system, code, json!({})).await;
            let rule = json!({ "system": system, "codes": [code] });
            define(&demo, url, json!({ "url": url, "include": [rule] })).await;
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
            json!({ "url": url, "include": [{ "system": SYSTEM }] })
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

/// A code that is left out is a patient who is not counted, and nobody would notice. So a rule is
/// followed through every code it selects, in every system, and also through those that are not in use
/// any more.
#[tokio::test]
async fn a_value_set_means_every_code_that_its_rules_select() {
    let demo = practice().await;
    let other = "https://example.invalid/other";
    for (url, system, code) in MEANT {
        if url != HYPERTENSION {
            load(&demo, system, code, json!({})).await;
            define(
                &demo,
                url,
                json!({ "url": url, "include": [{ "system": system, "codes": [code] }] }),
            )
            .await;
        }
    }
    let definition = json!({
        "url": HYPERTENSION,
        "include": [
            { "system": SYSTEM, "parentCode": "CIRC", "version": "2026" },
            { "system": other, "codes": ["B-1", "B-2"] },
        ],
        "exclude": [{ "system": other, "codes": ["B-2"] }],
    });
    define(&demo, HYPERTENSION, definition).await;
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
    load(&demo, SYSTEM, "OLD", family("CIRC", "2025")).await;
    load(&demo, SYSTEM, "LUNG", family("RESP", "2026")).await;
    load(&demo, other, "B-1", json!({})).await;
    load(&demo, other, "B-2", json!({})).await;
    load(&demo, other, "C-1", family("CIRC", "2026")).await;
    let [site, _] = sites(&demo).await;
    let provider = demo.signed_in_as("clinician").user;
    let measured = Measured {
        demo,
        site,
        provider,
    };
    for (system, code, is_meant) in [
        (SYSTEM, "C-0", true),
        (SYSTEM, "C-249", true),
        (other, "B-1", true),
        (other, "B-2", false),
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
