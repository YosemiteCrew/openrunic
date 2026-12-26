//! Lots: the unit of trust in a stockroom.
//!
//! Stock is not fungible. Two boxes of the same vaccine are the same product and different lots, and
//! the difference is the whole reason this module exists: a recall names a lot, an expiry belongs to
//! a lot, and a patient who received a recalled dose is found by asking which lot was administered
//! to whom. A system that tracked only "142 doses on hand" can answer none of those questions, and
//! the day it needs to answer them is the day it cannot.
//!
//! What this module does not decide is whether stock exists. A lot is a description of a batch; how
//! much of it is left is a question for the ledger, which derives it from movements.

use jiff::{SignedDuration, civil::Date};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Conflict, once};

/// Whether a lot may be used, before its dates are looked at.
///
/// Separate states rather than one `available: bool`, because they call for different actions and
/// carry different urgency. Expired stock is waste to be disposed of. Recalled stock is a
/// patient-safety event with a notification attached. Quarantined stock may well come back. A single
/// flag would tell the stockroom that something is wrong and not what.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LotStatus {
    /// On the shelf and usable, subject to its dates.
    Available,
    /// Held pending inspection - a cold-chain excursion, a damaged carton.
    Quarantined,
    /// Withdrawn by the manufacturer or a regulator. Never usable again.
    Recalled,
    /// Disposed of, returned, or otherwise gone. Kept for the audit trail.
    Retired,
}

/// A recorded change of a lot's status, and the day it took effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LotStatusChange {
    /// What it became.
    pub status: LotStatus,
    /// The first day this status was in force, inclusive.
    pub effective_on: Date,
}

/// One batch of one item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lot {
    /// Its id.
    pub id: Uuid,
    /// The stock item this is a batch of.
    pub item_id: Uuid,
    /// The manufacturer's lot number, as printed on the carton.
    pub lot_number: String,
    /// The lot's status today.
    ///
    /// Anything judging the lot as of a date goes through [`Lot::status_at`], because this field
    /// alone cannot answer a question about last month.
    pub status: LotStatus,
    /// Every recorded change of status. Empty when none was recorded.
    ///
    /// They may come in any order, except for two that took effect on one day: from that day on it
    /// is the later one in this list that counts.
    pub status_history: Vec<LotStatusChange>,
    /// The last day the lot may be used, inclusive.
    ///
    /// Inclusive is the pharmacy convention and not an arbitrary choice: a carton stamped with a
    /// date is good through the end of that date. Treating it as exclusive discards a day of every
    /// lot in the building, which on a fridge full of vaccine is real waste and looks like nothing
    /// in the code.
    ///
    /// Optional, because not everything expires. A box of tongue depressors has no date on it, and
    /// giving it a far-future one would be a fact nobody recorded.
    pub expires_on: Option<Date>,
    /// When the lot was first opened, for products whose clock starts then.
    ///
    /// A multi-dose vial has two deadlines: the manufacturer's expiry, and a much shorter beyond-use
    /// window once the stopper is pierced. The second usually runs out first, and it is the one a
    /// practice forgets, because it is not printed on anything.
    pub opened_on: Option<Date>,
    /// Days after opening the lot remains usable. Meaningless until it is opened.
    pub beyond_use_days: Option<u32>,
    /// When it arrived.
    pub received_on: Date,
}

impl Lot {
    /// The status in force on a given day.
    ///
    /// `status` alone is a single mutable value, so without this every question about a date would be
    /// answered with today's answer. A lot retired on the 10th would drop out of a query about the
    /// 1st, and a reconciliation of the 1st would then come up short against a shelf that had been
    /// correct - with the discrepancy pointing at nothing, because the lot that explained it had been
    /// filtered out.
    ///
    /// Before the first recorded change, that first state is the only thing the record says about the
    /// period. Reading `status` there would be today's answer wearing an as-of question's clothes. A
    /// lot with no recorded history has nothing better than `status`.
    #[must_use]
    pub fn status_at(&self, as_of: Date) -> LotStatus {
        let effective_on = |change: &&LotStatusChange| change.effective_on;
        let changes = self.status_history.iter();
        changes
            .clone()
            .filter(|change| change.effective_on <= as_of)
            .max_by_key(effective_on)
            .or_else(|| changes.min_by_key(effective_on))
            .map_or(self.status, |change| change.status)
    }

    /// The day the beyond-use window closes, if it is in force on `as_of`.
    ///
    /// The clock starts when the vial is pierced, so it does not exist on any date before that.
    /// Applying it regardless would give a lot opened on the 10th a deadline in a question about the
    /// 1st - a date derived from something that had not happened.
    fn beyond_use(&self, as_of: Date) -> Option<Date> {
        self.opened_on
            .filter(|opened_on| *opened_on <= as_of)?
            .checked_add(SignedDuration::from_hours(
                24 * i64::from(self.beyond_use_days?),
            ))
            .ok()
    }

    /// The last day a lot may be used, from whichever of its two clocks runs out first.
    ///
    /// `None` when neither applies: a lot with no expiry that has not been opened has no last day,
    /// and that is different from having one in the past.
    #[must_use]
    pub fn last_usable_day(&self, as_of: Date) -> Option<Date> {
        // The earlier of the two, because a vial opened three weeks before its printed expiry stops
        // being usable when the beyond-use window closes, not when the carton says.
        [self.expires_on, self.beyond_use(as_of)]
            .into_iter()
            .flatten()
            .min()
    }

    /// True when the lot's last usable day is behind `as_of`.
    #[must_use]
    pub fn is_expired(&self, as_of: Date) -> bool {
        self.last_usable_day(as_of).is_some_and(|last| last < as_of)
    }

    /// Why a lot cannot be drawn from, or `None` when it can.
    ///
    /// A reason rather than a boolean. The caller that refuses a dispense has to tell somebody why,
    /// and "no stock available" in front of a fridge with four visible cartons in it is the message
    /// that makes people stop trusting the system and start keeping a paper book.
    #[must_use]
    pub fn unusable_reason(&self, as_of: Date) -> Option<String> {
        let lot = &self.lot_number;
        match self.status_at(as_of) {
            LotStatus::Available => {}
            LotStatus::Recalled => {
                return Some(format!("Lot {lot} was recalled and must not be used."));
            }
            LotStatus::Quarantined => {
                return Some(format!("Lot {lot} is quarantined pending inspection."));
            }
            LotStatus::Retired => {
                return Some(format!("Lot {lot} has been retired from stock."));
            }
        }
        if self.received_on > as_of {
            return Some(format!(
                "Lot {lot} was not received until {}.",
                self.received_on
            ));
        }
        let last = self.last_usable_day(as_of).filter(|last| *last < as_of)?;
        Some(match self.beyond_use_days {
            Some(days) if self.expires_on != Some(last) => format!(
                "Lot {lot} passed its beyond-use date on {last}, {days} days after it was opened."
            ),
            _ => format!("Lot {lot} expired on {last}."),
        })
    }

    /// True when the lot can be drawn from.
    #[must_use]
    pub fn is_usable(&self, as_of: Date) -> bool {
        self.unusable_reason(as_of).is_none()
    }
}

/// The lots a question is asked of, each once.
///
/// A join that returned a lot twice would otherwise put two candidates on the shelf holding the same
/// stock, and an allocation would hand out its balance once per copy.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shelf(Vec<Lot>);

impl Shelf {
    /// Puts lots on the shelf.
    ///
    /// # Errors
    ///
    /// [`Conflict`] when two of them share an id and are not the same.
    pub fn new(lots: impl IntoIterator<Item = Lot>) -> Result<Self, Conflict> {
        once(lots, |lot| lot.id, "Lot", "its expiry or status").map(Self)
    }

    /// Every lot, usable or not, in the order they were given.
    #[must_use]
    pub fn lots(&self) -> &[Lot] {
        &self.0
    }

    /// Usable lots, soonest to expire first.
    ///
    /// First-expired-first-out, not first-in-first-out. The two agree only when stock arrives in the
    /// order it expires, which is exactly what does not happen: a delivery of short-dated stock
    /// arrives after a long-dated one all the time, and FIFO would hold the short-dated box behind it
    /// until it expired on the shelf. The waste is invisible in the code and obvious in the bin.
    ///
    /// A lot with no expiry sorts last. It cannot go off, so there is never a reason to spend it
    /// ahead of something that can.
    ///
    /// Ties break on when it was received, then on id. The last of those decides nothing clinically
    /// and exists so the order is total: an allocation that is not reproducible cannot be reconciled
    /// against a second run of the same numbers.
    #[must_use]
    pub fn fefo(&self, as_of: Date) -> Vec<&Lot> {
        soonest_first(self.0.iter(), as_of)
    }

    /// Lots that will expire within `days` of `as_of` and are still usable.
    ///
    /// What a stockroom runs weekly to find what to use up or move. Already-expired lots are left out
    /// rather than listed as the most urgent: they are waste to dispose of, not stock to prioritise,
    /// and mixing the two into one list gives the person reading it two different jobs under one
    /// heading.
    #[must_use]
    pub fn expiring_within(&self, as_of: Date, days: u32) -> Vec<&Lot> {
        let horizon = as_of
            .checked_add(SignedDuration::from_hours(24 * i64::from(days)))
            .unwrap_or(Date::MAX);
        let mut lots = self.fefo(as_of);
        lots.retain(|lot| {
            lot.last_usable_day(as_of)
                .is_some_and(|last| last <= horizon)
        });
        lots
    }
}

/// The usable ones among these lots, in the order [`Shelf::fefo`] describes.
pub(crate) fn soonest_first<'a>(lots: impl Iterator<Item = &'a Lot>, as_of: Date) -> Vec<&'a Lot> {
    let mut lots: Vec<_> = lots.filter(|lot| lot.is_usable(as_of)).collect();
    lots.sort_by_cached_key(|lot| {
        let last = lot.last_usable_day(as_of);
        (last.is_none(), last, lot.received_on, lot.id)
    });
    lots
}
