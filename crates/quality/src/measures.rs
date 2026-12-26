//! The measures themselves.
//!
//! Each one is written against the published CMS specification and names the version it was written
//! against, because these change annually and a measure computed to last year's rules and labelled
//! with this year's is worse than no measure.

use crate::evaluate::{age_at, has_coded_event, most_recent};
use crate::measure::{CodedEvent, CriterionContext, CriterionResult, MeasureDefinition};

/// Every value set a measure here reads, by canonical URL. None is defined here.
///
/// The URLs are VSAC OIDs in canonical form, which is what the specifications cite, so a deployment
/// that has obtained the value sets can load them under the identifier the specification already gave
/// them.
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
        PALLIATIVE_CARE = "2.16.840.1.113883.3.600.1.1579";
        /// Hospice care.
        HOSPICE_CARE = "2.16.840.1.113883.3.526.3.1584";
    }
}
use value_sets as vs;

/// In scope: old enough and young enough on the day the period starts, which is what these
/// specifications say, alive through it, and seen during it.
///
/// Being alive is not administrative: a measure asking whether a patient's blood pressure was brought
/// under control during the year cannot sensibly be asked about somebody who died in March.
fn adult_up_to(oldest: i32, context: &CriterionContext<'_>) -> CriterionResult {
    let subject = context.subject;
    let Some(birth_date) = subject.birth_date else {
        return CriterionResult::Unknown;
    };
    let age = age_at(birth_date, context.period.start);
    let alive_through = subject
        .deceased_at
        .is_none_or(|died| died >= context.period.end);

    ((18..=oldest).contains(&age)
        && alive_through
        && has_coded_event(&subject.encounters, vs::OUTPATIENT_ENCOUNTER, context))
    .into()
}

/// Diagnosed at any point, not only during the period: these are chronic conditions, and a diagnosis
/// from three years ago still describes the patient in front of you.
fn ever_diagnosed(value_set_url: &str, context: &CriterionContext<'_>) -> bool {
    context
        .subject
        .conditions
        .iter()
        .any(|condition| (context.in_value_set)(value_set_url, condition))
}

/// Hospice and palliative care are on every one of these measures. A patient receiving comfort care
/// is not somebody whose blood pressure target the practice should be judged on, and a measure that
/// counted them would push a practice towards treating a number rather than a person.
fn comfort_care(context: &CriterionContext<'_>) -> bool {
    [vs::HOSPICE_CARE, vs::PALLIATIVE_CARE]
        .iter()
        .any(|url| has_coded_event(&context.subject.procedures, url, context))
}

fn latest_value(value_set_url: &str, context: &CriterionContext<'_>) -> Option<f64> {
    let in_set = |event: &CodedEvent| (context.in_value_set)(value_set_url, event);
    most_recent(&context.subject.observations, context.period, in_set).map(|found| found.value)
}

/// CMS165: Controlling High Blood Pressure.
///
/// Patients 18 to 85 with hypertension, whose most recent blood pressure during the period was under
/// 140/90. Higher is better.
///
/// Two things here are the classic ways to get this measure wrong.
///
/// The reading must be the MOST RECENT, not any reading: a patient controlled in March and
/// uncontrolled in November is not controlled, and taking the best reading of the year is how a
/// practice reports a number it has not earned.
///
/// A patient with no blood pressure recorded is `Unknown`, never `Met`.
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
    denominator: |context| ever_diagnosed(vs::HYPERTENSION, context).into(),
    denominator_exclusion: Some(|context| {
        (comfort_care(context)
            || ever_diagnosed(vs::PREGNANCY, context)
            || ever_diagnosed(vs::END_STAGE_RENAL_DISEASE, context))
        .into()
    }),
    denominator_exception: None,
    numerator: |context| {
        // Both halves are needed. A systolic of 128 with no diastolic recorded is not a controlled
        // blood pressure; it is half a blood pressure.
        match (
            latest_value(vs::SYSTOLIC_BLOOD_PRESSURE, context),
            latest_value(vs::DIASTOLIC_BLOOD_PRESSURE, context),
        ) {
            (Some(systolic), Some(diastolic)) => (systolic < 140.0 && diastolic < 90.0).into(),
            _ => CriterionResult::Unknown,
        }
    },
    unknown_counts_as_met: false,
};

/// CMS122: Diabetes, Haemoglobin A1c Poor Control (greater than 9%).
///
/// Patients 18 to 75 with diabetes whose most recent `HbA1c` during the period was above 9%. **Lower
/// is better**: this measure counts failures.
///
/// A patient with no `HbA1c` result counts IN the numerator by specification - that is, as poor
/// control. That is the opposite of the usual rule in this crate and it is deliberate in the
/// specification: a year with no test is a year of unmonitored diabetes. The numerator answers
/// `Unknown` and the measure sets `unknown_counts_as_met`, which is what also reports the patient as
/// untested.
pub const CMS122: MeasureDefinition = MeasureDefinition {
    id: "CMS122",
    title: "Diabetes: Haemoglobin A1c Poor Control (>9%)",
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
    denominator: |context| ever_diagnosed(vs::DIABETES, context).into(),
    denominator_exclusion: Some(|context| comfort_care(context).into()),
    denominator_exception: None,
    numerator: |context| {
        latest_value(vs::HBA1C_LABORATORY_TEST, context)
            .map_or(CriterionResult::Unknown, |percent| (percent > 9.0).into())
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
