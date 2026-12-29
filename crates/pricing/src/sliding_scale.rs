//! Sliding scale: what a patient without insurance is asked to pay.
//!
//! A discount schedule keyed on household income against a published poverty guideline. For a
//! community health centre it is a condition of funding rather than a kindness, and the
//! determination has to be reproducible: a patient who asks why they were charged what they were
//! charged is entitled to an answer that does not depend on who was at the desk.
//!
//! # Why the guideline is supplied and not embedded
//!
//! The federal poverty guidelines are public data, and embedding them would be the same move as the
//! CDC growth charts. It is the wrong move here, for two reasons that the growth charts do not
//! share:
//!
//! - They change every year, and a table compiled into a release is a table that silently applies
//!   last year's threshold to this year's patients. The growth charts have not moved since 2000.
//! - They are jurisdictional. Alaska and Hawaii have their own, and a deployment outside the United
//!   States has something else entirely or nothing.
//!
//! So the practice supplies the guideline amount for the household size, and this computes the
//! percentage and applies the band. What is stored is the number the practice was given by whoever
//! funds it.
//!
//! # Why a nominal fee is not a discount
//!
//! Most scales end in a band that charges a flat small amount rather than a percentage - twenty
//! dollars a visit regardless of the charge. That is not ninety-something per cent off; it is a
//! different rule, and expressing it as a percentage would produce a different number for every
//! charge and none of them the twenty dollars the policy promises.

use std::error::Error;
use std::fmt;

use crate::money::{Cents, round_half_up, times, to_cents};

/// One step of a scale: a range of household income, and what it pays.
#[derive(Debug, Clone, PartialEq)]
pub struct SlidingScaleBand {
    /// Household income as a percentage of the guideline, inclusive. A band from 0 covers a
    /// household with no income at all.
    pub from_percent: f64,
    /// Exclusive, so bands meet without overlapping. A household's percentage has one decimal, so a
    /// policy that says "at or below 100%" ends its band at 100.1. `None` is the top band, which is
    /// the one that charges full price.
    pub to_percent: Option<f64>,
    /// 0-100. What comes off the charge.
    pub discount_percent: Option<f64>,
    /// A flat amount per visit, instead of a percentage. Where both are given the nominal fee wins,
    /// because a policy that says "twenty dollars" means twenty dollars rather than whichever of
    /// the two happens to be lower.
    pub nominal_fee_cents: Option<Cents>,
    /// What the practice calls this band on a statement.
    pub label: String,
}

/// A practice's discount policy.
#[derive(Debug, Clone, PartialEq)]
pub struct SlidingScale {
    /// Identifies the scale.
    pub id: String,
    /// What the practice calls it.
    pub name: String,
    /// `YYYY-MM-DD`. Inclusive.
    pub effective_from: String,
    /// `YYYY-MM-DD`. Exclusive.
    pub effective_to: Option<String>,
    /// The bands, in any order.
    pub bands: Vec<SlidingScaleBand>,
}

/// What the practice knows about the household, as it was attested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HouseholdFinancials {
    /// Income over a year.
    pub annual_income_cents: Cents,
    /// The guideline amount for this household's size, supplied by the practice. It is not
    /// embedded, because it changes yearly and varies by jurisdiction.
    pub guideline_amount_cents: Cents,
}

/// Why a charge came out at the number it did.
#[derive(Debug, Clone, PartialEq)]
pub struct Determination {
    /// The band the household fell in.
    pub band_label: String,
    /// The household's income as a percentage of the guideline, to one decimal.
    pub percent_of_guideline: f64,
    /// The band's discount, when it has one.
    pub discount_percent: Option<f64>,
    /// The band's flat fee, when it has one.
    pub nominal_fee_cents: Option<Cents>,
}

/// A charge with the scale applied.
#[derive(Debug, Clone, PartialEq)]
pub struct DiscountedCharge {
    /// The charge before the scale.
    pub original_cents: Cents,
    /// What the patient is asked for.
    pub patient_owes_cents: Cents,
    /// The difference between the two.
    pub discount_cents: Cents,
    /// How it was worked out.
    pub determination: Determination,
}

/// A household that could not be placed on the scale, and why.
///
/// A named refusal rather than a silent full-price charge: "we could not determine a discount" and
/// "this patient does not qualify for one" are different answers, and only one of them is something
/// the front desk should act on without asking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeterminationRefused {
    /// What to tell whoever is at the desk.
    pub reason: String,
}

impl fmt::Display for DeterminationRefused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.reason)
    }
}

impl Error for DeterminationRefused {}

fn refused(reason: impl Into<String>) -> DeterminationRefused {
    DeterminationRefused {
        reason: reason.into(),
    }
}

/// Income as a percentage of the guideline, to one decimal place.
///
/// Meaningful only for a guideline above zero, which [`apply_scale`] checks first.
#[must_use]
pub fn percent_of_guideline(household: &HouseholdFinancials) -> f64 {
    let ratio = household.annual_income_cents as f64 / household.guideline_amount_cents as f64;
    round_half_up(ratio * 1000.0) / 10.0
}

fn sorted_bands(scale: &SlidingScale) -> Vec<&SlidingScaleBand> {
    let mut bands: Vec<_> = scale.bands.iter().collect();
    bands.sort_by(|a, b| a.from_percent.total_cmp(&b.from_percent));
    bands
}

/// The band a household falls in, or `None` when none does.
///
/// A scale with a gap in it answers `None` for a household that lands in the gap, and
/// [`apply_scale`] turns that into a named refusal. It fails closed on purpose: charging full price
/// to somebody the policy meant to discount is the failure this exists to prevent, and quietly
/// promoting them to the next band up would be a discount nobody wrote down. [`validate_scale`] is
/// what stops a scale with a gap ever reaching a patient.
#[must_use]
pub fn band_for(scale: &SlidingScale, percent: f64) -> Option<&SlidingScaleBand> {
    sorted_bands(scale)
        .into_iter()
        .find(|band| percent >= band.from_percent && band.to_percent.is_none_or(|to| percent < to))
}

/// Applies the scale to a charge.
///
/// The nominal fee is capped at the charge itself. A twenty-dollar nominal fee against an
/// eight-dollar charge would otherwise bill the patient more than the service costs, which no
/// policy intends and every patient notices.
///
/// # Errors
///
/// [`DeterminationRefused`] when there is no guideline to measure against, the income is negative,
/// no band covers the household, or the band does not produce an amount of money: it says neither a
/// discount nor a fee, its discount is not a number, the patient would owe less than nothing or more
/// than the charge, or the charge is too large to be multiplied to the cent.
pub fn apply_scale(
    original_cents: Cents,
    scale: &SlidingScale,
    household: &HouseholdFinancials,
) -> Result<DiscountedCharge, DeterminationRefused> {
    if household.guideline_amount_cents <= 0 {
        return Err(refused(
            "No poverty guideline amount was supplied for this household size, so income cannot be placed on the scale.",
        ));
    }
    if household.annual_income_cents < 0 {
        return Err(refused("A household income cannot be negative."));
    }

    let percent = percent_of_guideline(household);
    let band = band_for(scale, percent).ok_or_else(|| {
        refused(format!(
            "No band on {} covers {percent}% of the guideline. The scale has a gap or does not reach this far.",
            scale.name
        ))
    })?;

    let owes = if let Some(fee) = band.nominal_fee_cents {
        Some(fee.min(original_cents))
    } else {
        band.discount_percent
            .and_then(|percent| times(original_cents, percent))
            .map(|hundredfold| original_cents - to_cents(hundredfold / 100.0))
    };
    // Below nothing the practice would pay the patient to attend, and above the charge it would bill
    // more than the service costs.
    let patient_owes_cents = owes
        .filter(|owes| (0..=original_cents).contains(owes))
        .ok_or_else(|| {
            refused(format!(
                "The discount on band \"{}\" does not produce an amount of money.",
                band.label
            ))
        })?;

    Ok(DiscountedCharge {
        original_cents,
        patient_owes_cents,
        discount_cents: original_cents - patient_owes_cents,
        determination: Determination {
            band_label: band.label.clone(),
            percent_of_guideline: percent,
            discount_percent: band.discount_percent,
            nominal_fee_cents: band.nominal_fee_cents,
        },
    })
}

/// Checks a scale covers its whole range without gaps or overlaps. Empty when it does.
///
/// Run when a practice saves one rather than when a patient is charged. A gap found at the desk is
/// a patient waiting while somebody edits a policy; the same gap found on save is a validation
/// message.
#[must_use]
pub fn validate_scale(scale: &SlidingScale) -> Vec<String> {
    let bands = sorted_bands(scale);
    let (Some(lowest), Some(highest)) = (bands.first(), bands.last()) else {
        return vec!["A sliding scale must have at least one band.".to_owned()];
    };

    let mut problems = Vec::new();
    if lowest.from_percent > 0.0 {
        problems.push(
            "The lowest band does not start at 0%, so the poorest households fall outside it."
                .to_owned(),
        );
    }
    if highest.to_percent.is_some() {
        problems.push(
            "The highest band is bounded, so a household above it falls outside the scale."
                .to_owned(),
        );
    }

    let following = bands.iter().skip(1).map(Some).chain([None]);
    for (band, next) in bands.iter().zip(following) {
        problems.extend(problems_within(band));
        if let Some(next) = next {
            problems.extend(problem_between(band, next));
        }
    }
    problems
}

/// What is wrong with a band on its own.
fn problems_within(band: &SlidingScaleBand) -> Vec<String> {
    let label = &band.label;
    let mut problems = Vec::new();

    if band.discount_percent.is_none() && band.nominal_fee_cents.is_none() {
        problems.push(format!(
            "Band \"{label}\" says neither a discount nor a nominal fee."
        ));
    }
    if band
        .discount_percent
        .is_some_and(|discount| !(0.0..=100.0).contains(&discount))
    {
        problems.push(format!("Band \"{label}\" has a discount outside 0-100%."));
    }
    // A nominal fee below zero would be the practice paying the patient to attend.
    if band.nominal_fee_cents.is_some_and(|fee| fee < 0) {
        problems.push(format!("Band \"{label}\" has a nominal fee below zero."));
    }
    if band.to_percent.is_some_and(|to| to <= band.from_percent) {
        problems.push(format!("Band \"{label}\" ends at or before it starts."));
    }
    problems
}

/// What is wrong with where one band ends and the next begins.
fn problem_between(band: &SlidingScaleBand, next: &SlidingScaleBand) -> Option<String> {
    let Some(to) = band.to_percent else {
        // An unbounded band anywhere but the end swallows every band above it, and the check on the
        // highest band does not catch it because that one is unbounded too.
        return Some(format!(
            "Band \"{}\" has no upper bound but is not the last, so \"{}\" and everything above it is unreachable.",
            band.label, next.label
        ));
    };
    if to < next.from_percent {
        return Some(format!("Nothing covers {to}% to {}%.", next.from_percent));
    }
    (to > next.from_percent).then(|| {
        format!(
            "\"{}\" and \"{}\" overlap, so the discount depends on order.",
            band.label, next.label
        )
    })
}
