//! What is on the shelf, which lot it comes from, and what leaves it.
//!
//! Pure and IO-free: no clock, no socket, no database. Every function that cares about time takes
//! the date to judge against, for three reasons, in ascending order of how much they matter:
//!
//! - A test that cannot fix the date tests a different thing every day it runs.
//! - A back-dated correction has to be judged against the date of the event, not the date somebody
//!   got round to entering it. A dose administered on the 3rd from a lot that expired on the 5th was
//!   not an expired dose, and the record has to be able to say so in June.
//! - A clock read deep inside a calculation is a dependency nothing declares.
//!
//! Lots go into a [`Shelf`] and movements into a [`Ledger`], and every question is asked of those.
//! Both count each row once, so a join that returns a row twice cannot double the stock.

mod dispense;
mod ledger;
mod lots;
mod quantity;

pub use dispense::{Allocation, AllocationLine, Course, Dispensed, Removal, RemovalKind, Request};
pub use ledger::{
    CountVariance, Ledger, Movement, MovementKind, Postable, StockUnit, count_variance,
    packs_to_units,
};
pub use lots::{Lot, LotStatus, LotStatusChange, Shelf};
pub use quantity::{Balance, Quantity, QuantityError};

use std::{
    collections::{HashMap, hash_map::Entry},
    fmt,
};

use uuid::Uuid;

/// Two rows with one id and different contents.
///
/// Not a duplicate: two answers to what one row was. Picking either would decide a balance, or
/// whether a carton is recalled, by the order a query happened to return them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Conflict {
    id: Uuid,
    row: &'static str,
    unanswerable: &'static str,
}

impl fmt::Display for Conflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            id,
            row,
            unanswerable,
        } = self;
        write!(
            f,
            "{row} {id} was supplied twice with different contents, so there is no one answer for {unanswerable}."
        )
    }
}

impl std::error::Error for Conflict {}

/// The rows, each once and in the order they came.
fn once<T: PartialEq>(
    rows: impl IntoIterator<Item = T>,
    id_of: impl Fn(&T) -> Uuid,
    row: &'static str,
    unanswerable: &'static str,
) -> Result<Vec<T>, Conflict> {
    let mut unique: Vec<T> = Vec::new();
    let mut seen = HashMap::new();
    for candidate in rows {
        let id = id_of(&candidate);
        match seen.entry(id) {
            Entry::Vacant(slot) => {
                slot.insert(unique.len());
                unique.push(candidate);
            }
            Entry::Occupied(slot) => {
                if unique.get(*slot.get()) != Some(&candidate) {
                    return Err(Conflict {
                        id,
                        row,
                        unanswerable,
                    });
                }
            }
        }
    }
    Ok(unique)
}
