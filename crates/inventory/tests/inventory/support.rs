//! Lots and movements to start from, and shorthand for the values in them.

use chrono::NaiveDate;
use openrunic_inventory::{Ledger, Lot, LotStatus, Movement, MovementKind, Quantity, Shelf};
use uuid::Uuid;

pub const TODAY: &str = "2026-08-17";
pub const ITEM: Uuid = id("item");

/// An id that sorts the way its name does.
pub const fn id(name: &str) -> Uuid {
    let (name, mut bytes, mut at) = (name.as_bytes(), [0; 16], 0);
    while at < name.len() {
        bytes[at] = name[at];
        at += 1;
    }
    Uuid::from_bytes(bytes)
}

pub fn day(date: &str) -> NaiveDate {
    date.parse().unwrap()
}

pub fn units(figure: f64) -> Quantity {
    Quantity::exact(figure).unwrap()
}

pub fn lot(name: &str) -> Lot {
    Lot {
        id: id(name),
        item_id: ITEM,
        lot_number: format!("LOT-{name}"),
        status: LotStatus::Available,
        status_history: Vec::new(),
        expires_on: None,
        opened_on: None,
        beyond_use_days: None,
        received_on: day("2026-01-01"),
    }
}

pub fn expiring(name: &str, expires_on: &str) -> Lot {
    Lot {
        expires_on: Some(day(expires_on)),
        ..lot(name)
    }
}

/// A delivery of one lot on the first of January.
pub fn received(name: &str, lot: &str, figure: f64) -> Movement {
    Movement {
        id: id(name),
        lot_id: id(lot),
        item_id: ITEM,
        kind: MovementKind::Receipt,
        quantity: units(figure),
        occurred_on: day("2026-01-01"),
        actor_id: id("user"),
        corrects_movement_id: None,
        reason: None,
    }
}

pub fn moved(name: &str, lot: &str, kind: MovementKind, figure: f64) -> Movement {
    Movement {
        kind,
        ..received(name, lot, figure)
    }
}

pub fn shelf(lots: &[Lot]) -> Shelf {
    Shelf::new(lots.to_vec()).unwrap()
}

pub fn ledger(movements: &[Movement]) -> Ledger {
    Ledger::new(movements.to_vec()).unwrap()
}
