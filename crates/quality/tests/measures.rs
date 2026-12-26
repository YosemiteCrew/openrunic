//! Invented codes under `example.invalid`, and a value set map built here. No real value set is used,
//! and none could be: the code lists these measures reference are licensed content this project does
//! not redistribute. The measure logic is public, so the test supplies its own codes and its own
//! membership function, exactly as a deployment does.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use openrunic_quality::{
    CMS122, CMS165, CodedEvent, CriterionResult, EvaluateOptions, MEASURES, MeasureDefinition,
    MeasureReport, MeasureSubject, MeasureUnavailable, MeasurementPeriod, NumericEvent, age_at,
    evaluate_measure, measure_by_id, most_recent, value_sets as vs,
};

const SYSTEM: &str = "http://example.invalid/codes";

/// Each canonical URL and the invented code standing in for it, by name rather than by position.
const CODES: [(&str, &str); 10] = [
    (vs::HYPERTENSION, "HTN"),
    (vs::DIABETES, "DM"),
    (vs::SYSTOLIC_BLOOD_PRESSURE, "SBP"),
    (vs::DIASTOLIC_BLOOD_PRESSURE, "DBP"),
    (vs::HBA1C_LABORATORY_TEST, "A1C"),
    (vs::OUTPATIENT_ENCOUNTER, "VISIT"),
    (vs::PREGNANCY, "PREG"),
    (vs::END_STAGE_RENAL_DISEASE, "ESRD"),
    (vs::PALLIATIVE_CARE, "PALL"),
    (vs::HOSPICE_CARE, "HOSP"),
];

fn in_value_set(url: &str, event: &CodedEvent) -> bool {
    event.system == SYSTEM && CODES.contains(&(url, event.code.as_str()))
}

fn day(date: &str) -> DateTime<Utc> {
    format!("{date}T00:00:00Z").parse().unwrap_or_default()
}

fn period() -> MeasurementPeriod {
    MeasurementPeriod {
        start: day("2026-01-01"),
        end: day("2027-01-01"),
    }
}

fn coded_on(code: &str, date: &str) -> CodedEvent {
    CodedEvent {
        system: SYSTEM.into(),
        code: code.into(),
        at: day(date),
    }
}

fn coded(code: &str) -> CodedEvent {
    coded_on(code, "2026-06-01")
}

fn reading_on(code: &str, value: f64, date: &str) -> NumericEvent {
    NumericEvent {
        event: coded_on(code, date),
        value,
        unit: None,
    }
}

fn pressure_on(systolic: f64, diastolic: f64, date: &str) -> Vec<NumericEvent> {
    vec![
        reading_on("SBP", systolic, date),
        reading_on("DBP", diastolic, date),
    ]
}

fn pressure(systolic: f64, diastolic: f64) -> Vec<NumericEvent> {
    pressure_on(systolic, diastolic, "2026-06-01")
}

fn a1c(value: f64) -> Vec<NumericEvent> {
    vec![reading_on("A1C", value, "2026-06-01")]
}

fn patient(conditions: &[&str], observations: Vec<NumericEvent>) -> MeasureSubject {
    MeasureSubject {
        patient_id: "p1".into(),
        birth_date: Some(day("1975-03-02")),
        deceased_at: None,
        conditions: conditions.iter().map(|code| coded(code)).collect(),
        encounters: vec![coded("VISIT")],
        observations,
        procedures: vec![],
        immunisations: vec![],
        medications: vec![],
    }
}

fn hypertensive(observations: Vec<NumericEvent>) -> MeasureSubject {
    patient(&["HTN"], observations)
}

fn all_loaded() -> HashSet<String> {
    CODES.iter().map(|(url, _)| (*url).to_owned()).collect()
}

fn evaluate(
    measure: &MeasureDefinition,
    subjects: &[MeasureSubject],
    loaded: &HashSet<String>,
) -> Result<MeasureReport, MeasureUnavailable> {
    let options = EvaluateOptions {
        in_value_set: &in_value_set,
        loaded_value_sets: loaded,
    };
    evaluate_measure(measure, subjects, period(), &options)
}

/// Every count, in the order a report lists them, and the rate.
#[derive(Debug, Default, PartialEq)]
struct Counts {
    population: u32,
    denominator: u32,
    excluded: u32,
    excepted: u32,
    numerator: u32,
    unknown: u32,
    rate: Option<f64>,
}

fn run(measure: &MeasureDefinition, subjects: &[MeasureSubject]) -> Option<Counts> {
    evaluate(measure, subjects, &all_loaded())
        .ok()
        .map(|report| Counts {
            population: report.initial_population,
            denominator: report.denominator,
            excluded: report.denominator_exclusion,
            excepted: report.denominator_exception,
            numerator: report.numerator,
            unknown: report.numerator_unknown,
            rate: report.performance_rate,
        })
}

/// One patient, counted all the way to the numerator question.
fn one(numerator: u32, unknown: u32) -> Option<Counts> {
    Some(Counts {
        population: 1,
        denominator: 1,
        numerator,
        unknown,
        rate: Some(f64::from(numerator)),
        ..Counts::default()
    })
}

fn nobody() -> Option<Counts> {
    Some(Counts::default())
}

#[test]
fn carries_what_it_was_computed_to() {
    // These change annually. A measure computed to last year's rules and labelled with this year's is
    // worse than no measure.
    assert_eq!(
        evaluate(&CMS165, &[], &all_loaded()),
        Ok(MeasureReport {
            measure_id: "CMS165".into(),
            title: "Controlling High Blood Pressure".into(),
            version: "2026".into(),
            period: period(),
            higher_is_better: true,
            initial_population: 0,
            denominator: 0,
            denominator_exclusion: 0,
            denominator_exception: 0,
            numerator: 0,
            numerator_unknown: 0,
            // Zero would say the practice failed every patient it had, when it had none.
            performance_rate: None,
        })
    );
}

/// A denominator built from half a value set is a smaller, wronger denominator, and it looks exactly
/// like a real one.
#[test]
fn refuses_to_compute_from_code_lists_it_does_not_have_and_names_them() {
    let mut loaded = all_loaded();
    loaded.remove(vs::PREGNANCY);

    assert_eq!(
        evaluate(&CMS165, &[hypertensive(vec![])], &loaded),
        Err(MeasureUnavailable {
            measure_id: "CMS165".into(),
            missing_value_sets: vec![vs::PREGNANCY.into()],
        })
    );
    // It is not one of the lists the other measure reads.
    assert!(evaluate(&CMS122, &[], &loaded).is_ok());
}

#[test]
fn names_every_value_set_by_its_canonical_url_and_declares_the_ones_it_reads() {
    for measure in MEASURES {
        for url in measure.value_sets {
            assert!(url.starts_with("http://cts.nlm.nih.gov/fhir/ValueSet/2.16.840."));
            assert!(CODES.iter().any(|(known, _)| known == url));
        }
    }
    assert_eq!(CMS165.value_sets.len(), 8);
    assert_eq!(CMS122.value_sets.len(), 5);
}

/// The specification says under 140 and under 90, so 140/89 is not controlled. An inclusive
/// comparison passes a patient the measure fails.
#[test]
fn reads_the_blood_pressure_threshold_as_strictly_under() {
    for (systolic, diastolic, controlled) in [
        (128.0, 78.0, 1),
        (139.0, 89.0, 1),
        (140.0, 89.0, 0),
        (139.0, 90.0, 0),
        (152.0, 94.0, 0),
    ] {
        let subjects = [hypertensive(pressure(systolic, diastolic))];
        assert_eq!(
            run(&CMS165, &subjects),
            one(controlled, 0),
            "{systolic}/{diastolic}"
        );
    }
}

/// Written as "systolic is not above 139", a missing reading passes, the rate rises, and nothing
/// reports that it was never measured. Half a blood pressure is not one either.
#[test]
fn never_counts_a_patient_with_no_complete_reading_as_controlled() {
    let half = |code| vec![reading_on(code, 60.0, "2026-06-01")];

    for observations in [
        vec![],
        half("SBP"),
        half("DBP"),
        pressure_on(120.0, 76.0, "2025-06-01"),
        pressure_on(120.0, 76.0, "2027-01-01"),
    ] {
        assert_eq!(run(&CMS165, &[hypertensive(observations)]), one(0, 1));
    }
}

/// Controlled in March and uncontrolled in November is not controlled, and nothing guarantees a chart
/// is read in order.
#[test]
fn takes_the_most_recent_reading_whatever_order_the_chart_is_in() {
    let mut readings = pressure_on(118.0, 74.0, "2026-03-01");
    readings.extend(pressure_on(168.0, 98.0, "2026-11-01"));
    assert_eq!(run(&CMS165, &[hypertensive(readings.clone())]), one(0, 0));

    readings.reverse();
    assert_eq!(run(&CMS165, &[hypertensive(readings)]), one(0, 0));
}

#[test]
fn places_a_patient_in_the_population_by_age_visit_and_being_alive() {
    let born = |date| MeasureSubject {
        birth_date: Some(day(date)),
        ..patient(&["HTN", "DM"], vec![])
    };
    let died = |date| MeasureSubject {
        deceased_at: Some(day(date)),
        ..patient(&["HTN"], vec![])
    };
    let in_population = |measure, subject| run(measure, &[subject]) != nobody();

    // Eighteen on the day the period starts, and a day short of it.
    assert!(in_population(&CMS165, born("2008-01-01")));
    assert!(!in_population(&CMS165, born("2008-01-02")));
    // Each measure has its own upper bound.
    assert!(in_population(&CMS165, born("1940-01-02")));
    assert!(!in_population(&CMS165, born("1940-01-01")));
    assert!(in_population(&CMS122, born("1950-01-02")));
    assert!(!in_population(&CMS122, born("1950-01-01")));

    // A measure asking whether a year's blood pressure was brought under control cannot sensibly be
    // asked about somebody who died in March.
    assert!(!in_population(&CMS165, died("2026-03-01")));
    assert!(in_population(&CMS165, died("2027-01-01")));

    let unseen = MeasureSubject {
        encounters: vec![coded_on("VISIT", "2025-12-31")],
        ..patient(&["HTN"], vec![])
    };
    assert!(!in_population(&CMS165, unseen));
}

/// Every one of these measures has an age band. A patient with no date of birth cannot be placed in
/// one, and guessing would put somebody in a population the measure was never about.
#[test]
fn leaves_a_patient_with_no_birth_date_out() {
    let unknown = MeasureSubject {
        birth_date: None,
        ..patient(&["HTN", "DM"], vec![])
    };

    for measure in MEASURES {
        assert_eq!(run(measure, std::slice::from_ref(&unknown)), nobody());
    }
}

#[test]
fn counts_a_patient_without_the_diagnosis_in_the_population_only() {
    let expected = Some(Counts {
        population: 1,
        ..Counts::default()
    });

    assert_eq!(
        run(&CMS165, &[patient(&["DM"], pressure(120.0, 70.0))]),
        expected
    );
    assert_eq!(run(&CMS122, &[patient(&["HTN"], a1c(12.0))]), expected);
}

/// Chronic. Requiring a diagnosis inside the period would empty the denominator of exactly the
/// patients the measure is about.
#[test]
fn keeps_a_diagnosis_made_before_the_period() {
    let long_standing = MeasureSubject {
        conditions: vec![coded_on("HTN", "2019-04-02")],
        ..patient(&[], pressure(120.0, 70.0))
    };

    assert_eq!(run(&CMS165, &[long_standing]), one(1, 0));
}

/// Removed from the denominator, not counted as a failure.
#[test]
fn excludes_patients_the_measure_was_never_about() {
    let excluded = Some(Counts {
        population: 1,
        denominator: 1,
        excluded: 1,
        ..Counts::default()
    });
    let receiving = |care, diagnosis, date| MeasureSubject {
        procedures: vec![coded_on(care, date)],
        ..patient(&[diagnosis], pressure(180.0, 110.0))
    };

    for condition in ["PREG", "ESRD"] {
        let subject = patient(&["HTN", condition], pressure(180.0, 110.0));
        assert_eq!(run(&CMS165, &[subject]), excluded, "{condition}");
    }
    for care in ["HOSP", "PALL"] {
        assert_eq!(
            run(&CMS165, &[receiving(care, "HTN", "2026-06-01")]),
            excluded,
            "{care}"
        );
        assert_eq!(
            run(&CMS122, &[receiving(care, "DM", "2026-06-01")]),
            excluded,
            "{care}"
        );
    }
    let year_before = "2025-06-01";
    assert_eq!(
        run(&CMS165, &[receiving("HOSP", "HTN", year_before)]),
        one(0, 0)
    );
}

/// An inverse measure: it counts failures. A year with no test is a year of unmonitored diabetes, so
/// an untested patient counts as poor control, and is reported as untested too. One of those means
/// change a treatment; the other means order a test.
#[test]
fn counts_poor_diabetes_control_and_untested_patients_and_tells_them_apart() {
    assert_eq!(run(&CMS122, &[patient(&["DM"], a1c(10.4))]), one(1, 0));
    assert_eq!(run(&CMS122, &[patient(&["DM"], a1c(9.0))]), one(0, 0));
    assert_eq!(run(&CMS122, &[patient(&["DM"], vec![])]), one(1, 1));
    assert_eq!(
        [CMS122.higher_is_better, CMS165.higher_is_better],
        [false, true]
    );
}

/// Subtracting from the numerator moves the rate in the flattering direction, which is how it
/// survives review.
#[test]
fn subtracts_exclusions_from_the_denominator() {
    let subjects = [
        hypertensive(pressure(120.0, 70.0)),
        hypertensive(pressure(190.0, 120.0)),
        patient(&["HTN", "PREG"], pressure(120.0, 70.0)),
    ];

    assert_eq!(
        run(&CMS165, &subjects),
        Some(Counts {
            population: 3,
            denominator: 3,
            excluded: 1,
            numerator: 1,
            rate: Some(0.5),
            ..Counts::default()
        })
    );
}

/// Neither shipped measure has an exception, and the evaluator has to handle them anyway: it is a
/// documented clinical reason not to act, reported separately from an exclusion because they mean
/// different things.
#[test]
fn reports_an_exception_apart_from_an_exclusion() {
    let with_exception = MeasureDefinition {
        denominator_exception: Some(|context| {
            let refused = |medication: &CodedEvent| medication.code == "REFUSED";
            CriterionResult::from(context.subject.medications.iter().any(refused))
        }),
        ..CMS165
    };
    let refused = MeasureSubject {
        medications: vec![coded("REFUSED")],
        ..hypertensive(pressure(190.0, 120.0))
    };

    assert_eq!(
        run(
            &with_exception,
            &[refused, hypertensive(pressure(120.0, 70.0))]
        ),
        Some(Counts {
            population: 2,
            denominator: 2,
            excepted: 1,
            numerator: 1,
            rate: Some(1.0),
            ..Counts::default()
        })
    );
}

#[test]
fn counts_age_the_way_an_age_is_spoken() {
    let born = day("1975-03-02");

    assert_eq!(age_at(born, day("2026-03-01")), 50);
    assert_eq!(age_at(born, day("2026-03-02")), 51);
    assert_eq!(age_at(born, day("2026-02-28")), 50);
    assert_eq!(age_at(born, day("2026-04-01")), 51);
}

#[test]
fn treats_the_end_of_the_period_as_exclusive() {
    let period = period();
    assert!(period.contains(period.start));
    assert!(!period.contains(period.end));
}

#[test]
fn takes_the_first_listed_of_two_events_at_the_same_instant() {
    let readings = [
        reading_on("SBP", 1.0, "2026-06-01"),
        reading_on("SBP", 2.0, "2026-06-01"),
    ];

    assert_eq!(most_recent(&readings, period(), |_| true), readings.first());
    assert_eq!(most_recent::<NumericEvent>(&[], period(), |_| true), None);

    // Any coded event will do, not only a reading.
    let visits = [
        coded_on("VISIT", "2026-02-01"),
        coded_on("VISIT", "2026-05-01"),
    ];
    assert_eq!(most_recent(&visits, period(), |_| true), visits.last());
}

#[test]
fn looks_a_measure_up_by_its_identifier() {
    let title = |id| measure_by_id(id).map(|measure| measure.title);

    assert_eq!(title("CMS165"), Some("Controlling High Blood Pressure"));
    assert_eq!(
        title("CMS122"),
        Some("Diabetes: Haemoglobin A1c Poor Control (>9%)")
    );
    assert_eq!(title("CMS999"), None);
}
