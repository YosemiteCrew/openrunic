//! Scoring a quality measure into MIPS points.
//!
//! A measure's performance rate becomes points by where it falls against a benchmark: a table of
//! decile boundaries CMS publishes per measure, per collection type, per year. Rate in, points out.
//!
//! # Benchmarks are supplied, not shipped
//!
//! They change every year and they are specific to a collection type. A build that carried last year's
//! benchmarks would score this year's care against them and produce a number that looks exactly like a
//! real one. So a benchmark is data the deployment supplies, and a measure with no benchmark scores as
//! unbenchmarked rather than as zero.
//!
//! That distinction is the whole point of this module. Zero points is a practice that performed badly.
//! No benchmark is a practice nobody has scored, and reporting the second as the first is a number
//! somebody would act on.

use openrunic_quality::MeasureReport;

/// Decile boundaries for one measure.
///
/// Nine numbers describe ten deciles. CMS publishes them as the lower bound of deciles 2 through 10,
/// and that is what this holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Benchmark {
    /// The measure they are for.
    pub measure_id: String,
    /// The performance year they are for.
    pub year: u16,
    /// Rates between 0 and 1. Ascending for a measure where higher is better, and DESCENDING for an
    /// inverse one, because CMS publishes them in the direction of improving performance rather than
    /// of increasing value. [`benchmark_problems`] checks the direction against the measure rather
    /// than assuming it.
    pub deciles: Vec<f64>,
}

/// Why a measure earned no points without having failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityUnscored {
    /// Nobody has supplied a benchmark: obtain one.
    NoBenchmark,
    /// The measure had nobody to report on.
    NoRate,
    /// Too few patients for the rate to mean anything.
    BelowCaseMinimum,
}

/// What a measure is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityOutcome {
    /// It was scored.
    Scored {
        /// Which decile the rate fell in, 1 to 10.
        decile: u8,
        /// The decile, and at least 3 up to the performance year 2022. The fraction of a point CMS
        /// adds within a decile is not computed.
        points: u8,
    },
    /// It was not, and this is why.
    Unscored(QualityUnscored),
}

/// One measure's score.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityScore {
    /// The measure.
    pub measure_id: String,
    /// What it earned.
    pub outcome: QualityOutcome,
}

/// The smallest denominator CMS will score a measure on.
///
/// Below it a rate is noise: one patient in a denominator of three moves the number by 33 points.
pub const CASE_MINIMUM: u32 = 20;

/// The points a reported measure cannot go below, once it is scored at all. CMS took the floor of
/// three away for the performance year 2023.
const fn floor_points(year: u16) -> u8 {
    if year < 2023 { 3 } else { 1 }
}

/// Checks a benchmark before it is used, and returns everything wrong with it, so a settings screen
/// can list every problem in one pass.
#[must_use]
pub fn benchmark_problems(benchmark: &Benchmark, higher_is_better: bool) -> Vec<&'static str> {
    let deciles = &benchmark.deciles;
    let mut problems = Vec::new();

    if deciles.len() != 9 {
        problems
            .push("A benchmark needs exactly nine decile boundaries, for deciles 2 through 10.");
    }
    if deciles.iter().any(|value| !(0.0..=1.0).contains(value)) {
        problems.push("Every decile boundary is a rate between 0 and 1.");
    }
    // Direction is checked rather than assumed. A benchmark loaded in the wrong order scores every
    // practice backwards: the best performers get the fewest points and the worst get ten, and nothing
    // about the output looks wrong.
    if higher_is_better && !deciles.is_sorted() {
        problems.push("Decile boundaries must ascend for a measure where a higher rate is better.");
    }
    if !higher_is_better && !deciles.iter().rev().is_sorted() {
        problems.push(
            "Decile boundaries must descend for an inverse measure, where a lower rate is better.",
        );
    }
    problems
}

/// Which decile a rate falls in, 1 to 10.
///
/// The boundaries are lower bounds of deciles 2 through 10, so a rate at or above the first boundary
/// is at least decile 2. For an inverse measure the comparison flips, because a lower rate is the
/// better one.
fn decile_of(rate: f64, benchmark: &Benchmark, higher_is_better: bool) -> u8 {
    let cleared = |boundary: &&f64| {
        if higher_is_better {
            rate >= **boundary
        } else {
            rate <= **boundary
        }
    };
    benchmark
        .deciles
        .iter()
        .filter(cleared)
        .fold(1, |decile: u8, _| decile.saturating_add(1))
}

/// Scores one measure report.
#[must_use]
pub fn score_quality_measure(
    report: &MeasureReport,
    benchmark: Option<&Benchmark>,
) -> QualityScore {
    let outcome = match (report.performance_rate, benchmark) {
        (None, _) => QualityOutcome::Unscored(QualityUnscored::NoRate),
        _ if report.eligible() < CASE_MINIMUM => {
            QualityOutcome::Unscored(QualityUnscored::BelowCaseMinimum)
        }
        (_, None) => QualityOutcome::Unscored(QualityUnscored::NoBenchmark),
        (Some(rate), Some(benchmark)) => {
            let decile = decile_of(rate, benchmark, report.higher_is_better);
            QualityOutcome::Scored {
                decile,
                points: decile.max(floor_points(benchmark.year)),
            }
        }
    };
    QualityScore {
        measure_id: report.measure_id.clone(),
        outcome,
    }
}
