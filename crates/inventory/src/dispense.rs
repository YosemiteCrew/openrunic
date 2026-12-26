//! Dispensing: taking stock off the shelf, and from which lot.
//!
//! # The bug this module is shaped around
//!
//! A prescription reads "one tablet twice daily for ten days". Three numbers are visible - 1, 2, 10 -
//! and the quantity that leaves the shelf is none of them. It is 20. The failure is to deduct the
//! dose: the pharmacy hands over a bottle of twenty and the system records that one tablet left, and
//! the count is wrong by nineteen with nothing anywhere reading as an error. It is quiet, it is
//! cumulative, and it is found weeks later at a physical count with no way to tell which of four
//! hundred dispenses was the bad one.
//!
//! That is a units bug wearing the costume of a plain number, so the fix is to stop it being a plain
//! number. The only ways to make a [`Dispensed`] are [`Course::total`], which does the
//! multiplication, and [`Dispensed::exactly_this_many_stock_units`], whose name is the whole point:
//! passing a per-dose figure now requires typing a phrase that says it is not one.

use chrono::NaiveDate;
use uuid::Uuid;

use crate::{
    Ledger, Lot, Movement, MovementKind, Quantity, QuantityError, Shelf, lots::soonest_first,
};

/// Millionths in one unit, squared: what multiplying three quantities leaves to divide out.
const SCALE: u128 = 1_000_000_000_000;

/// A quantity known to be a total rather than a dose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dispensed(Quantity);

impl Dispensed {
    /// A quantity that is already a total, for the cases with no course behind them.
    ///
    /// A single vaccination, a box handed over, a wastage figure. Deliberately unpleasant to type: it
    /// is also the escape hatch somebody reaches for while holding a per-dose number, and the name is
    /// there to be read at that moment.
    #[must_use]
    pub const fn exactly_this_many_stock_units(quantity: Quantity) -> Self {
        Self(quantity)
    }

    /// How much.
    #[must_use]
    pub const fn quantity(self) -> Quantity {
        self.0
    }
}

/// How a prescription's numbers turn into a quantity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Course {
    /// Stock units per administration - the 1 in "one tablet".
    pub per_dose: Quantity,
    /// Administrations per day - the "twice".
    pub doses_per_day: Quantity,
    /// How many days it runs - the "ten".
    pub days: Quantity,
}

impl Course {
    /// The whole course, which is what actually leaves the shelf.
    ///
    /// The multiplication lives here rather than at each call site so there is one place to be right
    /// and one place to test. Rounded to the nearest quantity that can be stored.
    ///
    /// # Errors
    ///
    /// [`QuantityError::TooLarge`] when no shelf could hold it.
    pub fn total(self) -> Result<Dispensed, QuantityError> {
        (self.per_dose.wide() * self.doses_per_day.wide())
            .checked_mul(self.days.wide())
            .ok_or(QuantityError::TooLarge)
            .and_then(|product| {
                let nearest = product / SCALE + u128::from(product % SCALE >= SCALE / 2);
                Quantity::from_wide(nearest)
            })
            .map(Dispensed)
    }
}

/// What somebody is asking the shelf for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    /// The item.
    pub item_id: Uuid,
    /// How much of it.
    pub quantity: Dispensed,
    /// The day it leaves.
    pub as_of: NaiveDate,
    /// Whether the quantity may be drawn from more than one lot.
    ///
    /// Thirty tablets may come from two lots; a single 0.5 mL injection may not. The caller says which
    /// it is, because the unit alone does not - `mL` is divisible when filling a bottle and
    /// indivisible within one injection. A wrong guess here draws half a dose from each of two vials,
    /// and no test that only counts totals would notice.
    pub divisible: bool,
}

/// One lot's share of a dispense.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllocationLine {
    /// The lot.
    pub lot_id: Uuid,
    /// The number on its carton.
    pub lot_number: String,
    /// How much to take from it.
    pub quantity: Quantity,
}

/// What the shelf can actually supply against a request.
///
/// Only [`Shelf::allocate`] makes one, so its lines always add up to what it says it allocated, and
/// the item it was allocated for is the item its movements are posted against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allocation {
    item_id: Uuid,
    requested: Quantity,
    lines: Vec<AllocationLine>,
    blocked_by_indivisibility: bool,
}

impl Allocation {
    /// What to take, and from where.
    #[must_use]
    pub fn lines(&self) -> &[AllocationLine] {
        &self.lines
    }

    /// How much was asked for.
    #[must_use]
    pub const fn requested(&self) -> Quantity {
        self.requested
    }

    /// How much of it the shelf can supply.
    #[must_use]
    pub fn allocated(&self) -> Quantity {
        self.lines.iter().map(|line| line.quantity).sum()
    }

    /// How much of it the shelf cannot supply.
    ///
    /// A figure rather than an error because a partial fill is a real transaction: twenty now and ten
    /// owed is a thing pharmacies do every day.
    #[must_use]
    pub fn shortfall(&self) -> Quantity {
        self.requested.less(self.allocated())
    }

    /// True when enough stock exists but no single lot holds enough, and the request could not be
    /// split.
    ///
    /// Named separately because it is the state that makes people distrust the system: the screen
    /// says there is no stock, the fridge visibly has some, and both are true. Without this the caller
    /// can only say "insufficient", which is the wrong answer to what the person is looking at.
    #[must_use]
    pub const fn blocked_by_indivisibility(&self) -> bool {
        self.blocked_by_indivisibility
    }

    /// Turns an allocation into the movements that record it.
    ///
    /// Split from [`Shelf::allocate`] on purpose. Deciding what to take and writing down that it was
    /// taken are different acts, and a system that fused them would post the ledger for a dispense
    /// that then failed at the counter - the tablets back on the shelf and the record saying they
    /// left. The caller allocates, does the physical thing, and posts.
    ///
    /// Ids are supplied by the caller because this crate has no opinion about them, and generating
    /// them would make it unable to reproduce a run.
    pub fn movements(&self, removal: &Removal, mut new_id: impl FnMut() -> Uuid) -> Vec<Movement> {
        self.lines
            .iter()
            .map(|line| Movement {
                id: new_id(),
                lot_id: line.lot_id,
                item_id: self.item_id,
                kind: removal.kind.into(),
                quantity: line.quantity,
                occurred_on: removal.occurred_on,
                actor_id: removal.actor_id,
                corrects_movement_id: None,
                reason: removal.reason.clone(),
            })
            .collect()
    }
}

/// The ways stock leaves on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovalKind {
    /// Handed to a patient to take away.
    Dispense,
    /// Given to a patient here.
    Administer,
    /// Spilt, broken, expired or drawn up and not used.
    Waste,
    /// Sent to another site.
    TransferOut,
}

impl From<RemovalKind> for MovementKind {
    fn from(kind: RemovalKind) -> Self {
        match kind {
            RemovalKind::Dispense => Self::Dispense,
            RemovalKind::Administer => Self::Administer,
            RemovalKind::Waste => Self::Waste,
            RemovalKind::TransferOut => Self::TransferOut,
        }
    }
}

/// What the movements of an [`Allocation`] all have in common.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removal {
    /// What happened to it.
    pub kind: RemovalKind,
    /// The day it happened.
    pub occurred_on: NaiveDate,
    /// Who did it.
    pub actor_id: Uuid,
    /// Why, for the kinds that need one.
    pub reason: Option<String>,
}

impl Shelf {
    /// The lots of one item that may be drawn from and hold something, soonest to expire first, with
    /// what each holds.
    pub(crate) fn drawable(
        &self,
        ledger: &Ledger,
        item_id: Uuid,
        as_of: NaiveDate,
    ) -> Vec<(&Lot, Quantity)> {
        let balances = ledger.balances_by_lot(item_id, as_of);
        // A reorder report asks this about every item in turn, so the rest of the shelf is left out
        // before anything is judged and sorted.
        let lots = self.lots().iter().filter(|lot| lot.item_id == item_id);
        soonest_first(lots, as_of)
            .into_iter()
            .filter_map(|lot| {
                let held = balances.get(&lot.id)?.available();
                (held > Quantity::ZERO).then_some((lot, held))
            })
            .collect()
    }

    /// Picks the lots to draw from, soonest-expiring first.
    ///
    /// Never allocates more than a lot held on the day asked about, and never more than was asked for.
    /// What has left since is not looked at, so a request for an earlier day can take a later balance
    /// below zero. [`Ledger::negative_balances`] is where that shows.
    #[must_use]
    pub fn allocate(&self, ledger: &Ledger, request: &Request) -> Allocation {
        let requested = request.quantity.quantity();
        let drawable = self.drawable(ledger, request.item_id, request.as_of);
        let in_stock: Quantity = drawable.iter().map(|(_, held)| *held).sum();

        let mut remaining = requested;
        let mut lines = Vec::new();
        for (lot, held) in drawable {
            if remaining == Quantity::ZERO {
                break;
            }
            // One lot has to cover all of an indivisible request, so a smaller one is passed over.
            if !request.divisible && held < requested {
                continue;
            }
            let quantity = held.min(remaining);
            remaining = remaining.less(quantity);
            lines.push(AllocationLine {
                lot_id: lot.id,
                lot_number: lot.lot_number.clone(),
                quantity,
            });
        }

        Allocation {
            item_id: request.item_id,
            requested,
            // Only when the stock is genuinely there and merely scattered. Calling a plain shortage an
            // indivisibility problem would send somebody looking for a lot that does not exist.
            blocked_by_indivisibility: !request.divisible
                && remaining > Quantity::ZERO
                && in_stock >= requested,
            lines,
        }
    }
}
