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
        AllergyIntolerance, Condition, Encounter, Immunization, MedicationRequest,
        MedicationStatement, Observation,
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

/// The document as it goes out, with the tables that people read.
async fn written(person: &Person<'_>, patient: Uuid) -> String {
    let summary = person.get(&path::chart_summary(patient)).await;
    summary.json::<ChartSummary>().unwrap().document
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
        "severity": "SEVERE",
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

fn prescription(prescriber: Uuid) -> Value {
    json!({
        "prescriberId": prescriber,
        "rxnormCode": "855332",
        "display": "Warfarin 5 mg oral tablet",
        "sig": {},
        "sigText": "One tablet every evening",
        "quantity": 30,
        "quantityUnit": "tablet",
        "refills": 2,
        "status": "TRANSMITTED",
        "writtenAt": "2026-08-12T15:00:00.000Z",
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
        reaction: Some("Anaphylaxis (severe)".to_owned()),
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

/// What a practice has prescribed is often written down nowhere else. Without it the next prescriber reads that there is no
/// medicine.
#[tokio::test]
async fn what_the_practice_has_prescribed_is_among_the_medicines() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let testberg = testberg(&demo).await;
    let patient = patient_of_the_clinician(&demo).await;
    let row = prescription(testberg);
    let warfarin: MedicationRequest = recorded(&demo, patient, row.clone(), json!({})).await;
    let (document, _) = received(&clinician, patient).await;
    let expected = ccda::Medication {
        id: unique(warfarin.id),
        medication: CodedValue::coded("855332", ccda::RXNORM.oid, "Warfarin 5 mg oral tablet"),
        sig: Some("One tablet every evening".to_owned()),
        status: Status::Active,
        start: day("2026-08-12"),
        end: None,
    };
    assert_eq!(document.medications, [expected]);

    // One that is on the list as well is there once, in the words of the list.
    let taken = json!({ "rxnormCode": "855332", "display": "Warfarin" });
    recorded::<MedicationStatement>(&demo, patient, medicine(), taken).await;
    for status in [
        "DRAFT",
        "PENDED",
        "SIGNED",
        "TRANSMITTED",
        "ACTIVE",
        "ON_HOLD",
        "CANCELLED",
        "COMPLETED",
        "STOPPED",
        "ERROR",
    ] {
        let changes = json!({ "display": status, "status": status, "rxnormCode": null });
        recorded::<MedicationRequest>(&demo, patient, row.clone(), changes).await;
    }
    let (document, _) = received(&clinician, patient).await;
    let mut medicines: Vec<_> = document
        .medications
        .into_iter()
        .map(|medicine| (medicine.medication.display, medicine.status))
        .collect();
    medicines.sort_by(|one, other| one.0.cmp(&other.0));
    let expected = [
        ("ACTIVE", Status::Active),
        ("ON_HOLD", Status::Suspended),
        ("SIGNED", Status::Active),
        ("TRANSMITTED", Status::Active),
        ("Warfarin", Status::Active),
    ];
    assert_eq!(
        medicines,
        expected.map(|(name, status)| (name.to_owned(), status))
    );
}

/// A medicine that was stopped must not look like one that is taken, and one that they had in spring does not say that they
/// have none now.
#[tokio::test]
async fn what_the_list_says_since_a_medicine_was_prescribed_goes_out_in_its_place() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let testberg = testberg(&demo).await;
    let sent = json!({ "display": "Prescribed", "transmittedAt": "2026-08-12T15:05:00.000Z" });
    let (earlier, later) = ("2026-03-01T09:00:00.000Z", "2026-10-01T09:00:00.000Z");
    for (status, last_day, changed, expected) in [
        ("ACTIVE", None, earlier, vec![("Listed", Status::Active)]),
        ("STOPPED", None, later, vec![("Listed", Status::Aborted)]),
        ("ON_HOLD", None, later, vec![("Listed", Status::Suspended)]),
        ("NOT_TAKEN", None, later, vec![]),
        // It is the same course, also when it is over by now, and whoever reads the document sees that it is.
        (
            "ACTIVE",
            Some("2026-08-19"),
            later,
            vec![("Listed", Status::Completed)],
        ),
        (
            "ACTIVE",
            Some("2026-03-10"),
            earlier,
            vec![
                ("Listed", Status::Completed),
                ("Prescribed", Status::Active),
            ],
        ),
    ] {
        let patient = patient_of_the_clinician(&demo).await;
        recorded::<MedicationRequest>(&demo, patient, prescription(testberg), sent.clone()).await;
        let listed = json!({
            "rxnormCode": "855332", "display": "Listed", "status": status,
            "effectiveStart": null, "effectiveEnd": last_day,
            "updatedAt": changed,
        });
        recorded::<MedicationStatement>(&demo, patient, medicine(), listed).await;
        let (document, _) = received(&clinician, patient).await;
        let medicines = document.medications.iter();
        let medicines: Vec<_> = medicines
            .map(|medicine| (medicine.medication.display.as_str(), medicine.status))
            .collect();
        assert_eq!(medicines, expected, "{status} {last_day:?} {changed}");
    }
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

/// Of a vaccine that somebody had elsewhere often only the day is known, and it is kept as the beginning of that day in
/// UTC. With a time it would be the evening before to anybody in America.
#[tokio::test]
async fn a_vaccine_of_which_only_the_day_is_known_goes_out_with_that_day() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    for at in ["2025-03-10T00:00:00.000Z", "2025-03-09T08:15:00.000Z"] {
        let changes = json!({ "administeredAt": at });
        recorded::<Immunization>(&demo, patient, dose(), changes).await;
    }
    let (document, _) = received(&clinician, patient).await;
    let given: Vec<_> = document
        .immunisations
        .iter()
        .map(|dose| dose.administered_at)
        .collect();
    let only_the_day = day("2025-03-10").map(Timestamp::Date);
    assert_eq!(given, [only_the_day, moment("2025-03-09T08:15:00.000Z")]);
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

/// "Unable to assess" is about the next time. How bad the last one was somebody has seen, and there is no other place for it.
#[tokio::test]
async fn a_reaction_says_how_bad_it_was() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    for (number, (text, severity, expected)) in [
        (json!("Hives"), json!("MILD"), Some("Hives (mild)")),
        (
            json!("Wheezing"),
            json!("MODERATE"),
            Some("Wheezing (moderate)"),
        ),
        (
            json!("Anaphylaxis"),
            json!("SEVERE"),
            Some("Anaphylaxis (severe)"),
        ),
        (
            json!(null),
            json!("SEVERE"),
            Some("Reaction not described (severe)"),
        ),
        (
            json!("  "),
            json!("SEVERE"),
            Some("Reaction not described (severe)"),
        ),
        (json!("Hives"), json!(null), Some("Hives")),
        (json!(null), json!(null), None),
    ]
    .into_iter()
    .enumerate()
    {
        let substance = format!("Substance {number}");
        let changes =
            json!({ "substanceDisplay": substance, "reactionText": text, "severity": severity });
        recorded::<AllergyIntolerance>(&demo, patient, allergy(), changes).await;
        let (document, _) = received(&clinician, patient).await;
        let mut allergies = document.allergies.into_iter();
        let written = allergies.find(|allergy| allergy.substance.display == substance);
        assert_eq!(
            written.unwrap().reaction.as_deref(),
            expected,
            "{text} {severity}"
        );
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
        // A blank that somebody has copied along is in no list.
        (Some(" 7980\n"), Some("rxnorm "), Some(ccda::RXNORM.oid)),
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
            (Some(code), Some(system)) => CodedValue::coded(code.trim(), system, "Penicillin"),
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
        "reviewedAt": "2026-08-15T09:30:00.000Z",
        "reviewNote": "Tell them by phone.",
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
        "Note for the record: Tell them by phone. []",
    ];
    assert_eq!(measured, expected);
    let note = panel.observations.last().unwrap();
    assert_eq!(note.effective_at, moment("2026-08-15T09:30:00.000Z"));
}

/// The note was in the text of the report before, and so it was in the document of a patient as well.
#[tokio::test]
async fn patients_read_in_their_own_document_what_was_written_when_a_report_was_signed() {
    let demo = demo().await;
    let own = demo.principal("patient-portal").own_chart.unwrap();
    for (status, display) in [("FINAL", "Signed"), ("PRELIMINARY", "To come")] {
        let signed = json!({
            "display": display,
            "status": status,
            "reviewedAt": "2026-08-15T09:30:00.000Z",
            "reviewNote": "Tell them by phone.",
        });
        recorded::<DiagnosticReport>(&demo, own, report(), signed).await;
    }
    for reader in ["patient-portal", "clinician"] {
        let (document, _) = received(&demo.signed_in_as(reader), own).await;
        let panels = document.results.iter();
        let noted = panels.filter(|panel| {
            let mut said = panel.observations.iter();
            said.any(|one| one.value.as_deref() == Some("Tell them by phone."))
        });
        let noted: Vec<_> = noted.map(|panel| &*panel.panel.display).collect();
        assert_eq!(noted, ["Signed"], "{reader}");
    }
}

/// A potassium that is far too high is known before its report is final. The next clinician must not read that nothing was
/// measured, and nobody hands out a number that can still turn out differently.
#[tokio::test]
async fn what_is_not_final_yet_is_said_to_be_missing() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let said = async |patient: Uuid| {
        let answer = clinician.get(&path::chart_summary(patient)).await;
        let summary: ChartSummary = answer.json().unwrap();
        // That is no matter of what somebody may see.
        assert_eq!(summary.withheld, Vec::<String>::new());
        summary.document
    };
    let [none, not_all] = [
        "Not included in this summary.",
        "More is recorded than this summary includes.",
    ];
    let of_the_practice = |category| json!({ "category": category });
    let (laboratory, vitals) = (
        of_the_practice("LABORATORY"),
        of_the_practice("VITAL_SIGNS"),
    );
    let (habits, home) = (of_the_practice("SOCIAL_HISTORY"), of_the_practice("SDOH"));
    for (nothing, observed) in [
        ("No results recorded.", None),
        ("No results recorded.", Some(laboratory)),
        ("No vital signs recorded.", Some(vitals)),
        ("No social history recorded.", Some(habits)),
        ("No social history recorded.", Some(home)),
    ] {
        let record = async |patient, status: &str| {
            let status = json!({ "status": status });
            match &observed {
                None => drop(recorded::<DiagnosticReport>(&demo, patient, report(), status).await),
                Some(kind) => {
                    let row = with(observation(), kind.clone());
                    drop(recorded::<Observation>(&demo, patient, row, status).await);
                }
            }
        };
        // In these there is nothing yet, or nothing any more.
        let patient = patient_of_the_clinician(&demo).await;
        for status in ["REGISTERED", "CANCELLED", "ENTERED_IN_ERROR"] {
            record(patient, status).await;
        }
        let document = said(patient).await;
        assert!(document.contains(nothing), "{observed:?}");
        assert!(!document.contains(none), "{observed:?}");

        let waiting: &[&str] = match observed {
            None => &["PARTIAL", "PRELIMINARY"],
            Some(_) => &["PRELIMINARY"],
        };
        for status in waiting {
            let patient = patient_of_the_clinician(&demo).await;
            record(patient, status).await;
            let document = said(patient).await;
            assert!(!document.contains(nothing), "{status} {observed:?}");
            assert_eq!(document.matches(none).count(), 1, "{status} {observed:?}");
            // Beside one that is final it says that this is not all.
            record(patient, "FINAL").await;
            let document = said(patient).await;
            assert_eq!(
                document.matches(not_all).count(),
                1,
                "{status} {observed:?}"
            );
        }
    }

    // A single value of a final report can still be open.
    let patient = patient_of_the_clinician(&demo).await;
    let report: DiagnosticReport = recorded(&demo, patient, report(), json!({})).await;
    demo.insert::<ResultObservation>(&analyte(&report))
        .await
        .unwrap();
    assert!(!said(patient).await.contains(not_all));
    let open = with(
        analyte(&report),
        json!({ "sequence": 7, "status": "PRELIMINARY" }),
    );
    demo.insert::<ResultObservation>(&open).await.unwrap();
    assert!(said(patient).await.contains(not_all));

    // A patient does not read a result before it is final. The document that they take along says that there is more.
    let testina = demo.principal("patient-portal");
    let own = testina.own_chart.unwrap();
    let theirs = async || {
        let answer = demo
            .signed_in(testina.clone())
            .get(&path::chart_summary(own))
            .await;
        answer.json::<ChartSummary>().unwrap().document
    };
    assert!(!theirs().await.contains(not_all));
    let changes = json!({ "status": "PRELIMINARY", "display": "Potassium that is far too high" });
    recorded::<DiagnosticReport>(&demo, own, self::report(), changes).await;
    let document = theirs().await;
    assert_eq!(document.matches(not_all).count(), 1);
    assert!(!document.contains("Potassium that is far too high"));
}

/// A laboratory that can count no further writes "<20", and 20 beside it so that the value can be sorted. Nobody has
/// measured 20, and a receiver would put it on a graph.
#[tokio::test]
async fn words_beside_a_number_go_out_when_they_say_something_else() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let report: DiagnosticReport = recorded(&demo, patient, report(), json!({})).await;
    let cases = [
        // The number, the words, the code of the laboratory, and what of it is read as a value and as a unit.
        (20.0, "<20", "L", ("<20 mg/dL", None)),
        (500.0, ">500", "H", (">500 mg/dL", None)),
        (90.0, "\u{2265} 90", "H", ("\u{2265} 90 mg/dL", None)),
        (142.0, "haemolysed", "H", ("142 (haemolysed) mg/dL", None)),
        (
            5.0,
            "taken 5 minutes later",
            "N",
            ("5 (taken 5 minutes later) mg/dL", None),
        ),
        // These say the same, so it stays a quantity,
        (7.9, "7.90", "N", ("7.9", Some("mg/dL"))),
        (142.0, "142 mg/dL", "N", ("142", Some("mg/dL"))),
        (7.9, " ", "N", ("7.9", Some("mg/dL"))),
        // unless the code has the sign that nobody has written down,
        (600.0, " ", ">", (">600 mg/dL", None)),
        (
            600.0,
            "haemolysed",
            ">",
            ("600 (>600, haemolysed) mg/dL", None),
        ),
        // or the two contradict each other. Then nobody knows what was measured, and no program may read a number.
        (600.0, "<600", ">", ("600 (>600, <600) mg/dL", None)),
        (5.0, "<2", "N", ("5 (<2) mg/dL", None)),
    ];
    for (sequence, (number, words, code, _)) in cases.iter().enumerate() {
        let said = json!({
            "valueNumber": number, "valueText": words, "unit": "mg/dL", "interpretationCode": code,
        });
        let row = with(analyte(&report), json!({ "sequence": sequence }));
        let row = with(row, said.clone());
        demo.insert::<ResultObservation>(&row).await.unwrap();
        // The latest is the first.
        let at = format!("2026-08-13T09:{:02}:00.000Z", 59 - sequence);
        for category in ["VITAL_SIGNS", "SOCIAL_HISTORY"] {
            let changes = with(
                said.clone(),
                json!({ "category": category, "effectiveAt": at }),
            );
            recorded::<Observation>(&demo, patient, observation(), changes).await;
        }
    }
    let (document, _) = received(&clinician, patient).await;
    let found = |panels: &[ccda::Panel]| -> Vec<_> {
        let all = panels.iter().flat_map(|panel| panel.observations.clone());
        all.map(|one| (one.value.unwrap_or_default(), one.unit))
            .collect()
    };
    let expected = cases.map(|(.., (value, unit))| (value.to_owned(), unit.map(str::to_owned)));
    assert_eq!(found(&document.results), expected);
    // A vital sign is a number in the standard. So what is said about one stands behind its name, and those that
    // nobody has measured are only in the table that people read.
    let measured = document.vitals.iter().flat_map(|panel| &panel.observations);
    let measured: Vec<_> = measured
        .map(|one| (&*one.code.display, one.value.as_deref().unwrap_or_default()))
        .collect();
    let name = "Systolic blood pressure";
    assert_eq!(
        measured,
        [
            (&*format!("{name} (haemolysed)"), "142"),
            (&*format!("{name} (taken 5 minutes later)"), "5"),
            (name, "7.9"),
            (name, "142"),
            (name, "7.9"),
        ]
    );
    let units = found(&document.vitals).into_iter().map(|(_, unit)| unit);
    assert!(units.eq(vec![Some("mg/dL".to_owned()); 5]));
    let table = written(&clinician, patient).await;
    for (value, unit) in &expected {
        if unit.is_none() {
            let cell = value.replace('<', "&lt;").replace('>', "&gt;");
            assert!(table.contains(&cell), "{value}");
        }
    }
    // The unit of a habit is always in its words.
    let habits: Vec<_> = document
        .social_history
        .into_iter()
        .map(|habit| habit.value.display)
        .collect();
    let expected = expected.map(|(value, unit)| match unit {
        Some(unit) => format!("{value} {unit}"),
        None => value,
    });
    assert_eq!(habits, expected);
}

/// Somebody can have recorded as a code that the blood was haemolysed. Without it the receiver would rely on the number.
#[tokio::test]
async fn a_code_beside_a_number_goes_out_like_words() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let report: DiagnosticReport = recorded(&demo, patient, report(), json!({})).await;
    let coded = json!({ "valueNumber": 142, "valueCode": "HEM", "unit": "mg/dL" });
    let row = with(analyte(&report), coded.clone());
    demo.insert::<ResultObservation>(&row).await.unwrap();
    for category in ["VITAL_SIGNS", "SOCIAL_HISTORY"] {
        let changes = with(coded.clone(), json!({ "category": category }));
        recorded::<Observation>(&demo, patient, observation(), changes).await;
    }
    let (document, _) = received(&clinician, patient).await;
    let found = |panels: &[ccda::Panel]| -> Vec<_> {
        let all = panels.iter().flat_map(|panel| panel.observations.clone());
        all.map(|one| (one.code.display, one.value.unwrap_or_default()))
            .collect()
    };
    let expected = |name: &str, value: &str| vec![(name.to_owned(), value.to_owned())];
    assert_eq!(
        found(&document.results),
        expected("Glucose", "142 (HEM) mg/dL")
    );
    assert_eq!(
        found(&document.vitals),
        expected("Systolic blood pressure (HEM)", "142")
    );
    assert_eq!(document.social_history[0].value.display, "142 (HEM) mg/dL");
}

/// Another program can send a unit and a flag with a blank beside them. They are codes as well, and no list has those.
#[tokio::test]
async fn a_unit_and_a_flag_go_out_without_the_blanks_around_them() {
    let demo = demo().await;
    let clinician = demo.signed_in_as("clinician");
    let patient = patient_of_the_clinician(&demo).await;
    let report: DiagnosticReport = recorded(&demo, patient, report(), json!({})).await;
    let typed = json!({ "valueNumber": 7.9, "unit": " mmol/L", "interpretationCode": "H " });
    let row = with(analyte(&report), typed.clone());
    demo.insert::<ResultObservation>(&row).await.unwrap();
    recorded::<Observation>(&demo, patient, observation(), typed.clone()).await;
    let habit = with(typed, json!({ "category": "SOCIAL_HISTORY" }));
    recorded::<Observation>(&demo, patient, observation(), habit).await;
    // A code that is only a blank says nothing, and the laboratory has marked the value.
    let marked = json!({ "sequence": 2, "interpretationCode": " ", "abnormalFlag": "CRITICAL" });
    let row = with(analyte(&report), marked);
    demo.insert::<ResultObservation>(&row).await.unwrap();

    let (document, _) = received(&clinician, patient).await;
    let panels = document.results.iter().chain(&document.vitals);
    let measured = panels.flat_map(|panel| &panel.observations);
    let said = measured.map(|one| (one.unit.as_deref(), one.interpretation.as_deref()));
    let said: Vec<_> = said.collect();
    let high = (Some("mmol/L"), Some("H"));
    assert_eq!((said[0], said[2]), (high, high));
    assert_eq!(said[1].1, Some("AA"));
    assert_eq!(document.social_history[0].value.display, "7.9 mmol/L");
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
    let table = written(&clinician, patient).await;
    let import = ccda::read(&table).unwrap();
    let document = import.document;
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
    // A vital sign is a number in the standard, so one in words is only in the table that people read. Whoever receives it
    // is told that there is something to read.
    assert!(found(&document.vitals).is_empty());
    let [unread] = &import.rejections[..] else {
        panic!("{:?}", import.rejections);
    };
    assert_eq!(unread.section, "vitals");
    assert_eq!(unread.reason, ccda::RejectionReason::TextOnlySection);
    let row = table.split("Breathes without help").nth(1).unwrap();
    let row = row.split("</tr>").next().unwrap();
    assert!(row.contains(">No<"), "{row}");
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
        confidentiality: Some(ccda::Confidentiality::Normal),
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
