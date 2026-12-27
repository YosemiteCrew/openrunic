//! The chart as a document, read the way the other practice reads it.

use jiff::civil::Date;
use openrunic_api_core::{
    Actor, Principal,
    testing::{Demo, Person},
};
use openrunic_api_exchange::{chart_summary::ChartSummary, path};
use openrunic_ccda as ccda;
use openrunic_ccda::{CodedValue, Status, Timestamp};
use openrunic_database::tables::{
    Table,
    clinical::{
        AllergyIntolerance, Condition, Encounter, Immunization, MedicationStatement, Observation,
    },
    orders::{DiagnosticReport, Referral, ResultObservation, ServiceRequest},
    practice::{Facility, User},
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    at, clinician_at, demo, entries, newcomer, noted, patient_of_the_clinician, site, takes_care,
    testberg, with,
};

/// The document as whoever receives it reads it, and what was left out of it.
async fn received(person: &Person<'_>, patient: Uuid) -> (ccda::Document, Vec<String>) {
    let answer = person.get(&path::chart_summary(patient)).await;
    assert_eq!(answer.status, 200, "{answer}");
    let summary: ChartSummary = answer.json().unwrap();
    let import = ccda::read(&summary.document).unwrap();
    assert_eq!(import.rejections, [], "everything in it can be read");
    (import.document, summary.withheld)
}

/// Puts something into a chart, with some columns changed.
async fn recorded<T: Table>(demo: &Demo, patient: Uuid, row: Value, changes: Value) -> T {
    let row = with(row, json!({ "patientId": patient }));
    demo.insert(&with(row, changes)).await.unwrap()
}

fn moment(text: &str) -> Option<Timestamp> {
    Some(Timestamp::from(*at(text)))
}

fn day(text: &str) -> Option<Date> {
    Some(text.parse().unwrap())
}

fn unique(id: Uuid) -> Option<ccda::Id> {
    Some(ccda::Id::unique(id.to_string()))
}

fn allergy() -> Value {
    json!({
        "substanceDisplay": "Penicillin",
        "substanceCode": "7980",
        "substanceCodeSystem": "http://www.nlm.nih.gov/research/umls/rxnorm",
        "criticality": "HIGH",
        "reactionText": "Anaphylaxis",
        "onsetDate": "2019-05-04",
    })
}

fn problem() -> Value {
    json!({
        "code": "E11.9",
        "display": "Type 2 diabetes mellitus without complications",
        "verificationStatus": "CONFIRMED",
        "onsetDate": "2023-06-01",
    })
}

fn medicine() -> Value {
    json!({
        "rxnormCode": "860975",
        "display": "Metformin 500 mg oral tablet",
        "sigText": "One tablet twice daily with food",
        "status": "ACTIVE",
        "effectiveStart": "2025-11-02",
    })
}

fn dose() -> Value {
    json!({
        "cvxCode": "150",
        "display": "Influenza, injectable",
        "lotNumber": "LOT-000A",
        "status": "COMPLETED",
        "administeredAt": "2025-10-12T08:15:00.000Z",
    })
}

fn observation() -> Value {
    json!({
        "category": "VITAL_SIGNS",
        "code": "8480-6",
        "display": "Systolic blood pressure",
        "valueNumber": 128,
        "unit": "mm[Hg]",
        "effectiveAt": "2026-08-13T09:05:00.000Z",
    })
}

fn order() -> Value {
    json!({
        "category": "LAB",
        "code": "4548-4",
        "codeSystem": "http://loinc.org",
        "display": "Haemoglobin A1c",
        "status": "SIGNED",
    })
}

fn report() -> Value {
    json!({
        "code": "24323-8",
        "codeSystem": "http://loinc.org",
        "display": "Comprehensive metabolic panel",
        "status": "FINAL",
        "effectiveAt": "2026-08-14T07:40:00.000Z",
        "issuedAt": "2026-08-14T15:00:00.000Z",
    })
}

fn analyte(report: &DiagnosticReport) -> Value {
    json!({
        "patientId": report.patient_id,
        "diagnosticReportId": report.id,
        "sequence": 1,
        "status": "FINAL",
        "code": "2345-7",
        "codeSystem": "http://loinc.org",
        "display": "Glucose",
        "valueNumber": 142,
        "unit": "mg/dL",
        "referenceLow": 70,
        "referenceHigh": 99.5,
        "interpretationCode": "H",
        "effectiveAt": "2026-08-14T07:40:00.000Z",
    })
}

fn referral() -> Value {
    json!({
        "specialtyCode": "394579002",
        "specialtyDisplay": "Cardiology",
        "receivingPractice": "Example Cardiology Associates",
    })
}

fn visit(site: Uuid, provider: Uuid) -> Value {
    json!({
        "facilityId": site,
        "providerId": provider,
        "status": "COMPLETED",
        "reasonText": "Annual review",
        "startedAt": "2026-08-13T09:00:00.000Z",
        "endedAt": "2026-08-13T09:30:00.000Z",
    })
}

#[tokio::test]
async fn everything_in_the_chart_arrives_as_it_was_written() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let (springfield, testberg) = (site(&demo, "SPR").await, testberg(&demo).await);
    let nothing = json!({});
    let allergy: AllergyIntolerance = recorded(&demo, patient, allergy(), nothing.clone()).await;
    let problem: Condition = recorded(&demo, patient, problem(), nothing.clone()).await;
    let medicine: MedicationStatement = recorded(&demo, patient, medicine(), nothing.clone()).await;
    let dose: Immunization = recorded(&demo, patient, dose(), nothing.clone()).await;
    let visit: Encounter = recorded(
        &demo,
        patient,
        visit(springfield, testberg),
        nothing.clone(),
    )
    .await;
    let pressure: Observation = recorded(&demo, patient, observation(), nothing.clone()).await;
    let smoking = json!({
        "category": "SOCIAL_HISTORY",
        "code": "72166-2",
        "display": "Tobacco smoking status",
        "valueNumber": null,
        "unit": null,
        "valueText": "Former smoker",
    });
    let smoking: Observation = recorded(&demo, patient, observation(), smoking).await;
    let report: DiagnosticReport = recorded(&demo, patient, report(), nothing.clone()).await;
    let glucose: ResultObservation = demo.insert(&analyte(&report)).await.unwrap();
    let ordered = json!({
        "orderedById": testberg,
        "scheduledFor": "2026-11-12T10:00:00.000Z",
    });
    let order: ServiceRequest = recorded(&demo, patient, order(), ordered).await;
    let sent = json!({
        "referredById": testberg,
        "status": "SCHEDULED",
        "scheduledFor": "2026-12-01T09:00:00.000Z",
    });
    let referral: Referral = recorded(&demo, patient, referral(), sent).await;

    let (document, withheld) = received(&clinician, patient).await;
    assert_eq!(withheld, [""; 0]);
    let expected = ccda::Allergy {
        id: unique(allergy.id),
        substance: CodedValue::coded("7980", ccda::RXNORM.oid, "Penicillin"),
        reaction: Some("Anaphylaxis".to_owned()),
        criticality: Some(ccda::Criticality::High),
        status: Status::Active,
        onset: day("2019-05-04"),
    };
    assert_eq!(document.allergies, [expected]);
    let expected = ccda::Problem {
        id: unique(problem.id),
        problem: CodedValue::coded("E11.9", ccda::ICD_10_CM.oid, problem.display),
        status: Status::Active,
        onset: day("2023-06-01"),
        resolved: None,
    };
    assert_eq!(document.problems, [expected]);
    let expected = ccda::Medication {
        id: unique(medicine.id),
        medication: CodedValue::coded("860975", ccda::RXNORM.oid, medicine.display),
        sig: Some("One tablet twice daily with food".to_owned()),
        status: Status::Active,
        start: day("2025-11-02"),
        end: None,
    };
    assert_eq!(document.medications, [expected]);
    let expected = ccda::Immunisation {
        id: unique(dose.id),
        vaccine: CodedValue::coded("150", ccda::CVX.oid, "Influenza, injectable"),
        administered_at: moment("2025-10-12T08:15:00.000Z"),
        status: Status::Completed,
        lot_number: Some("LOT-000A".to_owned()),
    };
    assert_eq!(document.immunisations, [expected]);
    let expected = ccda::Encounter {
        id: unique(visit.id),
        kind: CodedValue::named("Annual review"),
        started_at: moment("2026-08-13T09:00:00.000Z"),
        ended_at: moment("2026-08-13T09:30:00.000Z"),
        facility: None,
    };
    assert_eq!(document.encounters, [expected]);

    let [panel] = document.vitals.as_slice() else {
        panic!("{:?}", document.vitals);
    };
    assert_eq!(panel.effective_at, moment("2026-08-13T09:05:00.000Z"));
    let expected = ccda::Observation {
        id: unique(pressure.id),
        code: CodedValue::coded("8480-6", ccda::LOINC.oid, "Systolic blood pressure"),
        value: Some("128".to_owned()),
        unit: Some("mm[Hg]".to_owned()),
        effective_at: moment("2026-08-13T09:05:00.000Z"),
        interpretation: None,
        reference_range: None,
    };
    assert_eq!(panel.observations, [expected]);
    let expected = ccda::SocialObservation {
        id: unique(smoking.id),
        observation: CodedValue::coded("72166-2", ccda::LOINC.oid, "Tobacco smoking status"),
        value: CodedValue::named("Former smoker"),
        effective_at: moment("2026-08-13T09:05:00.000Z"),
    };
    assert_eq!(document.social_history, [expected]);

    let expected = ccda::Panel {
        id: unique(report.id),
        panel: CodedValue::coded("24323-8", ccda::LOINC.oid, report.display),
        effective_at: moment("2026-08-14T07:40:00.000Z"),
        observations: vec![ccda::Observation {
            id: unique(glucose.id),
            code: CodedValue::coded("2345-7", ccda::LOINC.oid, "Glucose"),
            value: Some("142".to_owned()),
            unit: Some("mg/dL".to_owned()),
            effective_at: moment("2026-08-14T07:40:00.000Z"),
            interpretation: Some("H".to_owned()),
            reference_range: Some("70 - 99.5".to_owned()),
        }],
    };
    assert_eq!(document.results, [expected]);
    let expected = [
        ccda::PlannedActivity {
            id: unique(order.id),
            activity: CodedValue::coded("4548-4", ccda::LOINC.oid, "Haemoglobin A1c"),
            scheduled_for: moment("2026-11-12T10:00:00.000Z"),
            status: Status::Active,
        },
        ccda::PlannedActivity {
            id: unique(referral.id),
            activity: CodedValue::named("Referral to Cardiology at Example Cardiology Associates"),
            scheduled_for: moment("2026-12-01T09:00:00.000Z"),
            status: Status::Active,
        },
    ];
    assert_eq!(document.plan, expected);
}

/// A vaccine that was refused, an illness that was ruled out and a tablet that nobody ever swallowed look
/// the same in a list as the real ones.
#[tokio::test]
async fn what_did_not_happen_is_not_in_the_document() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let (springfield, testberg) = (site(&demo, "SPR").await, testberg(&demo).await);
    for status in ["COMPLETED", "NOT_DONE", "ENTERED_IN_ERROR"] {
        let changes = json!({ "display": status, "status": status });
        recorded::<Immunization>(&demo, patient, dose(), changes).await;
    }
    for status in [
        "CONFIRMED",
        "UNCONFIRMED",
        "PROVISIONAL",
        "DIFFERENTIAL",
        "REFUTED",
        "ENTERED_IN_ERROR",
    ] {
        let changes = json!({ "display": status, "verificationStatus": status });
        recorded::<Condition>(&demo, patient, problem(), changes).await;
    }
    for status in [
        "ACTIVE",
        "COMPLETED",
        "STOPPED",
        "ON_HOLD",
        "UNKNOWN",
        "INTENDED",
        "NOT_TAKEN",
        "ENTERED_IN_ERROR",
    ] {
        let changes = json!({ "display": status, "status": status });
        recorded::<MedicationStatement>(&demo, patient, medicine(), changes).await;
    }
    for status in [
        "IN_PROGRESS",
        "ON_HOLD",
        "COMPLETED",
        "PLANNED",
        "CANCELLED",
        "ENTERED_IN_ERROR",
    ] {
        let changes = json!({ "reasonText": status, "status": status });
        recorded::<Encounter>(&demo, patient, visit(springfield, testberg), changes).await;
    }
    for status in [
        "FINAL",
        "AMENDED",
        "CORRECTED",
        "REGISTERED",
        "PRELIMINARY",
        "CANCELLED",
        "ENTERED_IN_ERROR",
    ] {
        let changes = json!({ "display": status, "status": status });
        recorded::<Observation>(&demo, patient, observation(), changes).await;
    }

    let (document, _) = received(&clinician, patient).await;
    let mut doses = document.immunisations.into_iter();
    let given = doses.next().unwrap();
    assert_eq!(
        (given.vaccine.display.as_str(), doses.next()),
        ("COMPLETED", None)
    );

    let mut problems: Vec<_> = document
        .problems
        .into_iter()
        .map(|problem| problem.problem.display)
        .collect();
    problems.sort();
    let expected = [
        "CONFIRMED",
        "DIFFERENTIAL (not confirmed)",
        "PROVISIONAL (not confirmed)",
        "UNCONFIRMED (not confirmed)",
    ];
    assert_eq!(problems, expected);

    let mut medicines: Vec<_> = document
        .medications
        .into_iter()
        .map(|medicine| (medicine.medication.display, medicine.status))
        .collect();
    medicines.sort_by(|one, other| one.0.cmp(&other.0));
    let expected = [
        ("ACTIVE", Status::Active),
        ("COMPLETED", Status::Completed),
        ("ON_HOLD", Status::Suspended),
        ("STOPPED", Status::Aborted),
        (
            "UNKNOWN (not known whether it is still taken)",
            Status::Active,
        ),
    ];
    assert_eq!(
        medicines,
        expected.map(|(name, status)| (name.to_owned(), status))
    );

    let mut visits: Vec<_> = document
        .encounters
        .into_iter()
        .map(|visit| visit.kind.display)
        .collect();
    visits.sort();
    assert_eq!(visits, ["COMPLETED", "IN_PROGRESS", "ON_HOLD"]);

    let vitals = document.vitals.into_iter();
    let mut vitals: Vec<_> = vitals
        .flat_map(|panel| panel.observations)
        .map(|observation| observation.code.display)
        .collect();
    vitals.sort();
    assert_eq!(vitals, ["AMENDED", "CORRECTED", "FINAL"]);
}

#[tokio::test]
async fn a_problem_is_active_until_it_is_over_and_again_when_it_comes_back() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    for status in [
        "ACTIVE",
        "RECURRENCE",
        "RELAPSE",
        "INACTIVE",
        "REMISSION",
        "RESOLVED",
    ] {
        let changes = json!({
            "display": status,
            "clinicalStatus": status,
            "onsetDate": null,
            "abatementDate": "2026-03-01",
        });
        recorded::<Condition>(&demo, patient, problem(), changes).await;
    }
    for status in ["ACTIVE", "INACTIVE", "RESOLVED"] {
        let changes = json!({ "substanceDisplay": status, "clinicalStatus": status });
        recorded::<AllergyIntolerance>(&demo, patient, allergy(), changes).await;
    }
    let (document, _) = received(&clinician, patient).await;
    // An end that lies behind a problem that has come back would make it one that is over.
    for problem in &document.problems {
        let over = (problem.status == Status::Completed).then(|| day("2026-03-01"));
        assert_eq!((problem.onset, problem.resolved), (None, over.flatten()));
    }
    let mut problems: Vec<_> = document
        .problems
        .into_iter()
        .map(|problem| (problem.problem.display, problem.status))
        .collect();
    problems.sort_by(|one, other| one.0.cmp(&other.0));
    let expected = [
        ("ACTIVE", Status::Active),
        ("INACTIVE", Status::Completed),
        ("RECURRENCE", Status::Active),
        ("RELAPSE", Status::Active),
        ("REMISSION", Status::Completed),
        ("RESOLVED", Status::Completed),
    ];
    assert_eq!(
        problems,
        expected.map(|(name, status)| (name.to_owned(), status))
    );

    let mut allergies: Vec<_> = document
        .allergies
        .into_iter()
        .map(|allergy| (allergy.substance.display, allergy.status))
        .collect();
    allergies.sort_by(|one, other| one.0.cmp(&other.0));
    let expected = [
        ("ACTIVE", Status::Active),
        ("INACTIVE", Status::Completed),
        ("RESOLVED", Status::Completed),
    ];
    assert_eq!(
        allergies,
        expected.map(|(name, status)| (name.to_owned(), status))
    );
}

/// The next prescriber reads how bad it is, and nothing if nobody knows.
#[tokio::test]
async fn an_allergy_that_nobody_could_assess_is_not_called_harmless() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    for (recorded_as, expected) in [
        ("LOW", ccda::Criticality::Low),
        ("HIGH", ccda::Criticality::High),
        ("UNABLE_TO_ASSESS", ccda::Criticality::UnableToAssess),
    ] {
        let changes = json!({ "substanceDisplay": recorded_as, "criticality": recorded_as });
        recorded::<AllergyIntolerance>(&demo, patient, allergy(), changes).await;
        let (document, _) = received(&clinician, patient).await;
        let mut allergies = document.allergies.into_iter();
        let written = allergies.find(|allergy| allergy.substance.display == recorded_as);
        assert_eq!(written.unwrap().criticality, Some(expected));
    }
}

/// A receiver looks a code up in the system it is said to be from. In another one the same characters are
/// something else.
#[tokio::test]
async fn a_code_goes_out_with_its_own_system_or_not_at_all() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    for (code, system, expected) in [
        (
            Some("7980"),
            Some("http://www.nlm.nih.gov/research/umls/rxnorm"),
            Some(ccda::RXNORM.oid),
        ),
        (Some("7980"), Some("rxnorm"), Some(ccda::RXNORM.oid)),
        (
            Some("7980"),
            Some("2.16.840.1.113883.6.88"),
            Some(ccda::RXNORM.oid),
        ),
        (
            Some("7980"),
            Some("urn:oid:2.16.840.1.113883.6.88"),
            Some(ccda::RXNORM.oid),
        ),
        (
            Some("373270004"),
            Some("http://snomed.info/sct"),
            Some(ccda::SNOMED_CT.oid),
        ),
        (
            Some("Q42T66VG0C"),
            Some("http://fdasis.nlm.nih.gov"),
            Some("2.16.840.1.113883.4.9"),
        ),
        (
            Some("0093-4155-73"),
            Some("http://hl7.org/fhir/sid/ndc"),
            Some("2.16.840.1.113883.6.69"),
        ),
        (Some("X-1"), Some("http://codes.example.org/ours"), None),
        (Some("X-1"), Some("2"), None),
        (Some("X-1"), Some("2..1"), None),
        (Some(" "), Some("http://snomed.info/sct"), None),
        // Nothing is said about the system of a code that everything here takes for one of RxNorm.
        (Some("7980"), None, Some(ccda::RXNORM.oid)),
        (None, None, None),
    ] {
        let patient = patient_of_the_clinician(&demo).await;
        let changes = json!({ "substanceCode": code, "substanceCodeSystem": system });
        recorded::<AllergyIntolerance>(&demo, patient, allergy(), changes).await;
        let (document, _) = received(&clinician, patient).await;
        let expected = match (code, expected) {
            (Some(code), Some(system)) => CodedValue::coded(code, system, "Penicillin"),
            _ => CodedValue::named("Penicillin"),
        };
        assert_eq!(
            document.allergies[0].substance, expected,
            "{code:?} of {system:?}"
        );
    }
}

/// What the laboratory has not released can still turn out differently.
#[tokio::test]
async fn results_go_out_when_they_are_final_and_the_way_they_were_reported() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let mut final_ones = Vec::new();
    for status in [
        "REGISTERED",
        "PARTIAL",
        "PRELIMINARY",
        "CANCELLED",
        "ENTERED_IN_ERROR",
        "FINAL",
        "AMENDED",
        "CORRECTED",
        "APPENDED",
    ] {
        let changes = json!({ "display": status, "status": status });
        let report: DiagnosticReport = recorded(&demo, patient, report(), changes).await;
        final_ones.push(report.id);
    }
    let (document, _) = received(&clinician, patient).await;
    // Nothing was measured in any of these, and a receiver sees that there is a report.
    for panel in &document.results {
        let said: Vec<_> = panel
            .observations
            .iter()
            .map(|one| (&one.code, &one.value))
            .collect();
        assert_eq!(said, [(&panel.panel, &None)]);
    }
    let mut names: Vec<_> = document
        .results
        .into_iter()
        .map(|panel| panel.panel.display)
        .collect();
    names.sort();
    assert_eq!(names, ["AMENDED", "APPENDED", "CORRECTED", "FINAL"]);

    let patient = patient_of_the_clinician(&demo).await;
    let changes = json!({
        "effectiveAt": null,
        "narrative": "Nothing out of the ordinary.",
    });
    let report: DiagnosticReport = recorded(&demo, patient, report(), changes).await;
    for (sequence, changes) in [
        json!({ "display": "text", "valueNumber": null, "valueText": "Yellow", "unit": null }),
        json!({ "display": "code", "valueNumber": null, "valueCode": "260385009", "unit": null }),
        json!({ "display": "fraction", "valueNumber": 4.25, "referenceRangeText": "less than 5" }),
        json!({ "display": "from", "referenceLow": 70, "referenceHigh": null }),
        json!({ "display": "up to", "referenceLow": null, "referenceHigh": 99 }),
        json!({ "display": "neither", "referenceLow": null, "referenceHigh": null }),
        json!({ "display": "not final", "status": "PRELIMINARY" }),
        json!({ "display": "mistaken", "status": "ENTERED_IN_ERROR" }),
    ]
    .into_iter()
    .enumerate()
    {
        let row = with(analyte(&report), json!({ "sequence": sequence }));
        demo.insert::<ResultObservation>(&with(row, changes))
            .await
            .unwrap();
    }
    let (document, _) = received(&clinician, patient).await;
    let [panel] = document.results.as_slice() else {
        panic!("{:?}", document.results);
    };
    assert_eq!(panel.effective_at, moment("2026-08-14T15:00:00.000Z"));
    let said = |text: &Option<String>| text.clone().unwrap_or_default();
    let measured: Vec<_> = panel
        .observations
        .iter()
        .map(|one| {
            let range = said(&one.reference_range);
            format!("{}: {} [{range}]", one.code.display, said(&one.value))
        })
        .collect();
    let expected = [
        "text: Yellow [70 - 99.5]",
        "code: 260385009 [70 - 99.5]",
        "fraction: 4.25 [less than 5]",
        "from: 142 [>= 70]",
        "up to: 142 [<= 99]",
        "neither: 142 []",
        "Report: Nothing out of the ordinary. []",
    ];
    assert_eq!(measured, expected);
}

/// A laboratory can have codes of its own, and can say that a value is critical without a code for that. Both are in
/// the chart, and the receiver knows only the document.
#[tokio::test]
async fn a_result_goes_out_with_its_flag_and_with_the_code_that_others_know() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let report: DiagnosticReport = recorded(&demo, patient, report(), json!({})).await;
    let own = json!({
        "code": "K",
        "codeSystem": "http://codes.example.org/ours",
        "loincCode": "2823-3",
        "interpretationCode": null,
    });
    for (sequence, changes) in [
        json!({ "abnormalFlag": "CRITICAL" }),
        json!({ "abnormalFlag": "ABNORMAL" }),
        json!({ "abnormalFlag": "NORMAL" }),
        json!({ "abnormalFlag": "ABNORMAL", "interpretationCode": "L" }),
    ]
    .into_iter()
    .enumerate()
    {
        let row = with(analyte(&report), own.clone());
        let row = with(row, json!({ "sequence": sequence }));
        demo.insert::<ResultObservation>(&with(row, changes))
            .await
            .unwrap();
    }
    for category in ["VITAL_SIGNS", "SOCIAL_HISTORY"] {
        let changes = with(own.clone(), json!({ "category": category }));
        recorded::<Observation>(&demo, patient, observation(), changes).await;
    }
    let (document, _) = received(&clinician, patient).await;
    let results = &document.results[0].observations;
    let flags: Vec<_> = results
        .iter()
        .map(|one| one.interpretation.as_deref())
        .collect();
    assert_eq!(flags, [Some("AA"), Some("A"), None, Some("L")]);
    let measured = results.iter().chain(&document.vitals[0].observations);
    let codes = measured
        .map(|one| &one.code)
        .chain(document.social_history.iter().map(|one| &one.observation));
    let known = CodedValue::coded("2823-3", ccda::LOINC.oid, "").code;
    let codes: Vec<_> = codes.map(|code| &code.code).collect();
    assert_eq!(codes, [&known; 6]);
}

#[tokio::test]
async fn what_was_measured_together_stays_together() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    for (name, when) in [
        ("Heart rate", "2026-08-13T09:05:00.000Z"),
        ("Body weight", "2026-08-13T09:05:00.000Z"),
        ("Body weight", "2026-09-20T14:00:00.000Z"),
    ] {
        let changes = json!({ "display": name, "effectiveAt": when });
        recorded::<Observation>(&demo, patient, observation(), changes).await;
    }
    for (name, changes) in [
        ("Smokes", json!({ "valueBoolean": true })),
        ("Drinks", json!({ "valueBoolean": false })),
        ("Packs", json!({ "valueNumber": 1.5, "unit": "a day" })),
        ("Children", json!({ "valueNumber": 2 })),
        ("Work", json!({ "valueText": "Teacher" })),
        ("Housing", json!({ "valueCode": "160734000" })),
        ("Asked", json!({})),
    ] {
        let empty = json!({
            "display": name,
            "category": "SOCIAL_HISTORY",
            "valueNumber": null,
            "unit": null,
        });
        let changes = with(empty, changes);
        recorded::<Observation>(&demo, patient, observation(), changes).await;
    }
    let (document, _) = received(&clinician, patient).await;
    let rounds: Vec<_> = document
        .vitals
        .iter()
        .map(|panel| {
            let names = panel
                .observations
                .iter()
                .map(|one| one.code.display.as_str());
            (panel.effective_at, names.collect::<Vec<_>>())
        })
        .collect();
    let expected = [
        (moment("2026-09-20T14:00:00.000Z"), vec!["Body weight"]),
        (
            moment("2026-08-13T09:05:00.000Z"),
            vec!["Body weight", "Heart rate"],
        ),
    ];
    assert_eq!(rounds, expected);
    let habits: Vec<_> = document
        .social_history
        .iter()
        .map(|habit| format!("{}: {}", habit.observation.display, habit.value.display))
        .collect();
    let expected = [
        "Children: 2",
        "Drinks: No",
        "Housing: 160734000",
        "Packs: 1.5 a day",
        "Smokes: Yes",
        "Work: Teacher",
    ];
    assert_eq!(habits, expected);
}

/// The sugar in a drop of blood is measured at the desk, and whether somebody has a home is asked there. No
/// laboratory sends a report about either.
#[tokio::test]
async fn what_the_practice_has_found_out_itself_goes_out_as_well() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let without_number = json!({ "valueNumber": null, "unit": null });
    for changes in [
        json!({ "category": "LABORATORY", "display": "Glucose", "valueNumber": 142, "unit": "mg/dL" }),
        json!({ "category": "LABORATORY", "display": "Glucose", "status": "PRELIMINARY" }),
        with(
            without_number.clone(),
            json!({ "category": "SDOH", "display": "Housing", "valueText": "Shelter" }),
        ),
        with(
            without_number,
            json!({ "display": "Breathes without help", "valueBoolean": false }),
        ),
    ] {
        recorded::<Observation>(&demo, patient, observation(), changes).await;
    }
    let (document, _) = received(&clinician, patient).await;
    let found = |panels: &[ccda::Panel]| -> Vec<_> {
        let all = panels.iter().flat_map(|panel| {
            let of_this = panel.observations.iter();
            of_this.map(|one| {
                let (value, unit) = (one.value.as_deref(), one.unit.as_deref());
                let (value, unit) = (value.unwrap_or_default(), unit.unwrap_or_default());
                format!(
                    "{}, {}: {value} {unit}",
                    panel.panel.display, one.code.display
                )
            })
        });
        all.collect()
    };
    assert_eq!(
        found(&document.results),
        ["Laboratory results, Glucose: 142 mg/dL"]
    );
    assert_eq!(
        found(&document.vitals),
        ["Vital signs, Breathes without help: No "]
    );
    let [housing] = document.social_history.as_slice() else {
        panic!("{:?}", document.social_history);
    };
    assert_eq!(housing.observation.display, "Housing");
    assert_eq!(housing.value.display, "Shelter");
}

#[tokio::test]
async fn the_plan_is_what_is_still_to_come() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let testberg = testberg(&demo).await;
    for status in [
        "DRAFT",
        "PENDED",
        "SIGNED",
        "TRANSMITTED",
        "IN_PROGRESS",
        "RESULTED",
        "COMPLETED",
        "CANCELLED",
        "ENTERED_IN_ERROR",
    ] {
        let changes = json!({ "display": status, "status": status, "orderedById": testberg });
        recorded::<ServiceRequest>(&demo, patient, order(), changes).await;
    }
    for status in [
        "DRAFT",
        "SENT",
        "ACCEPTED",
        "SCHEDULED",
        "SEEN",
        "COMPLETED",
        "DECLINED",
        "CANCELLED",
        "ENTERED_IN_ERROR",
    ] {
        let changes = json!({
            "specialtyDisplay": status, "receivingPractice": "P",
            "status": status, "referredById": testberg,
        });
        recorded::<Referral>(&demo, patient, referral(), changes).await;
    }
    let (document, _) = received(&clinician, patient).await;
    let mut plan: Vec<_> = document
        .plan
        .into_iter()
        .map(|planned| planned.activity.display)
        .collect();
    plan.sort();
    let expected = [
        "IN_PROGRESS",
        "Referral to ACCEPTED at P",
        "Referral to SCHEDULED at P",
        "Referral to SENT at P",
        "SIGNED",
        "TRANSMITTED",
    ];
    assert_eq!(plan, expected);
}

#[tokio::test]
async fn a_visit_without_a_reason_is_named_by_what_kind_it_was() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let (springfield, testberg) = (site(&demo, "SPR").await, testberg(&demo).await);
    for class in ["AMBULATORY", "VIRTUAL", "HOME", "FIELD", "EMERGENCY"] {
        let changes = json!({
            "class": class, "reasonText": null, "status": "IN_PROGRESS", "endedAt": null,
        });
        recorded::<Encounter>(&demo, patient, visit(springfield, testberg), changes).await;
    }
    let (document, _) = received(&clinician, patient).await;
    assert!(
        document
            .encounters
            .iter()
            .all(|visit| visit.ended_at.is_none())
    );
    let mut kinds: Vec<_> = document
        .encounters
        .into_iter()
        .map(|visit| visit.kind.display)
        .collect();
    kinds.sort();
    let expected = [
        "Ambulatory visit",
        "Emergency visit",
        "Field visit",
        "Home visit",
        "Virtual visit",
    ];
    assert_eq!(kinds, expected);
}

/// Whoever receives it would take the visits at one site for all of them.
#[tokio::test]
async fn visits_that_are_out_of_sight_are_said_to_be_missing() {
    let demo = demo().await;
    let patient = patient_of_the_clinician(&demo).await;
    let (springfield, testberg) = (site(&demo, "SPR").await, testberg(&demo).await);
    let riverbend = site(&demo, "RIV").await;
    let near = clinician_at(&demo, springfield);
    let asks = async |person: &Person<'_>| {
        let answer = person.get(&path::chart_summary(patient)).await;
        let summary: ChartSummary = answer.json().unwrap();
        let more = "More is recorded than this summary includes.";
        let says_so = summary.document.contains(more);
        let document = ccda::read(&summary.document).unwrap().document;
        (document.encounters.len(), summary.withheld, says_so)
    };
    let none = Vec::<String>::new;

    // One that did not take place is missing for nobody.
    let cancelled = json!({ "status": "CANCELLED" });
    recorded::<Encounter>(&demo, patient, visit(riverbend, testberg), cancelled).await;
    assert_eq!(asks(&near).await, (0, none(), false));
    recorded::<Encounter>(&demo, patient, visit(riverbend, testberg), json!({})).await;
    let encounters = vec!["encounters".to_owned()];
    assert_eq!(asks(&near).await, (0, encounters.clone(), false));
    let answer = near.get(&path::chart_summary(patient)).await;
    let summary: ChartSummary = answer.json().unwrap();
    let nothing = "No encounters recorded.";
    assert!(!summary.document.contains(nothing), "{}", summary.document);

    recorded::<Encounter>(&demo, patient, visit(springfield, testberg), json!({})).await;
    assert_eq!(asks(&near).await, (1, encounters, true));
    let written = entries(&demo, "ccd.generated").await.pop().unwrap();
    assert_eq!(noted(&written)["withheld"], json!(["encounters"]));
    // With a grant for both nothing is missing.
    let everywhere = demo.signed_in_as("clinician");
    assert_eq!(asks(&everywhere).await, (2, none(), false));
}

/// Most of a chart can be left empty, and a small practice leaves most of it so.
#[tokio::test]
async fn what_nobody_has_written_down_is_not_made_up() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let (document, withheld) = received(&clinician, patient).await;
    assert_eq!(withheld, [""; 0]);
    let empty = ccda::Document {
        id: document.id.clone(),
        title: "Continuity of Care Document".to_owned(),
        effective_at: document.effective_at,
        patient: document.patient.clone(),
        custodian: document.custodian.clone(),
        author: document.author.clone(),
        ..ccda::Document::default()
    };
    assert_eq!(document, empty);

    let bare = json!({ "substanceDisplay": "Shellfish" });
    recorded::<AllergyIntolerance>(&demo, patient, bare, json!({})).await;
    let bare = json!({ "display": "Aspirin", "status": "COMPLETED", "effectiveEnd": "2026-02-11" });
    recorded::<MedicationStatement>(&demo, patient, bare, json!({})).await;
    let without = json!({ "lotNumber": null });
    recorded::<Immunization>(&demo, patient, dose(), without).await;
    let (document, _) = received(&clinician, patient).await;
    let allergy = &document.allergies[0];
    assert_eq!(allergy.substance, CodedValue::named("Shellfish"));
    assert_eq!((&allergy.reaction, allergy.onset), (&None, None));
    let medicine = &document.medications[0];
    assert_eq!(medicine.medication, CodedValue::named("Aspirin"));
    assert_eq!((&medicine.sig, medicine.start), (&None, None));
    assert_eq!(medicine.end, day("2026-02-11"));
    assert_eq!(document.immunisations[0].lot_number, None);
}

#[tokio::test]
async fn it_says_whom_it_is_about() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let springfield = site(&demo, "SPR").await;
    let details = json!({
        "mrn": "T-77",
        "primaryFacilityId": springfield,
        "languageCode": "es",
        "email": "testina@example.org",
        "phoneMobile": "+1 555 0100",
        "phoneHome": "+1 555 0199",
        "addressLine1": "1 Example Street",
        "addressLine2": "Flat 2",
        "city": "Testville",
        "state": "CA",
        "postalCode": "90001",
    });
    let patient = newcomer(&demo, details).await;
    takes_care(&demo, clinician.user, patient.id).await;
    let (document, _) = received(&clinician, patient.id).await;
    let expected = ccda::Patient {
        id: unique(patient.id),
        mrn: Some(ccda::Id::issued(springfield.to_string(), "T-77")),
        given_name: "Exampla".to_owned(),
        family_name: "Newcomer".to_owned(),
        birth_date: day("1990-02-03"),
        gender: ccda::Gender::Female,
        language: Some("es".to_owned()),
        address: Some(ccda::Address {
            line1: Some("1 Example Street".to_owned()),
            line2: Some("Flat 2".to_owned()),
            city: Some("Testville".to_owned()),
            state: Some("CA".to_owned()),
            postal_code: Some("90001".to_owned()),
            country: Some("US".to_owned()),
        }),
        phone: Some("+1 555 0100".to_owned()),
        email: Some("testina@example.org".to_owned()),
    };
    assert_eq!(document.patient, expected);

    // That nobody has asked is something else than an answer that is neither.
    for (recorded_as, expected) in [
        ("MALE", ccda::Gender::Male),
        ("OTHER", ccda::Gender::Other),
        ("UNKNOWN", ccda::Gender::Unknown),
    ] {
        let patient = newcomer(&demo, json!({ "sexAtBirth": recorded_as }))
            .await
            .id;
        takes_care(&demo, clinician.user, patient).await;
        let (document, _) = received(&clinician, patient).await;
        assert_eq!(document.patient.gender, expected, "{recorded_as}");
    }
}

/// Whoever has a question about the document has to know whom to telephone.
#[tokio::test]
async fn it_says_which_site_or_practice_it_is_from() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let facility = json!({
        "name": "Example Family Practice",
        "code": "EFP",
        "posCode": "11",
        "timezone": "America/Chicago",
        "addressLine1": "9 Sample Road",
        "city": "Testville",
        "phone": "+1 555 0111",
    });
    let facility: Facility = demo.insert(&facility).await.unwrap();
    let of_the_site = json!({ "primaryFacilityId": facility.id });
    let patient = newcomer(&demo, of_the_site).await.id;
    takes_care(&demo, clinician.user, patient).await;
    let (document, _) = received(&clinician, patient).await;
    let expected = ccda::Organisation {
        id: unique(facility.id),
        name: "Example Family Practice".to_owned(),
        phone: Some("+1 555 0111".to_owned()),
        address: Some(ccda::Address {
            line1: Some("9 Sample Road".to_owned()),
            city: Some("Testville".to_owned()),
            country: Some("US".to_owned()),
            ..ccda::Address::default()
        }),
    };
    assert_eq!(document.custodian, expected);

    let patient = patient_of_the_clinician(&demo).await;
    let (document, _) = received(&clinician, patient).await;
    let practice = demo.open().await.unwrap();
    let practice = practice
        .find::<openrunic_database::tables::practice::Organisation>(
            &openrunic_database::Filter::default().is("id", demo.practice),
        )
        .await
        .unwrap()
        .unwrap();
    let expected = ccda::Organisation {
        id: unique(demo.practice),
        name: practice.name,
        ..ccda::Organisation::default()
    };
    assert_eq!(document.custodian, expected);
    let issuer = document.patient.mrn.unwrap().root;
    assert_eq!(issuer, demo.practice.to_string());
}

/// Whoever asked for the document answers for it. The clinician whose notes it is made of has never seen it.
#[tokio::test]
async fn whoever_asked_for_it_is_its_author() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let filter = openrunic_database::Filter::default().is("id", clinician.user);
    let user = demo.rows::<User>(&filter).await.unwrap().pop().unwrap();
    let (document, _) = received(&clinician, patient).await;
    let expected = ccda::Author {
        id: unique(user.id),
        given_name: user.given_name,
        family_name: user.family_name,
        npi: user.npi,
    };
    assert!(expected.npi.is_some() && !expected.family_name.is_empty());
    assert_eq!(document.author, expected);

    let portal = demo.signed_in_as("patient-portal");
    let own = demo.principal("patient-portal").own_chart.unwrap();
    let (document, _) = received(&portal, own).await;
    let patient = &document.patient;
    assert_eq!(document.author.given_name, patient.given_name);
    assert_eq!(document.author.family_name, patient.family_name);

    let program = Principal {
        subject: "scheduler".to_owned(),
        name: Some("Night export".to_owned()),
        actor: Actor::Service,
        ..demo.principal("admin")
    };
    let (document, _) = received(&demo.signed_in(program), own).await;
    let expected = ccda::Author {
        id: Some(ccda::Id::unique("scheduler")),
        given_name: String::new(),
        family_name: "Night export".to_owned(),
        npi: None,
    };
    assert_eq!(document.author, expected);
}

/// All sections are in one place here, and each has its own permission everywhere else.
#[tokio::test]
async fn what_somebody_may_not_see_is_left_out_and_the_document_says_so() {
    let demo = demo().await;
    let patient = patient_of_the_clinician(&demo).await;
    let testberg = testberg(&demo).await;
    let report: DiagnosticReport = recorded(&demo, patient, report(), json!({})).await;
    demo.insert::<ResultObservation>(&analyte(&report))
        .await
        .unwrap();
    let ordered = json!({ "orderedById": testberg });
    recorded::<ServiceRequest>(&demo, patient, order(), ordered).await;
    recorded::<AllergyIntolerance>(&demo, patient, allergy(), json!({})).await;

    for (role, expected) in [
        ("clinician", &[][..]),
        ("admin", &[]),
        ("read-only", &[]),
        ("front-desk", &["results", "plan"]),
        ("biller", &["results", "plan"]),
        ("patient-portal", &["plan"]),
    ] {
        let mut principal = demo.principal(role);
        if role == "patient-portal" {
            principal.own_chart = Some(patient);
        } else {
            takes_care(&demo, principal.subject.parse().unwrap(), patient).await;
        }
        let person = demo.signed_in(principal);
        let answer = person.get(&path::chart_summary(patient)).await;
        let summary: ChartSummary = answer.json().unwrap();
        assert_eq!(summary.withheld, expected, "{role}");
        let import = ccda::read(&summary.document).unwrap();
        let document = import.document;
        let missing = |section: &str| expected.contains(&section);
        assert_eq!(document.results.is_empty(), missing("results"), "{role}");
        assert_eq!(document.plan.is_empty(), missing("plan"), "{role}");
        assert_eq!(document.allergies.len(), 1, "{role}");
        // An empty section says that there is nothing. This one must not.
        let says_so = summary.document.matches("nullFlavor=\"NI\"").count();
        assert!(says_so >= expected.len(), "{role}: {}", summary.document);

        let written = entries(&demo, "ccd.generated").await.pop().unwrap();
        assert_eq!(written.patient_id, Some(patient));
        assert_eq!(written.target_type, "Patient");
        assert_eq!(written.target_id, Some(patient.to_string()));
        let all = [
            "allergies",
            "medications",
            "problems",
            "results",
            "vitals",
            "immunisations",
            "encounters",
            "plan",
            "socialHistory",
        ];
        let sections: Vec<_> = all.into_iter().filter(|name| !missing(name)).collect();
        let mut metadata = json!({ "sections": sections });
        if !expected.is_empty() {
            metadata["withheld"] = json!(expected);
        }
        assert_eq!(noted(&written), metadata, "{role}");
    }
}

/// Two documents of one chart are two documents. With the same identifier a receiver would throw the newer
/// one away as one it has.
#[tokio::test]
async fn every_document_is_one_of_its_own() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let (first, _) = received(&clinician, patient).await;
    let (second, _) = received(&clinician, patient).await;
    assert!(first.id.is_some());
    assert_ne!(first.id, second.id);
    assert!(matches!(first.effective_at, Some(Timestamp::Instant(_))));
}
