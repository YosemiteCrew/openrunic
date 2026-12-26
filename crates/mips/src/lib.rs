//! MIPS scoring: the categories an EMR can compute, and the one it cannot.
//!
//! MIPS has four categories. Quality and Promoting Interoperability are scored here, and the result
//! for Improvement Activities is supplied. Cost is calculated by CMS from submitted claims across
//! every setting a patient was seen in, so no EMR can produce it, and [`composite_score`] says so
//! rather than leaving it out.
//!
//! Unscored is not zero anywhere in this crate, and every unscored answer names why, because "no
//! points" has several completely different causes and a practice acts on each of them differently.

mod composite;
mod promoting_interoperability;
mod quality_score;

pub use composite::{
    Category, CategoryResult, CategoryWeights, CompositeScore, ComputedCategory, NotComputed,
    composite_score, quality_category,
};
pub use promoting_interoperability::{
    PI_MEASURES, PiAnswer, PiCategoryScore, PiMeasure, PiMeasureKind, PiMeasureScore, PiOutcome,
    PiUnscored, score_promoting_interoperability,
};
pub use quality_score::{
    Benchmark, CASE_MINIMUM, QualityOutcome, QualityScore, QualityUnscored, benchmark_problems,
    score_quality_measure,
};

fn to_tenth(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}
