//! The movement ledger: how much is there, and how it got that way.
//!
//! Stock on hand is not stored. It is derived, every time, by summing the movements that produced
//! it. That is slower than a column holding the number, and it is the design anyway, for a reason
//! that has nothing to do with performance:
//!
//! A quantity column can be set. Once it can be set, it will be, by a well-meant repair of a number
//! that looked wrong - and the repair leaves no trace of what was wrong or who decided it. For most
//! data that is a bad day. For a controlled substance it is the thing an audit exists to detect, and
//! a system that cannot distinguish "somebody corrected a typo" from "somebody removed a hundred
//! tablets and adjusted the count" is not one a practice can defend.
//!
//! So the ledger is append-only. A mistake is not edited; it is corrected by a compensating movement
//! that points at the one it corrects, and both are in the record forever. The balance moves, the
//! history does not.
//!
//! # Why kind carries the sign
//!
//! A movement's quantity cannot be negative, and its direction comes from its kind. A signed quantity
//! would permit a receipt of minus forty, which is a removal wearing the word "receipt" - readable as
//! an arrival in every report that groups by kind, and invisible to a reviewer scanning for removals.
//!
//! It is why a count variance is two kinds rather than one signed one. Stock found and stock missing
//! are not one event with a sign: one is a bookkeeping correction, and the other, on a controlled
//! substance, is a reportable loss.

use std::{cmp::Ordering, collections::BTreeMap, fmt};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Balance, Conflict, Quantity, QuantityError, Shelf, once};

/// The unit an item is counted in, which is also the unit it leaves in.
///
/// Not a free string. The unit problem is the one that produces a wrong number rather than an error:
/// deduct 30 from a shelf counted in vials when the 30 was tablets and nothing fails, nothing logs,
/// and the count is wrong until somebody stands in front of the shelf.
///
/// One unit per item, deliberately. A practice that buys boxes and dispenses tablets converts once,
/// at receipt, where somebody is looking at the carton; see [`packs_to_units`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "each one is its own name")]
pub enum StockUnit {
    Each,
    Tablet,
    Capsule,
    #[serde(rename = "mL")]
    Millilitre,
    #[serde(rename = "mg")]
    Milligram,
    Dose,
    Vial,
    Gram,
    Patch,
}

/// What kind of event moved the stock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MovementKind {
    /// A delivery arrived.
    Receipt,
    /// Something that had left came back.
    Return,
    /// It came from another site.
    TransferIn,
    /// A count found more than the ledger expected.
    CountSurplus,
    /// Handed to a patient to take away.
    Dispense,
    /// Given to a patient here.
    Administer,
    /// Spilt, broken, expired or drawn up and not used.
    Waste,
    /// It went to another site.
    TransferOut,
    /// A count found less than the ledger expected.
    CountShortfall,
}

impl MovementKind {
    /// True for a movement that adds to stock.
    #[must_use]
    pub const fn is_inbound(self) -> bool {
        match self {
            Self::Receipt | Self::Return | Self::TransferIn | Self::CountSurplus => true,
            Self::Dispense
            | Self::Administer
            | Self::Waste
            | Self::TransferOut
            | Self::CountShortfall => false,
        }
    }

    /// True for a kind that means nothing without a reason attached.
    const fn needs_a_reason(self) -> bool {
        matches!(
            self,
            Self::Waste | Self::CountSurplus | Self::CountShortfall
        )
    }
}

impl fmt::Display for MovementKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.serialize(f)
    }
}

/// One line of the ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Movement {
    /// Its id.
    pub id: Uuid,
    /// The lot it came from or went into.
    pub lot_id: Uuid,
    /// The item that lot is a batch of.
    pub item_id: Uuid,
    /// What happened, which is also the direction.
    pub kind: MovementKind,
    /// How much.
    pub quantity: Quantity,
    /// The day it happened, not the day it was typed.
    pub occurred_on: NaiveDate,
    /// Who posted it. Required, including for corrections.
    pub actor_id: Uuid,
    /// The movement this one corrects, when it is a correction.
    ///
    /// Set rather than editing the original. The pair reads as "this happened, and then it was found
    /// to be wrong", which is what occurred; editing would read as "this happened", which is not.
    pub corrects_movement_id: Option<Uuid>,
    /// Why, in the words of whoever posted it.
    ///
    /// Required on the kinds where the number alone does not say - waste, the two count variances -
    /// and on any correction. A quantity that changed for a reason nobody wrote down is the entry an
    /// auditor asks about and nobody can answer.
    pub reason: Option<String>,
}

impl Movement {
    /// What is wrong with a movement, or nothing.
    #[must_use]
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.quantity == Quantity::ZERO {
            // It asserts that something happened and changes nothing, which is the shape of a bug
            // rather than an event.
            problems.push("A movement quantity must be greater than zero.".to_owned());
        }
        if self.quantity > Quantity::MAX {
            // Only a sum gets this far, such as the gap a count leaves in a balance of billions. The
            // entry would stay for good, and no balance that has to read it would be answered again.
            problems.push(format!("A movement quantity {}.", QuantityError::TooLarge));
        }
        // A reason of three spaces tells an auditor nothing, and nor does a byte-order mark. The rule
        // is that the movement carries a reason, not that the field is filled in.
        let says_why = self.reason.as_deref().is_some_and(|reason| {
            reason.contains(|letter: char| !letter.is_whitespace() && letter != '\u{feff}')
        });
        if self.kind.needs_a_reason() && !says_why {
            problems.push(format!("A {} movement must say why.", self.kind));
        }
        if self.corrects_movement_id.is_some() && !says_why {
            problems.push("A correction must say why.".to_owned());
        }
        if self.corrects_movement_id == Some(self.id) {
            problems.push("A movement cannot correct itself.".to_owned());
        }
        problems
    }
}

/// A movement that has been checked, and the only kind that should be posted.
///
/// Checked before posting rather than on read. The ledger is append-only, so an invalid entry cannot
/// be taken back out - it can only be compensated, which leaves two confusing rows where there should
/// be none. Asking for this type at the write door is what makes forgetting to check a compile error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Postable(Movement);

impl Postable {
    /// Checks a movement.
    ///
    /// # Errors
    ///
    /// Everything that is wrong with it, each a sentence a person can act on.
    pub fn new(movement: Movement) -> Result<Self, Vec<String>> {
        let problems = movement.problems();
        if problems.is_empty() {
            Ok(Self(movement))
        } else {
            Err(problems)
        }
    }

    /// The movement that was checked.
    #[must_use]
    pub const fn movement(&self) -> &Movement {
        &self.0
    }
}

/// The movements a question is asked of, each once.
///
/// A join that returned a receipt twice would otherwise count it twice, and an allocation could then
/// take more than a lot holds.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ledger(Vec<Movement>);

impl Ledger {
    /// Reads movements into a ledger.
    ///
    /// # Errors
    ///
    /// [`Conflict`] when two of them share an id and are not the same.
    pub fn new(movements: impl IntoIterator<Item = Movement>) -> Result<Self, Conflict> {
        let id = |movement: &Movement| movement.id;
        once(movements, id, "Movement", "its effect on the balance").map(Self)
    }

    /// Bounded by date rather than summing everything, because the question a count asks is "what
    /// should have been here on the day we counted". Movements entered later for earlier days have to
    /// land in that answer while movements for later days must not.
    fn until(&self, as_of: NaiveDate) -> impl Iterator<Item = &Movement> {
        let movements = self.0.iter();
        movements.filter(move |movement| movement.occurred_on <= as_of)
    }

    /// What is on hand in one lot as of a date.
    #[must_use]
    pub fn lot_balance(&self, lot_id: Uuid, as_of: NaiveDate) -> Balance {
        self.until(as_of)
            .filter(|movement| movement.lot_id == lot_id)
            .fold(Balance::default(), post)
    }

    /// On hand per lot for one item. Lots at zero are included; lots nothing was ever posted against
    /// are not.
    #[must_use]
    pub fn balances_by_lot(&self, item_id: Uuid, as_of: NaiveDate) -> BTreeMap<Uuid, Balance> {
        let mut balances = BTreeMap::new();
        for movement in self
            .until(as_of)
            .filter(|movement| movement.item_id == item_id)
        {
            let balance: &mut Balance = balances.entry(movement.lot_id).or_default();
            *balance = post(*balance, movement);
        }
        balances
    }

    /// Everything on hand for one item across its lots, usable or not.
    #[must_use]
    pub fn item_balance(&self, item_id: Uuid, as_of: NaiveDate) -> Balance {
        self.balances_by_lot(item_id, as_of).into_values().sum()
    }

    /// Lots whose ledger says they hold less than nothing.
    ///
    /// Should be impossible: allocation refuses to take more than is there. It is reported rather than
    /// asserted because the ledger accepts back-dated entries, and a movement entered on Friday for
    /// Tuesday can drive Wednesday negative without any single posting having been invalid. That is a
    /// real reconciliation finding - stock left before it arrived - and the stockroom needs it
    /// surfaced rather than swallowed.
    #[must_use]
    pub fn negative_balances(&self, item_id: Uuid, as_of: NaiveDate) -> BTreeMap<Uuid, Balance> {
        let mut balances = self.balances_by_lot(item_id, as_of);
        balances.retain(|_, balance| balance.is_negative());
        balances
    }
}

fn post(balance: Balance, movement: &Movement) -> Balance {
    if movement.kind.is_inbound() {
        balance.plus(movement.quantity)
    } else {
        balance.minus(movement.quantity)
    }
}

impl Shelf {
    /// What could actually be dispensed, across the lots that may be drawn from.
    ///
    /// The number a stockroom means by "how much have we got". [`Ledger::item_balance`] answers the
    /// different question of what is physically present, which includes what is expired, recalled or
    /// quarantined - a figure a disposal report needs and an ordering decision must not use.
    ///
    /// A lot below zero contributes nothing rather than a negative, because that is what allocation
    /// does: it takes from the others. A negative lot is a reconciliation finding; it is not stock
    /// owed back.
    #[must_use]
    pub fn usable_balance(&self, ledger: &Ledger, item_id: Uuid, as_of: NaiveDate) -> Quantity {
        let drawable = self.drawable(ledger, item_id, as_of);
        drawable.into_iter().map(|(_, held)| held).sum()
    }

    /// True when an item's usable stock has fallen to or below its reorder level.
    ///
    /// Usable, not physical, and the difference is the whole point. An item with a reorder level of
    /// fifty and a hundred units sitting in an expired lot can supply nobody. A reorder decision made
    /// on the physical figure suppresses the replenishment precisely when the shelf is empty in every
    /// sense that matters.
    ///
    /// Inclusive, which is the convention a reorder point follows: the level is the quantity at which
    /// somebody should already be ordering, not the last one before it.
    #[must_use]
    pub fn needs_reorder(
        &self,
        ledger: &Ledger,
        item_id: Uuid,
        reorder_level: Option<Quantity>,
        as_of: NaiveDate,
    ) -> bool {
        reorder_level.is_some_and(|level| self.usable_balance(ledger, item_id, as_of) <= level)
    }
}

/// The difference between a physical count and what the ledger expected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountVariance {
    /// [`MovementKind::CountSurplus`] or [`MovementKind::CountShortfall`].
    pub kind: MovementKind,
    /// How much to post to close the gap.
    pub quantity: Quantity,
}

/// Compares a physical count to the ledger and says what movement would close the gap.
///
/// `None` when they agree, which is the common case and deserves no entry: posting a zero movement
/// for every count that came out right buries the ones that did not.
///
/// Returns what to post rather than posting it. The caller has to attach a reason and an actor, and
/// on a controlled substance a shortfall is a reportable event rather than a keystroke - so this
/// stops one step short of the thing that should require a person.
///
/// Note which way round it is: the physical count wins. The shelf is the territory and the ledger is
/// the map, so a disagreement is the ledger's to explain.
#[must_use]
pub fn count_variance(counted: Quantity, expected: Balance) -> Option<CountVariance> {
    let shelf = Balance::from(counted);
    let (kind, quantity) = match shelf.cmp(&expected) {
        Ordering::Equal => return None,
        Ordering::Greater => (MovementKind::CountSurplus, shelf.since(expected)),
        Ordering::Less => (MovementKind::CountShortfall, expected.since(shelf)),
    };
    Some(CountVariance { kind, quantity })
}

/// Converts a purchased pack count into stock units.
///
/// The one place the conversion happens, at receipt, where somebody is holding the carton: four boxes
/// of a hundred are posted as 400 tablets and everything after that is in tablets. Which is also why
/// it must never be applied twice to the same figure.
///
/// # Errors
///
/// [`QuantityError`] when the answer could not be stored unchanged.
pub fn packs_to_units(packs: Quantity, pack_size: Quantity) -> Result<Quantity, QuantityError> {
    pack_size.times(packs)
}
