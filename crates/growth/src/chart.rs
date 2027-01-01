//! The charts themselves, as the CDC published them.

use std::sync::LazyLock;

use crate::{Refusal, Sex, Standing, lms, lms::Lms};

/// One published chart, for both sexes.
#[derive(Debug, PartialEq)]
pub struct Chart {
    /// What the chart is called, so that a result read from it can be argued with.
    pub name: &'static str,
    /// The unit of what was measured.
    pub unit: &'static str,
    /// Where the numbers came from.
    pub source: &'static str,
    male: Vec<Row>,
    female: Vec<Row>,
}

/// The parameters at one age in months, or at one length in centimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Row {
    index: f64,
    lms: Lms,
}

/// One point on a line of a chart.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Point {
    /// The age in months, or the length in centimetres.
    pub index: f64,
    /// The measurement there, in the chart's unit.
    pub value: f64,
}

macro_rules! charts {
    ($($(#[$doc:meta])* $chart:ident = $name:literal, $unit:literal, $file:literal;)*) => {$(
        $(#[$doc])*
        pub static $chart: LazyLock<Chart> = LazyLock::new(|| Chart {
            name: $name,
            unit: $unit,
            source: concat!("https://www.cdc.gov/growthcharts/data/zscore/", $file),
            male: rows("1", include_str!(concat!("../reference/", $file))),
            female: rows("2", include_str!(concat!("../reference/", $file))),
        });
    )*};
}

charts! {
    /// Weight from birth to 36 months.
    WEIGHT_FOR_AGE_INFANT = "weightForAgeInfant", "kg", "wtageinf.csv";
    /// Length lying down, from birth to 35.5 months.
    LENGTH_FOR_AGE_INFANT = "lengthForAgeInfant", "cm", "lenageinf.csv";
    /// Head circumference from birth to 36 months.
    HEAD_CIRCUMFERENCE_FOR_AGE_INFANT = "headCircumferenceForAgeInfant", "cm", "hcageinf.csv";
    /// Weight against length: the one chart that does not go by age.
    WEIGHT_FOR_LENGTH_INFANT = "weightForLengthInfant", "kg", "wtleninf.csv";
    /// Weight from 2 to 20 years.
    WEIGHT_FOR_AGE = "weightForAge", "kg", "wtage.csv";
    /// Height standing, from 2 to 20 years.
    STATURE_FOR_AGE = "statureForAge", "cm", "statage.csv";
    /// Body mass index from 2 to 20 years.
    BMI_FOR_AGE = "bmiForAge", "kg/m2", "bmiagerev.csv";
}

/// One sex's rows of a file in the CDC's layout: the sex as 1 or 2, the age or length, then L, M and
/// S. A line of names is no row: every file starts with one, and two of the CDC's repeat it between
/// the boys and the girls. The CDC's own files go on with percentiles, which are there to check
/// against and not to look up.
fn rows(sex: &str, file: &str) -> Vec<Row> {
    file.lines()
        .filter_map(|line| line.strip_prefix(sex)?.strip_prefix(','))
        .filter_map(|line| {
            let mut numbers = line.split(',').map_while(|number| number.parse().ok());
            Some(Row {
                index: numbers.next()?,
                lms: Lms {
                    l: numbers.next()?,
                    m: numbers.next()?,
                    s: numbers.next()?,
                },
            })
        })
        .collect()
}

impl Chart {
    /// Where a measurement stands at an age in months, or at a length in centimetres.
    ///
    /// # Errors
    ///
    /// [`Refusal::OffTheChart`] outside what the chart describes. A percentile worked out past the
    /// end of a reference is not a cautious estimate; it is a number with nothing behind it, printed
    /// beside numbers that have. [`Refusal::NotAMeasurement`] for a value that is not a positive
    /// number, or so extreme that no score can be worked out.
    pub fn place(&'static self, sex: Sex, value: f64, index: f64) -> Result<Standing, Refusal> {
        let lms = self.at(sex, index).ok_or_else(|| Refusal::OffTheChart {
            chart: self.name,
            from: self.rows(sex).first().map_or(0.0, |row| row.index),
            to: self.rows(sex).last().map_or(0.0, |row| row.index),
            index,
        })?;
        // Rounding multiplies first, and the largest scores have no room for that.
        let z = lms
            .z(value)
            .filter(|z| round(*z, 4).is_finite())
            .ok_or(Refusal::NotAMeasurement)?;
        Ok(Standing {
            z: round(z, 4),
            percentile: round(lms::percentile_of(z), 1),
            median: round(lms.m, 4),
            chart: self,
        })
    }

    /// The parameters at an age or length, or nothing outside the chart.
    ///
    /// The rows are half a month or a month apart, and a child is measured on the day they are
    /// measured. Taking the nearest row would move a percentile by more than the error in the
    /// measurement, so what lies between two rows is read in proportion, as the CDC says to.
    #[must_use]
    pub fn at(&self, sex: Sex, index: f64) -> Option<Lms> {
        let rows = self.rows(sex);
        let (before, after) = rows.split_at(rows.partition_point(|row| row.index <= index));
        let low = before.last()?;
        let Some(high) = after.first() else {
            return (low.index == index).then_some(low.lms);
        };
        let share = (index - low.index) / (high.index - low.index);
        let between = |low: f64, high: f64| low + (high - low) * share;
        Some(Lms {
            l: between(low.lms.l, high.lms.l),
            m: between(low.lms.m, high.lms.m),
            s: between(low.lms.s, high.lms.s),
        })
    }

    /// The line for a percentile, with a point for each row of the chart.
    ///
    /// A single percentile tells a clinician where a child is. The line is what shows whether they
    /// are following it or crossing it, which is the question that matters.
    ///
    /// Nothing for a percentile that is not between 0 and 100, and for 0 and 100 themselves, which
    /// no measurement is at. A point the chart has no measurement for is left out, which happens
    /// only to lines above the 99.7th and below the 0.02nd.
    #[must_use]
    pub fn curve(&self, sex: Sex, percentile: f64) -> Option<Vec<Point>> {
        let z = lms::z_of(percentile)?;
        let points = self.rows(sex).iter().map(|row| Point {
            index: row.index,
            value: round(row.lms.value_at(z), 4),
        });
        Some(points.filter(|point| point.value.is_finite()).collect())
    }

    fn rows(&self, sex: Sex) -> &[Row] {
        match sex {
            Sex::Male => &self.male,
            Sex::Female => &self.female,
        }
    }
}

/// To a number of decimal places. Adding zero turns the negative zero a small number rounds to into
/// the ordinary one, which is the only one anybody expects to read.
fn round(value: f64, places: i32) -> f64 {
    let factor = 10_f64.powi(places);
    (value * factor).round() / factor + 0.0
}
