//! Running a measure over a population.
//!
//! The arithmetic is a few subtractions. What this module is actually for is making sure the
//! subtractions cannot be done on numbers that do not mean what they appear to mean.

use std::collections::HashSet;

use chrono::{DateTime, Datelike, Utc};

use crate::measure::{
    CodedEvent, CriterionContext, CriterionResult, MeasureDefinition, MeasureSubject,
    MeasurementPeriod,
};

/// Why a measure could not be computed at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasureUnavailable {
    /// The measure asked for.
    pub measure_id: String,
    /// Value sets the measure reads that this deployment has not loaded.
    pub missing_value_sets: Vec<String>,
}

/// What a measure says about a population.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasureReport {
    /// The measure's identifier.
    pub measure_id: String,
    /// Its published title.
    pub title: String,
    /// The specification version it was computed to.
    pub version: String,
    /// The window it covers.
    pub period: MeasurementPeriod,
    /// Whether a higher rate is better.
    pub higher_is_better: bool,
    /// Patients in scope at all.
    pub initial_population: u32,
    /// Patients the measure is about.
    pub denominator: u32,
    /// Patients it turned out never to be about.
    pub denominator_exclusion: u32,
    /// Patients with a documented reason not to act.
    pub denominator_exception: u32,
    /// Patients who met it.
    pub numerator: u32,
    /// Patients in the denominator whose record does not contain what the numerator needs.
    ///
    /// Reported because it is the difference between care that did not happen and care that was not
    /// written down, and a practice works on those two problems in completely different ways. They are
    /// counted against the practice in the rate below, which is correct: an unrecorded result is not
    /// a result.
    ///
    /// Always counted, whichever way the measure treats them. On an inverse measure like CMS122 these
    /// patients are also IN the numerator, because the specification says an absent result is the
    /// failure; this field is how a practice tells that part of the number from the part that was
    /// measured and was bad.
    pub numerator_unknown: u32,
    /// The numerator over [`eligible`](Self::eligible), or `None`.
    ///
    /// `None` when nothing remains to divide by, rather than zero. A measure with an empty
    /// denominator has no rate; reporting 0% would say the practice failed every patient it had, when
    /// it had none.
    pub performance_rate: Option<f64>,
}

impl MeasureReport {
    /// The patients the rate is over: the denominator, less exclusions and exceptions.
    #[must_use]
    pub const fn eligible(&self) -> u32 {
        self.denominator
            .saturating_sub(self.denominator_exclusion)
            .saturating_sub(self.denominator_exception)
    }
}

/// What the deployment supplies: its own terminology.
#[derive(Clone, Copy)]
pub struct EvaluateOptions<'a> {
    /// Value set membership, by canonical URL.
    pub in_value_set: &'a dyn Fn(&str, &CodedEvent) -> bool,
    /// Canonical URLs this deployment has actually loaded.
    pub loaded_value_sets: &'a HashSet<String>,
}

/// Runs one measure over one population.
///
/// # Order of the checks, and why it is the order
///
/// A patient outside the initial population is not looked at again: the later criteria are written
/// assuming the earlier ones held, and running a denominator criterion over somebody the measure was
/// never about produces an answer whose meaning nobody defined.
///
/// Exclusions are counted before exceptions, and both are subtracted from the denominator rather than
/// from the numerator. Subtracting from the numerator is a real implementation mistake and it moves
/// the rate in the flattering direction, which is how it survives review.
///
/// # A patient can be in the numerator only if they are in the denominator
///
/// Enforced here rather than trusted to each measure. It is the invariant the whole report rests on,
/// and a measure that got it wrong would produce a rate above 100% that a dashboard would render as a
/// very good day.
///
/// # Errors
///
/// [`MeasureUnavailable`] when a value set the measure reads is not loaded. Refused rather than
/// computed from a partial code list.
pub fn evaluate_measure(
    measure: &MeasureDefinition,
    subjects: &[MeasureSubject],
    period: MeasurementPeriod,
    options: &EvaluateOptions<'_>,
) -> Result<MeasureReport, MeasureUnavailable> {
    let missing_value_sets: Vec<String> = measure
        .value_sets
        .iter()
        .filter(|url| !options.loaded_value_sets.contains(**url))
        .map(ToString::to_string)
        .collect();
    if !missing_value_sets.is_empty() {
        return Err(MeasureUnavailable {
            measure_id: measure.id.to_owned(),
            missing_value_sets,
        });
    }

    let mut report = MeasureReport {
        measure_id: measure.id.to_owned(),
        title: measure.title.to_owned(),
        version: measure.version.to_owned(),
        period,
        higher_is_better: measure.higher_is_better,
        initial_population: 0,
        denominator: 0,
        denominator_exclusion: 0,
        denominator_exception: 0,
        numerator: 0,
        numerator_unknown: 0,
        performance_rate: None,
    };
    for subject in subjects {
        let context = CriterionContext {
            subject,
            period,
            in_value_set: options.in_value_set,
        };
        count(measure, &context, &mut report);
    }

    let eligible = report.eligible();
    if eligible > 0 {
        report.performance_rate = Some(f64::from(report.numerator) / f64::from(eligible));
    }
    Ok(report)
}

/// Adds one patient to every group they belong to.
fn count(measure: &MeasureDefinition, context: &CriterionContext<'_>, report: &mut MeasureReport) {
    let met = |criterion: crate::Criterion| criterion(context) == CriterionResult::Met;

    if !met(measure.initial_population) {
        return;
    }
    report.initial_population += 1;
    if !met(measure.denominator) {
        return;
    }
    report.denominator += 1;
    if measure.denominator_exclusion.is_some_and(met) {
        report.denominator_exclusion += 1;
        return;
    }
    if measure.denominator_exception.is_some_and(met) {
        report.denominator_exception += 1;
        return;
    }

    match (measure.numerator)(context) {
        CriterionResult::Met => report.numerator += 1,
        CriterionResult::NotMet => {}
        CriterionResult::Unknown => {
            // Always counted, whatever the measure does with it, so a practice can always see how
            // much of its number is unmeasured rather than unachieved.
            report.numerator_unknown += 1;
            if measure.unknown_counts_as_met {
                report.numerator += 1;
            }
        }
    }
}

/// Whole years between two instants, the way an age is spoken.
#[must_use]
pub fn age_at(birth_date: DateTime<Utc>, at: DateTime<Utc>) -> i32 {
    let had_birthday = (at.month(), at.day()) >= (birth_date.month(), birth_date.day());
    at.year() - birth_date.year() - i32::from(!had_birthday)
}

/// The most recent matching event in the period, if any. The first listed breaks a tie.
///
/// Measures say "most recent" far more often than "any", and the difference is the whole point of
/// several of them: a patient whose blood pressure was controlled in March and uncontrolled in
/// November is not controlled.
#[must_use]
pub fn most_recent<T: AsRef<CodedEvent>>(
    events: &[T],
    period: MeasurementPeriod,
    matches: impl Fn(&CodedEvent) -> bool,
) -> Option<&T> {
    events
        .iter()
        .filter(|event| period.contains((*event).as_ref().at) && matches((*event).as_ref()))
        .min_by_key(|event| std::cmp::Reverse((*event).as_ref().at))
}

/// Whether any event in the period is in the value set.
#[must_use]
pub fn has_coded_event(
    events: &[CodedEvent],
    value_set_url: &str,
    context: &CriterionContext<'_>,
) -> bool {
    events.iter().any(|event| {
        context.period.contains(event.at) && (context.in_value_set)(value_set_url, event)
    })
}
