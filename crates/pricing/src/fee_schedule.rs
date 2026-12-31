//! What a practice should charge, and what it will actually be paid.
//!
//! A charge has two prices and a practice needs both. There is what it bills - the standard fee,
//! the same for everyone, the number on the claim - and there is what the contract with that payer
//! says it will receive. The gap between them is the contractual adjustment, and a practice that
//! cannot see it before the remittance arrives cannot tell an underpayment from a discount it
//! already agreed to.
//!
//! So [`price_for`] answers both at once. The billed amount comes from the standard schedule and
//! never from the payer's; billing a payer its own contracted rate is how a practice quietly
//! forfeits the difference where the contract would have paid more.
//!
//! # Why a schedule is a list and not a formula
//!
//! Contracted rates are negotiated per code and are not derivable from anything. A percentage of
//! Medicare is how some contracts are *described*, and the Medicare fee schedule is licensed data
//! this repository cannot ship - so what is stored is the resulting number, which the practice
//! already has in the contract it signed.

use std::cmp::Reverse;

use crate::money::{Cents, times, to_cents};

/// One priced service on a schedule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeeScheduleItem {
    /// CPT or HCPCS.
    pub code: String,
    /// Modifiers this line applies to, in the order they appear on the claim. Empty for the
    /// unmodified service.
    ///
    /// An entry with modifiers only matches a charge carrying the same ones. `26` (professional
    /// component) and `TC` (technical component) are different prices for the same code, and a
    /// schedule that ignored them would bill the global rate for a reading somebody else's machine
    /// produced.
    pub modifiers: Vec<String>,
    /// The price of one unit.
    pub amount_cents: Cents,
}

/// The prices in force for one payer, or for the practice itself, over a range of dates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeeSchedule {
    /// Identifies the schedule, so a price can be traced back to it.
    pub id: String,
    /// What the practice calls it.
    pub name: String,
    /// The payer this schedule is contracted with. `None` means the standard schedule - what the
    /// practice bills before any contract is applied.
    pub payer_id: Option<String>,
    /// `YYYY-MM-DD`. Inclusive.
    pub effective_from: String,
    /// `YYYY-MM-DD`. Exclusive, so a schedule ends the day its successor starts.
    pub effective_to: Option<String>,
    /// The services it prices.
    pub items: Vec<FeeScheduleItem>,
}

impl FeeSchedule {
    /// Whether the schedule covers a date, written `YYYY-MM-DD`.
    ///
    /// `effective_to` is exclusive so a schedule ends the day its successor begins. Inclusive
    /// bounds are how two schedules come to both claim a day, and the price on that day then
    /// depends on which one the code happened to check first.
    #[must_use]
    pub fn covers_date(&self, iso_date: &str) -> bool {
        iso_date >= self.effective_from.as_str()
            && self
                .effective_to
                .as_deref()
                .is_none_or(|end| iso_date < end)
    }
}

/// The charge being priced.
#[derive(Debug, Clone, PartialEq)]
pub struct ChargeLine {
    /// CPT or HCPCS.
    pub code: String,
    /// The modifiers the charge carries.
    pub modifiers: Vec<String>,
    /// Fractional units are real: anaesthesia time, drug quantities.
    pub units: f64,
}

/// What the payer's contract says about a charge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allowance {
    /// The contracted rate. This is what the contract says, not what will arrive: a payer does not
    /// pay more than it was billed, so where the contract allows more than the standard schedule
    /// charges, the two diverge - see [`expected_payment_cents`](Self::expected_payment_cents).
    pub allowed_cents: Cents,
    /// What will actually arrive: the contracted rate, capped at the amount billed. A receivables
    /// estimate built on `allowed_cents` alone overstates itself exactly where the fee schedule is
    /// stale, which is the one place a practice most needs the number to be right.
    pub expected_payment_cents: Cents,
    /// Billed less allowed: what the payer will write off.
    ///
    /// A contract may allow more than the practice bills - a rate negotiated upward, or a standard
    /// schedule nobody has updated. The adjustment is then negative, and reporting it as zero would
    /// hide a fee schedule that is out of date and losing money on every claim.
    pub contractual_adjustment_cents: Cents,
    /// The contracted schedule the rate came from.
    pub allowed_from: String,
}

/// Both prices of one charge line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Price {
    /// What goes on the claim. Always the standard rate.
    pub billed_cents: Cents,
    /// The standard schedule the billed amount came from, so a disputed price can be traced.
    pub billed_from: String,
    /// What the contract says, when there is one that names this code. `None` means no contracted
    /// rate was found - which is not the same as a contracted rate of zero.
    pub allowance: Option<Allowance>,
}

/// The best matching item, if any.
///
/// An entry naming modifiers the charge does not carry does not match at all: `26` is a different
/// service from the global code, not a variant of it. Among the entries that do match, the one
/// naming the most modifiers wins, and the first listed breaks a tie.
///
/// "The most" rather than "the first found" is the whole point. A schedule holding both `26` and
/// `26,LT` is ordinary, and picking whichever the scan reached first made the price depend on the
/// order rows came back in - so the same charge could be billed two different amounts on two
/// different days with nothing in the data having changed.
///
/// Longest-match rather than exact-match, because a schedule that prices `26` and says nothing
/// about `26,LT` still means to price a `26,LT` line. Demanding an exact match would leave that
/// line unpriced, which is worse than pricing it from the closest thing the practice actually
/// agreed.
#[must_use]
pub fn item_for<'a>(schedule: &'a FeeSchedule, line: &ChargeLine) -> Option<&'a FeeScheduleItem> {
    schedule
        .items
        .iter()
        .filter(|item| item.code == line.code)
        .filter(|item| {
            item.modifiers
                .iter()
                .all(|modifier| line.modifiers.contains(modifier))
        })
        .min_by_key(|item| Reverse(item.modifiers.len()))
}

/// Prices one charge line. `None` when the standard schedule does not price the code, or when the
/// unit count and what is on either schedule do not produce an amount of money: one of them is below
/// zero or not a number, or the amount is too large to be multiplied to the cent.
///
/// `standard` is what the practice bills. `contracted` is the payer's schedule when one applies,
/// and is used only to work out what will be paid - never to set the billed amount. Billing a payer
/// its own contracted rate forfeits the difference wherever the contract would have paid more than
/// the practice expected, and it is invisible: the remittance balances perfectly.
#[must_use]
pub fn price_for(
    line: &ChargeLine,
    standard: &FeeSchedule,
    contracted: Option<&FeeSchedule>,
) -> Option<Price> {
    let amount = |item: &FeeScheduleItem| times(item.amount_cents, line.units).map(to_cents);

    let billed_cents = amount(item_for(standard, line)?)?;
    let allowance =
        match contracted.and_then(|schedule| Some((schedule, item_for(schedule, line)?))) {
            None => None,
            Some((schedule, item)) => {
                let allowed_cents = amount(item)?;
                Some(Allowance {
                    allowed_cents,
                    // A payer does not pay more than it was billed. Where the contract allows more, the
                    // difference is not receivable.
                    expected_payment_cents: allowed_cents.min(billed_cents),
                    contractual_adjustment_cents: billed_cents - allowed_cents,
                    allowed_from: schedule.id.clone(),
                })
            }
        };

    Some(Price {
        billed_cents,
        billed_from: standard.id.clone(),
        allowance,
    })
}

/// The schedule in force on a date, from a practice's set. `payer_id` of `None` asks for the
/// standard schedule.
///
/// The latest-starting one that covers the date, so a schedule superseded mid-year wins over the
/// one it replaced even where both are still marked effective. A practice that has both loaded is
/// the normal case during a contract change, and the newer one is what was agreed.
#[must_use]
pub fn schedule_on<'a>(
    schedules: &'a [FeeSchedule],
    iso_date: &str,
    payer_id: Option<&str>,
) -> Option<&'a FeeSchedule> {
    schedules
        .iter()
        .filter(|schedule| schedule.payer_id.as_deref() == payer_id)
        .filter(|schedule| schedule.covers_date(iso_date))
        .min_by_key(|schedule| Reverse(schedule.effective_from.as_str()))
}
