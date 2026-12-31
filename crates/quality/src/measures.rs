//! The measures themselves.
//!
//! Each one is written against the published CMS specification and names the version it was written
//! against, because these change annually and a measure computed to last year's rules and labelled
//! with this year's is worse than no measure. The README lists the published rules that are not
//! applied.

use std::collections::BTreeMap;

use jiff::SignedDuration;

use crate::evaluate::{age_at, has_coded_event};
use crate::measure::{CriterionContext, CriterionResult, MeasureDefinition, Reading};

/// Every value set a measure here reads, by canonical URL. None is defined here.
///
/// The URLs are VSAC OIDs in canonical form, which is what the specifications cite, so a deployment
/// that has obtained the value sets can load them under the identifier the specification already gave
/// them. The two of blood pressure are the exception: the specifications name a code for each half
/// instead of a set, so a deployment loads the code under the identifier here.
pub mod value_sets {
    macro_rules! vsac {
        ($($(#[$doc:meta])* $name:ident = $oid:literal;)*) => {
            $($(#[$doc])* pub const $name: &str = concat!("http://cts.nlm.nih.gov/fhir/ValueSet/", $oid);)*
        };
    }

    vsac! {
        /// Essential hypertension.
        HYPERTENSION = "2.16.840.1.113883.3.464.1003.104.12.1011";
        /// Diabetes.
        DIABETES = "2.16.840.1.113883.3.464.1003.103.12.1001";
        /// Systolic blood pressure.
        SYSTOLIC_BLOOD_PRESSURE = "2.16.840.1.113883.3.526.3.1032";
        /// Diastolic blood pressure.
        DIASTOLIC_BLOOD_PRESSURE = "2.16.840.1.113883.3.526.3.1033";
        /// Haemoglobin A1c laboratory test.
        HBA1C_LABORATORY_TEST = "2.16.840.1.113883.3.464.1003.198.12.1013";
        /// Outpatient encounter.
        OUTPATIENT_ENCOUNTER = "2.16.840.1.113883.3.464.1003.101.12.1001";
        /// Pregnancy.
        PREGNANCY = "2.16.840.1.113883.3.526.3.378";
        /// End-stage renal disease.
        END_STAGE_RENAL_DISEASE = "2.16.840.1.113883.3.526.3.353";
        /// Palliative care.
        PALLIATIVE_CARE = "2.16.840.1.113883.3.464.1003.198.12.1135";
        /// Hospice care.
        HOSPICE_CARE = "2.16.840.1.113883.3.526.3.1584";
    }
}
use value_sets as vs;

/// In scope: old enough and young enough on the last day of the period, which is what these
/// specifications say, alive through it, and seen during it.
///
/// Being alive is not administrative: a measure asking whether a patient's blood pressure was brought
/// under control during the year cannot sensibly be asked about somebody who died in March.
fn adult_up_to(oldest: i32, context: &CriterionContext<'_>) -> CriterionResult {
    let subject = context.subject;
    let Some(birth_date) = subject.birth_date else {
        return CriterionResult::Unknown;
    };
    // The period ends at the practice's midnight, and a date of birth has no time zone. Twelve hours
    // earlier is the last day of the period for every practice these measures are for, from Guam to
    // American Samoa.
    let end = context.period.end;
    let last_day = end
        .checked_sub(SignedDuration::from_hours(12))
        .unwrap_or(end);
    let age = age_at(birth_date, last_day);
    let alive_through = subject
        .deceased_at
        .is_none_or(|died| died >= context.period.end);

    ((18..=oldest).contains(&age)
        && alive_through
        && has_coded_event(&subject.encounters, vs::OUTPATIENT_ENCOUNTER, context))
    .into()
}

/// Diagnosed before the period ended, however long before: hypertension and diabetes are chronic, and
/// a diagnosis from three years ago still describes the patient in front of you. A pregnancy from
/// three years ago does not, and counts all the same, because a subject does not say when a condition
/// ended.
///
/// A later diagnosis does not count, or this year's would change last year's report.
fn already_diagnosed(value_set_url: &str, context: &CriterionContext<'_>) -> bool {
    context.subject.conditions.iter().any(|condition| {
        condition.at < context.period.end && (context.in_value_set)(value_set_url, condition)
    })
}

/// Hospice and palliative care are on every one of these measures. A patient receiving comfort care
/// is not somebody whose blood pressure target the practice should be judged on, and a measure that
/// counted them would push a practice towards treating a number rather than a person.
fn comfort_care(context: &CriterionContext<'_>) -> bool {
    [vs::HOSPICE_CARE, vs::PALLIATIVE_CARE]
        .iter()
        .any(|url| has_coded_event(&context.subject.procedures, url, context))
}

/// The readings of each day of the period on which there was a measurement, by the number of the day.
///
/// Days are counted from the instant the period starts, so a period that starts at the practice's
/// midnight has the practice's days. In summer they begin at one in the morning, when nobody is
/// measured.
///
/// A day on which no number came out is there, without a reading. A number in another unit is not one
/// to compare with a limit: 24 kPa are 180 mmHg.
fn by_day(
    value_set_url: &str,
    unit_of_the_limit: &[&str],
    context: &CriterionContext<'_>,
) -> BTreeMap<i64, Vec<Reading>> {
    let mut days = BTreeMap::<_, Vec<_>>::new();
    for measured in &context.subject.observations {
        let event = &measured.event;
        if context.period.contains(event.at) && (context.in_value_set)(value_set_url, event) {
            let day = (event.at - context.period.start).as_hours() / 24;
            let unit = measured.unit.as_deref();
            let has_it = unit.is_some_and(|unit| is_one_of(unit_of_the_limit, unit));
            let judged = |reading| if has_it { reading } else { Reading::Doubtful };
            days.entry(day)
                .or_default()
                .extend(measured.value.map(judged));
        }
    }
    days
}

/// Whether the lowest reading of a day is low enough. `None` when nobody can tell.
///
/// The specifications ask about a day rather than about one reading: a blood pressure taken again
/// because the first was high is one answer, and the lowest of the day is it. So one that is low enough
/// decides, and it takes all of them to say no.
fn is_low(readings: &[Reading], is_low_enough: impl Fn(Reading) -> Option<bool>) -> Option<bool> {
    let said: Vec<_> = readings.iter().copied().map(is_low_enough).collect();
    if said.contains(&Some(true)) {
        return Some(true);
    }
    (!said.is_empty() && !said.contains(&None)).then_some(false)
}

/// Whether a blood pressure is under its limit.
///
/// The specification takes no ranges and wants a distinct number for each half, so "<120" does not show
/// that a pressure is under control. ">200" shows that it is not.
fn is_under(limit: f64, pressure: Reading) -> Option<bool> {
    match pressure {
        Reading::Exactly(number) => Some(number < limit),
        Reading::AtLeast(least) | Reading::Above(least) if least >= limit => Some(false),
        _ => None,
    }
}

/// Whether an `HbA1c` is 9% or less.
///
/// The specification says nothing about ranges. One answers the question when there is no other answer
/// in it: ">14.0" is above 9%, "<4.0" is not, and ">8" can be either.
fn is_nine_or_less(percent: Reading) -> Option<bool> {
    const LIMIT: f64 = 9.0;
    match percent {
        Reading::Exactly(number) => Some(number <= LIMIT),
        Reading::Below(most) | Reading::AtMost(most) if most <= LIMIT => Some(true),
        Reading::AtLeast(least) if least > LIMIT => Some(false),
        Reading::Above(least) if least >= LIMIT => Some(false),
        _ => None,
    }
}

/// Millimetres of mercury: the code of UCUM, the one of older messages, and what people write.
const MMHG: &[&str] = &["mm[Hg]", "mm(Hg)", "mmHg"];

/// Per cent, and per cent of what the way laboratories write it.
const PER_CENT: &[&str] = &[
    "%",
    "percent",
    "% Hb",
    "% Hgb",
    "% A1c",
    "% HbA1c",
    "% NGSP",
    "% total Hb",
    "% total Hgb",
    "% of total Hb",
    "% of total Hgb",
];

/// Whether a unit is written in one of these ways.
///
/// Blanks and capital letters do not make another unit of it. Neither do words in braces at its end, of
/// which UCUM says that they mean nothing: `%{HemoglobinA1C}` is `%`. Everything else does, and `%/min` or
/// `mm[Hg]2` is a unit of something else. One that nobody has listed is not known to be the same.
fn is_one_of(spellings: &[&str], unit: &str) -> bool {
    let unit = unit.trim_end();
    let before_braces = unit
        .strip_suffix('}')
        .and_then(|rest| rest.rsplit_once('{'))
        .map_or(unit, |(before, _)| before);
    let signs = |text: &str| text.split_whitespace().collect::<String>();
    let unit = signs(before_braces);
    spellings
        .iter()
        .any(|spelling| signs(spelling).eq_ignore_ascii_case(&unit))
}

/// CMS165: Controlling High Blood Pressure.
///
/// Patients 18 to 85 with hypertension, whose most recent blood pressure during the period was under
/// 140/90. Higher is better.
///
/// Three things here are the classic ways to get this measure wrong.
///
/// The reading must be the MOST RECENT, not any reading: a patient controlled in March and
/// uncontrolled in November is not controlled, and taking the best reading of the year is how a
/// practice reports a number it has not earned.
///
/// It is the reading of a DAY: the most recent day with both a systolic and a diastolic, and the
/// lowest of each on it. A systolic from November and a diastolic from March are not a blood pressure
/// anybody had.
///
/// A patient with no blood pressure recorded is `Unknown`, never `Met`. Neither is one whose most recent
/// blood pressure leaves open what it was, whatever an earlier one says.
pub const CMS165: MeasureDefinition = MeasureDefinition {
    id: "CMS165",
    title: "Controlling High Blood Pressure",
    version: "2026",
    higher_is_better: true,
    value_sets: &[
        vs::HYPERTENSION,
        vs::SYSTOLIC_BLOOD_PRESSURE,
        vs::DIASTOLIC_BLOOD_PRESSURE,
        vs::OUTPATIENT_ENCOUNTER,
        vs::PREGNANCY,
        vs::END_STAGE_RENAL_DISEASE,
        vs::HOSPICE_CARE,
        vs::PALLIATIVE_CARE,
    ],
    initial_population: |context| adult_up_to(85, context),
    denominator: |context| already_diagnosed(vs::HYPERTENSION, context).into(),
    denominator_exclusion: Some(|context| {
        (comfort_care(context)
            || already_diagnosed(vs::PREGNANCY, context)
            || already_diagnosed(vs::END_STAGE_RENAL_DISEASE, context))
        .into()
    }),
    denominator_exception: None,
    numerator: |context| {
        // Both halves are needed. A systolic of 128 with no diastolic recorded is not a controlled
        // blood pressure; it is half a blood pressure. One that was refused is none at all.
        let [systolic, mut diastolic] = [vs::SYSTOLIC_BLOOD_PRESSURE, vs::DIASTOLIC_BLOOD_PRESSURE]
            .map(|half| {
                let mut days = by_day(half, MMHG, context);
                days.retain(|_, readings| !readings.is_empty());
                days
            });
        let mut days = systolic.into_iter().rev();
        let last = days.find_map(|(day, systolic)| Some((systolic, diastolic.remove(&day)?)));
        let (systolic, diastolic) = last.unwrap_or_default();
        match [
            is_low(&systolic, |pressure| is_under(140.0, pressure)),
            is_low(&diastolic, |pressure| is_under(90.0, pressure)),
        ] {
            [Some(true), Some(true)] => CriterionResult::Met,
            halves if halves.contains(&Some(false)) => CriterionResult::NotMet,
            _ => CriterionResult::Unknown,
        }
    },
    unknown_counts_as_met: false,
};

/// CMS122: Diabetes, Glycemic Status Assessment Greater Than 9%.
///
/// Patients 18 to 75 with diabetes whose most recent `HbA1c` during the period was above 9%, taking
/// the lowest of several on one day. **Lower is better**: this measure counts failures.
///
/// A patient with no `HbA1c` result counts IN the numerator by specification - that is, as poor
/// control. That is the opposite of the usual rule in this crate and it is deliberate in the
/// specification: a year with no test is a year of unmonitored diabetes. The numerator answers
/// `Unknown` and the measure sets `unknown_counts_as_met`, which is what also reports the patient as
/// untested. So it does when the most recent test has no result, or one that can be on either side of
/// 9%: the specification looks at that test and not at the one before it.
pub const CMS122: MeasureDefinition = MeasureDefinition {
    id: "CMS122",
    title: "Diabetes: Glycemic Status Assessment Greater Than 9%",
    version: "2026",
    higher_is_better: false,
    value_sets: &[
        vs::DIABETES,
        vs::HBA1C_LABORATORY_TEST,
        vs::OUTPATIENT_ENCOUNTER,
        vs::HOSPICE_CARE,
        vs::PALLIATIVE_CARE,
    ],
    initial_population: |context| adult_up_to(75, context),
    denominator: |context| already_diagnosed(vs::DIABETES, context).into(),
    denominator_exclusion: Some(|context| comfort_care(context).into()),
    denominator_exception: None,
    numerator: |context| {
        by_day(vs::HBA1C_LABORATORY_TEST, PER_CENT, context)
            .last_key_value()
            .and_then(|(_, results)| is_low(results, is_nine_or_less))
            .map_or(CriterionResult::Unknown, |is_low| (!is_low).into())
    },
    unknown_counts_as_met: true,
};

/// Every measure this build carries.
pub const MEASURES: &[MeasureDefinition] = &[CMS165, CMS122];

/// Looks a measure up by its CMS identifier.
#[must_use]
pub fn measure_by_id(id: &str) -> Option<&'static MeasureDefinition> {
    MEASURES.iter().find(|measure| measure.id == id)
}
