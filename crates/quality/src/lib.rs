//! Electronic clinical quality measures: what a practice did, and what this will not claim it did.
//!
//! A measure divides a population into named groups and reports a rate. The arithmetic is trivial.
//! Everything that makes this hard is about what the groups mean, and about the one failure that
//! matters.
//!
//! # A patient with no reading is not a patient who passed
//!
//! This is the defect that inflates every quality score that has ever been reported wrongly, and it
//! is easy to write by accident. "Blood pressure under 140/90" implemented as "systolic is not 140
//! or more" counts a patient with no blood pressure recorded at all as controlled. The number goes
//! up, nothing fails, and the practice believes it is doing better than it is - which is the exact
//! opposite of what a quality measure is for.
//!
//! So criteria here answer three ways, not two: met, not met, or **unknown**. Unknown never counts
//! towards the numerator unless the measure says so, and it is reported separately so a practice can
//! see how much of its score is unmeasured rather than unachieved, because those call for completely
//! different work.
//!
//! # The measure logic is public; the code lists are not
//!
//! CMS publishes the specifications. The value sets they reference live in VSAC and need a UMLS
//! licence, and this project does not redistribute licensed terminology.
//!
//! So a measure declares which value sets it needs, by canonical URL, and the deployment supplies
//! them. A measure whose value sets are not loaded reports that it **cannot be computed**, naming
//! what is missing. It does not report a rate calculated from a partial code list, because a
//! denominator built from half a value set is a smaller, wronger denominator that looks exactly like
//! a real one.
//!
//! Pure and IO-free: the measurement period is passed in, which is what makes a report reproducible
//! when somebody asks a year later why a number was what it was.

mod evaluate;
mod measure;
mod measures;

pub use evaluate::{
    EvaluateOptions, MeasureReport, MeasureUnavailable, age_at, evaluate_measure, has_coded_event,
    most_recent,
};
pub use measure::{
    CodedEvent, Criterion, CriterionContext, CriterionResult, MeasureDefinition, MeasureSubject,
    MeasurementPeriod, NumericEvent,
};
pub use measures::{CMS122, CMS165, MEASURES, measure_by_id, value_sets};
