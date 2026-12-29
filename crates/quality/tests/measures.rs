//! Invented codes under `example.invalid`, and a value set map built here. No real value set is used,
//! and none could be: the code lists these measures reference are licensed content this project does
//! not redistribute. The measure logic is public, so the test supplies its own codes and its own
//! membership function, exactly as a deployment does.

use std::collections::HashSet;

use jiff::Timestamp;
use openrunic_quality::{
    CMS122, CMS165, CodedEvent, CriterionResult, EvaluateOptions, MEASURES, MeasureDefinition,
    MeasureReport, MeasureSubject, MeasureUnavailable, MeasurementPeriod, NumericEvent,
    Reading::{self, Above, AtLeast, AtMost, Below, Doubtful, Exactly},
    age_at, evaluate_measure, measure_by_id, value_sets as vs,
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

fn at(instant: &str) -> Timestamp {
    instant.parse().unwrap_or_default()
}

fn day(date: &str) -> Timestamp {
    at(&format!("{date}T00:00:00Z"))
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

/// What came out of a measurement, in the unit of its limit. `None` for one without a number.
fn measured(code: &str, value: impl Into<Option<Reading>>, instant: &str) -> NumericEvent {
    let unit = if code == "A1C" { "%" } else { "mm[Hg]" };
    NumericEvent {
        event: CodedEvent {
            at: at(instant),
            ..coded(code)
        },
        value: value.into(),
        unit: Some(unit.to_owned()),
    }
}

fn reading_at(code: &str, value: f64, instant: &str) -> NumericEvent {
    measured(code, Exactly(value), instant)
}

fn reading_on(code: &str, value: f64, date: &str) -> NumericEvent {
    reading_at(code, value, &format!("{date}T00:00:00Z"))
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
    period: MeasurementPeriod,
    loaded: &HashSet<String>,
) -> Result<MeasureReport, MeasureUnavailable> {
    let options = EvaluateOptions {
        in_value_set: &in_value_set,
        loaded_value_sets: loaded,
    };
    evaluate_measure(measure, subjects, period, &options)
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
    run_over(period(), measure, subjects)
}

fn run_over(
    period: MeasurementPeriod,
    measure: &MeasureDefinition,
    subjects: &[MeasureSubject],
) -> Option<Counts> {
    evaluate(measure, subjects, period, &all_loaded())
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
        evaluate(&CMS165, &[], period(), &all_loaded()),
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
        evaluate(&CMS165, &[hypertensive(vec![])], period(), &loaded),
        Err(MeasureUnavailable {
            measure_id: "CMS165".into(),
            missing_value_sets: vec![vs::PREGNANCY.into()],
        })
    );
    // It is not one of the lists the other measure reads.
    assert!(evaluate(&CMS122, &[], period(), &loaded).is_ok());
}

/// A deployment loads a value set under the identifier the 2026 specification gives it. A wrong digit
/// here is a measure it can never compute, or one that leaves out the wrong patients.
#[test]
fn names_every_value_set_by_its_canonical_url_and_declares_the_ones_it_reads() {
    let identifiers = |measure: &MeasureDefinition| -> Vec<_> {
        let within_vsac = "http://cts.nlm.nih.gov/fhir/ValueSet/2.16.840.1.113883.3.";
        let urls = measure.value_sets.iter();
        urls.filter_map(|url| url.strip_prefix(within_vsac))
            .collect()
    };

    assert_eq!(
        identifiers(&CMS165),
        [
            "464.1003.104.12.1011", // Essential Hypertension
            "526.3.1032",           // Two LOINC codes in the specification
            "526.3.1033",
            "464.1003.101.12.1001", // Office Visit
            "526.3.378",            // Pregnancy
            "526.3.353",            // End Stage Renal Disease
            "526.3.1584",           // Hospice Care Ambulatory
            "464.1003.198.12.1135", // Palliative Care Intervention
        ]
    );
    assert_eq!(
        identifiers(&CMS122),
        [
            "464.1003.103.12.1001", // Diabetes
            "464.1003.198.12.1013", // HbA1c Laboratory Test
            "464.1003.101.12.1001",
            "526.3.1584",
            "464.1003.198.12.1135",
        ]
    );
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
        vec![
            reading_on("SBP", 120.0, "2026-06-01"),
            reading_on("DBP", 76.0, "2026-06-02"),
        ],
    ] {
        assert_eq!(run(&CMS165, &[hypertensive(observations)]), one(0, 1));
    }
}

/// Controlled in March and uncontrolled in November is not controlled, and nothing guarantees a chart
/// is read in order.
#[test]
fn takes_the_most_recent_reading_whatever_order_the_chart_is_in() {
    let mut pressures = pressure_on(118.0, 74.0, "2026-03-01");
    pressures.extend(pressure_on(168.0, 98.0, "2026-11-01"));
    let mut tests = vec![
        reading_on("A1C", 12.0, "2026-02-01"),
        reading_on("A1C", 7.1, "2026-10-01"),
    ];

    for _ in ["as written", "the other way round"] {
        let hypertensive = hypertensive(pressures.clone());
        assert_eq!(run(&CMS165, &[hypertensive]), one(0, 0));
        let diabetic = patient(&["DM"], tests.clone());
        assert_eq!(run(&CMS122, &[diabetic]), one(0, 0));
        pressures.reverse();
        tests.reverse();
    }
}

/// A pressure that is high is taken again at the same visit. The specifications count the lowest
/// systolic and the lowest diastolic of the day, whichever cuff they came from and whichever was last.
#[test]
fn takes_the_lowest_reading_of_the_most_recent_day() {
    let mut pressures = pressure_on(118.0, 74.0, "2026-03-01");
    for (minute, systolic, diastolic) in [(10, 152.0, 94.0), (20, 138.0, 92.0), (30, 144.0, 88.0)] {
        let instant = format!("2026-11-01T09:{minute}:00Z");
        pressures.push(reading_at("SBP", systolic, &instant));
        pressures.push(reading_at("DBP", diastolic, &instant));
    }
    assert_eq!(run(&CMS165, &[hypertensive(pressures.clone())]), one(1, 0));

    // Low on another day does not help.
    pressures.extend(pressure_on(152.0, 94.0, "2026-11-02"));
    assert_eq!(run(&CMS165, &[hypertensive(pressures)]), one(0, 0));

    let tests = vec![
        reading_at("A1C", 8.9, "2026-11-01T09:00:00Z"),
        reading_at("A1C", 9.4, "2026-11-01T15:00:00Z"),
    ];
    assert_eq!(run(&CMS122, &[patient(&["DM"], tests)]), one(0, 0));
}

/// A systolic from November and a diastolic from March are not a blood pressure anybody had.
#[test]
fn takes_both_halves_of_a_blood_pressure_from_one_day() {
    for (march, controlled) in [(118.0, 1), (152.0, 0)] {
        let mut readings = pressure_on(march, 74.0, "2026-03-01");
        readings.push(reading_on("SBP", 130.0, "2026-11-01"));
        assert_eq!(
            run(&CMS165, &[hypertensive(readings)]),
            one(controlled, 0),
            "{march}"
        );
    }
}

/// A laboratory that can go no further says ">14.0". A range answers the question when all of it is on
/// one side of 9%, and the limit itself is not above 9%.
#[test]
fn counts_a_range_of_an_hba1c_only_when_it_leaves_one_answer() {
    let (good, poor, unknown) = ([0, 0], [1, 0], [1, 1]);
    for (reading, [numerator, unknown]) in [
        (Exactly(9.0), good),
        (Exactly(9.1), poor),
        (Below(4.0), good),
        (Below(9.0), good),
        (Below(9.1), unknown),
        (AtMost(9.0), good),
        (AtMost(9.1), unknown),
        (AtLeast(9.0), unknown),
        (AtLeast(9.1), poor),
        (Above(8.9), unknown),
        (Above(9.0), poor),
        (Above(14.0), poor),
        (Doubtful, unknown),
    ] {
        let test = vec![measured("A1C", reading, "2026-06-01T09:00:00Z")];
        assert_eq!(
            run(&CMS122, &[patient(&["DM"], test)]),
            one(numerator, unknown),
            "{reading:?}"
        );
    }
}

/// The specification takes no ranges for a blood pressure. One can still say that it is too high, and
/// one half that is too high is enough.
#[test]
fn never_takes_a_range_for_a_controlled_blood_pressure() {
    let (controlled, too_high, unknown) = ([1, 0], [0, 0], [0, 1]);
    for (systolic, diastolic, [numerator, unknown]) in [
        (Exactly(139.0), Exactly(89.0), controlled),
        (Below(100.0), Exactly(76.0), unknown),
        (AtMost(100.0), Exactly(76.0), unknown),
        (Exactly(120.0), Below(60.0), unknown),
        (Exactly(120.0), AtMost(60.0), unknown),
        (AtLeast(139.0), Exactly(76.0), unknown),
        (AtLeast(140.0), Exactly(76.0), too_high),
        (Above(139.0), Exactly(76.0), unknown),
        (Above(140.0), Exactly(76.0), too_high),
        (Exactly(120.0), AtLeast(89.0), unknown),
        (Exactly(120.0), Above(90.0), too_high),
        (Doubtful, Exactly(76.0), unknown),
        (Exactly(120.0), Doubtful, unknown),
        (Exactly(152.0), Doubtful, too_high),
        (Doubtful, Exactly(94.0), too_high),
    ] {
        let pressure = [("SBP", systolic), ("DBP", diastolic)];
        let pressure = pressure.map(|(half, value)| measured(half, value, "2026-06-01T09:00:00Z"));
        assert_eq!(
            run(&CMS165, &[hypertensive(pressure.into())]),
            one(numerator, unknown),
            "{systolic:?} over {diastolic:?}"
        );
    }
}

/// The lowest of a day decides. One reading that is low enough settles it, whatever the others leave
/// open. To say that none is, each of them has to say so. A line without a number says nothing.
#[test]
fn takes_the_lowest_reading_of_a_day_also_when_one_is_a_range() {
    let (good, poor, unknown) = ([0, 0], [1, 0], [1, 1]);
    for (first, second, [numerator, unknown]) in [
        (Some(Above(14.0)), Exactly(8.5), good),
        (Some(Above(14.0)), Exactly(9.5), poor),
        (Some(Above(8.0)), Exactly(9.5), unknown),
        (Some(Doubtful), Exactly(8.5), good),
        (Some(Doubtful), Exactly(9.5), unknown),
        (None, Exactly(8.5), good),
        (None, Exactly(9.5), poor),
    ] {
        let day = vec![
            measured("A1C", first, "2026-06-01T09:00:00Z"),
            measured("A1C", second, "2026-06-01T15:00:00Z"),
        ];
        assert_eq!(
            run(&CMS122, &[patient(&["DM"], day)]),
            one(numerator, unknown),
            "{first:?} and {second:?}"
        );
    }

    // It takes a number of its own to show a controlled pressure.
    for (first, second, [numerator, unknown]) in [
        (Above(200.0), Exactly(138.0), [1, 0]),
        (Below(120.0), Exactly(152.0), [0, 1]),
    ] {
        let day = vec![
            measured("SBP", first, "2026-06-01T09:00:00Z"),
            measured("SBP", second, "2026-06-01T09:10:00Z"),
            measured("DBP", Exactly(76.0), "2026-06-01T09:10:00Z"),
        ];
        assert_eq!(
            run(&CMS165, &[hypertensive(day)]),
            one(numerator, unknown),
            "{first:?} and {second:?}"
        );
    }
}

/// A good reading from March says nothing about one from November that nobody can read. Only a blood
/// pressure that was not taken at all is none.
#[test]
fn does_not_go_back_to_an_earlier_reading() {
    let november = "2026-11-01T09:00:00Z";
    for last in [None, Some(Doubtful), Some(Above(8.0))] {
        let tests = vec![
            reading_on("A1C", 7.1, "2026-03-01"),
            measured("A1C", last, november),
        ];
        assert_eq!(
            run(&CMS122, &[patient(&["DM"], tests)]),
            one(1, 1),
            "{last:?}"
        );
    }
    for (systolic, diastolic, [numerator, unknown]) in [
        (Some(Doubtful), Some(Exactly(80.0)), [0, 1]),
        (Some(Above(200.0)), Some(Exactly(80.0)), [0, 0]),
        (None, Some(Exactly(80.0)), [1, 0]),
        (Some(Exactly(152.0)), None, [1, 0]),
        (None, None, [1, 0]),
    ] {
        let mut readings = pressure_on(118.0, 74.0, "2026-03-01");
        readings.push(measured("SBP", systolic, november));
        readings.push(measured("DBP", diastolic, november));
        assert_eq!(
            run(&CMS165, &[hypertensive(readings)]),
            one(numerator, unknown),
            "{systolic:?} over {diastolic:?}"
        );
    }
}

/// 24 over 15 kPa is 180 over 112 mmHg, and 48 mmol/mol is 6.5%.
#[test]
fn compares_only_numbers_that_are_in_the_unit_of_the_limit() {
    let in_unit = |unit: Option<&str>, readings: Vec<NumericEvent>| -> Vec<NumericEvent> {
        let unit = unit.map(ToOwned::to_owned);
        let readings = readings.into_iter().map(|reading| NumericEvent {
            unit: unit.clone(),
            ..reading
        });
        readings.collect()
    };
    for (unit, [numerator, unknown]) in [
        (Some("mm[Hg]"), [1, 0]),
        (Some("mm(Hg)"), [1, 0]),
        (Some("mmHg"), [1, 0]),
        (Some(" MM Hg "), [1, 0]),
        (Some("mm[Hg]{sitting}"), [1, 0]),
        (Some("kPa"), [0, 1]),
        (Some("mm"), [0, 1]),
        (Some("cm[Hg]"), [0, 1]),
        (Some("mm[Hg]2"), [0, 1]),
        (Some("mm[Hg]/min"), [0, 1]),
        (Some("mm[Hg]{sitting}/min"), [0, 1]),
        (Some("10*mm[Hg]"), [0, 1]),
        (Some("{mm[Hg]}"), [0, 1]),
        (Some(""), [0, 1]),
        (None, [0, 1]),
    ] {
        let pressure = in_unit(unit, pressure(24.0, 15.0));
        assert_eq!(
            run(&CMS165, &[hypertensive(pressure)]),
            one(numerator, unknown),
            "{unit:?}"
        );
    }
    for (unit, [numerator, unknown]) in [
        (Some("%"), [1, 0]),
        (Some("%{HemoglobinA1C}"), [1, 0]),
        (Some("% of total Hgb"), [1, 0]),
        (Some("%HbA1c"), [1, 0]),
        (Some("Percent"), [1, 0]),
        (Some("mmol/mol"), [1, 1]),
        (Some("%/min"), [1, 1]),
        (Some("%2"), [1, 1]),
        (Some("10%"), [1, 1]),
        (Some("%{Hb}/{specimen}"), [1, 1]),
        (Some("% change"), [1, 1]),
        (Some("{%}"), [1, 1]),
        (Some(""), [1, 1]),
        (None, [1, 1]),
    ] {
        let test = in_unit(unit, a1c(48.0));
        assert_eq!(
            run(&CMS122, &[patient(&["DM"], test)]),
            one(numerator, unknown),
            "{unit:?}"
        );
    }
}

/// Midnight in Los Angeles is eight in the morning here. The period says so, and a birthday or an
/// afternoon's readings must not land on the wrong side of a day because of it.
#[test]
fn counts_days_from_the_midnight_the_period_starts_at() {
    let practice_year = MeasurementPeriod {
        start: at("2026-01-01T08:00:00Z"),
        end: at("2027-01-01T08:00:00Z"),
    };

    let afternoon = vec![
        reading_at("A1C", 8.9, "2026-06-01T23:50:00Z"),
        reading_at("A1C", 9.4, "2026-06-02T00:10:00Z"),
    ];
    assert_eq!(
        run_over(practice_year, &CMS122, &[patient(&["DM"], afternoon)]),
        one(0, 0)
    );

    // Eighteen on the first day of the next year.
    let too_young = MeasureSubject {
        birth_date: Some(day("2009-01-01")),
        ..patient(&["DM"], vec![])
    };
    assert_eq!(run_over(practice_year, &CMS122, &[too_young]), nobody());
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

    // Eighteen on the last day of the period, and a day short of it.
    assert!(in_population(&CMS165, born("2008-12-31")));
    assert!(!in_population(&CMS165, born("2009-01-01")));
    // Each measure has its own upper bound.
    assert!(in_population(&CMS165, born("1941-01-01")));
    assert!(!in_population(&CMS165, born("1940-12-31")));
    assert!(in_population(&CMS122, born("1951-01-01")));
    assert!(!in_population(&CMS122, born("1950-12-31")));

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

/// A year that is over keeps its number when somebody is diagnosed, or becomes pregnant, the year
/// after.
#[test]
fn leaves_out_a_diagnosis_made_after_the_period() {
    let diagnosed_on = |date| MeasureSubject {
        conditions: vec![coded_on("DM", date)],
        ..patient(&[], vec![])
    };
    assert_eq!(run(&CMS122, &[diagnosed_on("2026-12-31")]), one(1, 1));
    assert_eq!(
        run(&CMS122, &[diagnosed_on("2027-01-01")]),
        Some(Counts {
            population: 1,
            ..Counts::default()
        })
    );

    let pregnant_later = MeasureSubject {
        conditions: vec![coded("HTN"), coded_on("PREG", "2027-02-01")],
        ..patient(&[], pressure(120.0, 70.0))
    };
    assert_eq!(run(&CMS165, &[pregnant_later]), one(1, 0));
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

/// Both count against the practice, and it works on them in completely different ways.
#[test]
fn separates_a_patient_who_was_not_measured_from_one_whose_reading_was_bad() {
    let together = |numerator, rate| {
        Some(Counts {
            population: 2,
            denominator: 2,
            numerator,
            unknown: 1,
            rate: Some(rate),
            ..Counts::default()
        })
    };

    let hypertensive = [hypertensive(pressure(190.0, 120.0)), hypertensive(vec![])];
    assert_eq!(run(&CMS165, &hypertensive), together(0, 0.0));
    let diabetic = [patient(&["DM"], a1c(11.0)), patient(&["DM"], vec![])];
    assert_eq!(run(&CMS122, &diabetic), together(2, 1.0));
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
fn looks_a_measure_up_by_its_identifier() {
    let title = |id| measure_by_id(id).map(|measure| measure.title);

    assert_eq!(title("CMS165"), Some("Controlling High Blood Pressure"));
    assert_eq!(
        title("CMS122"),
        Some("Diabetes: Glycemic Status Assessment Greater Than 9%")
    );
    assert_eq!(title("CMS999"), None);
}
