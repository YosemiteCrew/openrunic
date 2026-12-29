//! Growth percentiles, from the CDC 2000 growth charts.
//!
//! A number on its own says nothing about a child. Ten kilograms is a thriving one-year-old and a
//! four-year-old in trouble, and the only way to tell is against a reference, which is why a
//! paediatric chart without percentiles is a list of measurements nobody can act on.
//!
//! # Which charts these are, and which they are not
//!
//! The parameters are the CDC's own, from the files it publishes, and the tests hold them against
//! the percentiles it publishes beside them.
//!
//! The CDC itself recommends the WHO standards below 24 months, because they describe how breastfed
//! children in good conditions do grow, and not how a mixed American sample did. This crate uses the
//! CDC's charts from birth to 36 months there instead, and names the chart on every result, because
//! a percentile whose reference is not stated is one a clinician cannot weigh.
//!
//! # Between 24 and 36 months there are two charts
//!
//! The infant charts run to 36 months and the child charts start at 24, and they disagree by design.
//! The infant charts use length lying down and the child charts height standing, and a child measures
//! about a centimetre less standing up.
//!
//! Naming what was measured settles it for all but one. Length is taken lying down and is on the
//! infant chart wherever it is asked, stature is taken standing and is on the child chart, head
//! circumference is charted to 36 months, and body mass index is not used below 24. A weight is a
//! weight either way, so there the CDC's rule holds: the infant chart below 24 months and the child
//! chart from 24.

use std::fmt;

use serde::{Deserialize, Serialize};

pub mod chart;
pub mod lms;

pub use chart::{Chart, Point};

/// The month from which the child charts describe a measurement.
pub const CHILD_CHARTS_FROM_MONTHS: f64 = 24.0;

/// The last month the infant charts describe.
pub const INFANT_CHARTS_TO_MONTHS: f64 = 36.0;

/// What was measured, for the charts that go by age.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Measure {
    /// Weight in kilograms.
    WeightForAge,
    /// Length lying down, in centimetres.
    LengthForAge,
    /// Height standing, in centimetres.
    StatureForAge,
    /// Head circumference in centimetres.
    HeadCircumferenceForAge,
    /// Body mass index, in kilograms per square metre.
    BmiForAge,
}

impl fmt::Display for Measure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.serialize(f)
    }
}

/// Which of a chart's two halves to read. There is no default: charting a child against the other
/// one is wrong in a way that looks as if the child is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sex {
    /// The CDC's charts for boys.
    Male,
    /// The CDC's charts for girls.
    Female,
}

/// Where one measurement stands among children of the same sex and age.
///
/// There are two figures because they are for different jobs. The percentile is what a parent is
/// shown. The z-score is what a clinician follows, because percentiles run together at the ends: a
/// child at z -3.4 and one at z -5.1 are both at the 0th percentile, and one of the two is critical.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Standing {
    /// Standard deviations from the median, to four places.
    pub z: f64,
    /// From 0 to 100, to a tenth, which is finer than anybody reads off a chart.
    pub percentile: f64,
    /// The median at this age or length, for comparing with what was expected.
    pub median: f64,
    /// The chart it was read from.
    pub chart: &'static Chart,
}

/// Why a question has no answer. Never a number that is quietly wrong.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    /// The age or length is negative, or not a number.
    NoPosition {
        /// The name of the measure.
        measure: String,
        /// What was asked.
        index: f64,
    },
    /// The measurement is not a positive number, or so extreme that no score can be worked out.
    NotAMeasurement,
    /// There is no chart of this at that age. The sentence says what to measure instead.
    NotCharted(String),
    /// There is a chart, and it does not go that far.
    OffTheChart {
        /// Which chart.
        chart: &'static str,
        /// Where it starts.
        from: f64,
        /// Where it ends.
        to: f64,
        /// What was asked.
        index: f64,
    },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPosition { measure, index } => write!(
                f,
                "{measure} was asked at an index of {index}, which is not a position on a chart."
            ),
            Self::NotAMeasurement => f.write_str("A measurement must be a positive number."),
            Self::NotCharted(instead) => f.write_str(instead),
            Self::OffTheChart {
                chart,
                from,
                to,
                index,
            } => write!(
                f,
                "{chart} runs from {from} to {to}; this query asked for {index}."
            ),
        }
    }
}

impl std::error::Error for Refusal {}

/// The percentile and z-score of one measurement at an age in months.
///
/// The age is a real number and not a whole one. The charts have their rows in the middle of a
/// month, and at three months of age half a month is a sixth of a child's life.
///
/// # Errors
///
/// A [`Refusal`] for every question the charts cannot answer.
pub fn percentile_for(
    measure: Measure,
    sex: Sex,
    value: f64,
    age_months: f64,
) -> Result<Standing, Refusal> {
    check(|| measure.to_string(), value, age_months)?;
    chart_for(measure, age_months)?.place(sex, value, age_months)
}

/// The percentile and z-score of a weight in kilograms at a length in centimetres, whatever the age:
/// a nine-month-old and a fourteen-month-old of one length are held against the same line.
///
/// # Errors
///
/// A [`Refusal`] for every question the chart cannot answer.
pub fn weight_for_length(sex: Sex, weight_kg: f64, length_cm: f64) -> Result<Standing, Refusal> {
    check(|| "weight-for-length".to_owned(), weight_kg, length_cm)?;
    chart::WEIGHT_FOR_LENGTH_INFANT.place(sex, weight_kg, length_cm)
}

/// The chart a measure is on at an age, or which measurement to take instead: that is the only useful
/// thing to say to somebody holding a tape measure.
fn chart_for(measure: Measure, age_months: f64) -> Result<&'static Chart, Refusal> {
    let infant = age_months <= INFANT_CHARTS_TO_MONTHS;
    let child = age_months >= CHILD_CHARTS_FROM_MONTHS;
    let instead = match measure {
        Measure::WeightForAge if child => return Ok(&chart::WEIGHT_FOR_AGE),
        Measure::WeightForAge => return Ok(&chart::WEIGHT_FOR_AGE_INFANT),
        Measure::LengthForAge if infant => return Ok(&chart::LENGTH_FOR_AGE_INFANT),
        Measure::LengthForAge => format!(
            "Length is measured lying down and is charted to {INFANT_CHARTS_TO_MONTHS} months; at {age_months} months the standing measurement, stature-for-age, is the one to ask for."
        ),
        Measure::StatureForAge if child => return Ok(&chart::STATURE_FOR_AGE),
        Measure::StatureForAge => format!(
            "Stature is measured standing and is charted from {CHILD_CHARTS_FROM_MONTHS} months; at {age_months} months the recumbent measurement, length-for-age, is the one to ask for."
        ),
        Measure::HeadCircumferenceForAge if infant => {
            return Ok(&chart::HEAD_CIRCUMFERENCE_FOR_AGE_INFANT);
        }
        Measure::HeadCircumferenceForAge => format!(
            "Head circumference is charted to {INFANT_CHARTS_TO_MONTHS} months and not routinely past it; this query asked about {age_months} months."
        ),
        Measure::BmiForAge if child => return Ok(&chart::BMI_FOR_AGE),
        Measure::BmiForAge => format!(
            "BMI is charted from {CHILD_CHARTS_FROM_MONTHS} months; below that, weight-for-length is the measure that answers the same question."
        ),
    };
    Err(Refusal::NotCharted(instead))
}

fn check(measure: impl Fn() -> String, value: f64, index: f64) -> Result<(), Refusal> {
    if !(index.is_finite() && index >= 0.0) {
        return Err(Refusal::NoPosition {
            measure: measure(),
            index,
        });
    }
    if !lms::is_measurement(value) {
        return Err(Refusal::NotAMeasurement);
    }
    Ok(())
}
