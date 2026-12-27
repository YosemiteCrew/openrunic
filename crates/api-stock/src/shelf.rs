//! What the tables say about a shelf, in the terms of `openrunic-inventory`, which does the counting.

use std::collections::HashMap;

use openrunic_api_core::{Caller, Problem, day_in};
use openrunic_database::{
    Filter, Order,
    tables::{
        practice::Facility,
        stock::{StockLot, StockLotStatus, StockLotStatusChange, StockMovement, StockMovementKind},
    },
};
use openrunic_inventory::{Ledger, Lot, LotStatus, LotStatusChange, Movement, MovementKind, Shelf};
use openrunic_schema::Day;
use uuid::Uuid;

use crate::fields::stored;

/// Some cartons, and everything that ever happened to them.
pub(crate) struct Stock {
    /// The cartons.
    pub(crate) shelf: Shelf,
    /// What happened to them, which is how much is in them.
    pub(crate) ledger: Ledger,
    /// Where the ledger of each of them ends.
    pub(crate) ends: Ends,
}

/// The last place that is taken in the ledger of each carton. The next line takes the one after it.
#[derive(Default)]
pub(crate) struct Ends(HashMap<Uuid, i32>);

impl Ends {
    /// Where these movements end.
    pub(crate) fn of<'a>(movements: impl IntoIterator<Item = &'a StockMovement>) -> Self {
        let mut ends = Self::default();
        for movement in movements {
            let end = ends.0.entry(movement.lot_id).or_default();
            *end = movement.lot_seq.max(*end);
        }
        ends
    }

    /// The next free place, which is taken from now on.
    pub(crate) fn next(&mut self, lot: Uuid) -> i32 {
        let end = self.0.entry(lot).or_default();
        *end += 1;
        *end
    }
}

impl Stock {
    /// What a site has, or what it has of one item, to look at it.
    pub(crate) async fn at(
        caller: &mut Caller,
        site: Uuid,
        item: Option<Uuid>,
    ) -> Result<Self, Problem> {
        let there = there(site, item);
        let order = [Order::Rising("receivedOn")];
        let lots = caller.all::<StockLot>(&there, &order).await?;
        Self::of(caller, &lots, &there).await
    }

    /// What a site has of one item, to take something from it.
    ///
    /// Nobody else can take anything from these cartons meanwhile. Without that two people could both be
    /// given the last tablet, because each would find it in the ledger.
    pub(crate) async fn held_at(
        caller: &mut Caller,
        site: Uuid,
        item: Uuid,
    ) -> Result<Self, Problem> {
        let there = there(site, Some(item));
        let held = caller.hold_all::<StockLot>(&there).await?;
        let mut lots: Vec<StockLot> = held.iter().map(|lot| StockLot::clone(lot)).collect();
        lots.sort_by_key(|lot| (lot.received_on, lot.id));
        Self::of(caller, &lots, &there).await
    }

    /// These cartons of a site, whatever is in them, to write about them. Nobody else can meanwhile.
    ///
    /// Those that are not there, or are at another site, are missing.
    pub(crate) async fn held(
        caller: &mut Caller,
        site: Uuid,
        lots: &[Uuid],
    ) -> Result<Self, Problem> {
        let these = Filter::default()
            .is("facilityId", site)
            .is_one_of("id", lots);
        let held = caller.hold_all::<StockLot>(&these).await?;
        let lots: Vec<StockLot> = held.iter().map(|lot| StockLot::clone(lot)).collect();
        let theirs = Filter::default()
            .is("facilityId", site)
            .is_one_of("lotId", lots.iter().map(|lot| lot.id));
        Self::of(caller, &lots, &theirs).await
    }

    /// These cartons, and every movement that matches.
    ///
    /// There is no limit on how many that are. The balance of a part of the ledger is a wrong number that
    /// looks like any other.
    async fn of(
        caller: &mut Caller,
        lots: &[StockLot],
        movements: &Filter,
    ) -> Result<Self, Problem> {
        let shelf = Shelf::new(on_the_shelf(caller, lots).await?).map_err(Problem::internal)?;
        let order = [Order::Rising("occurredOn")];
        let movements = caller.all::<StockMovement>(movements, &order).await?;
        let ends = Ends::of(&movements);
        let movements: Vec<_> = movements
            .into_iter()
            .map(in_the_ledger)
            .collect::<Result<_, _>>()?;
        let ledger = Ledger::new(movements).map_err(Problem::internal)?;
        Ok(Self {
            shelf,
            ledger,
            ends,
        })
    }

    /// One of these cartons.
    pub(crate) fn lot(&self, id: Uuid) -> Option<&Lot> {
        self.shelf.lots().iter().find(|lot| lot.id == id)
    }
}

/// Everything at a site, or everything of one item there. It fits the cartons and their movements alike.
fn there(site: Uuid, item: Option<Uuid>) -> Filter {
    Filter::default()
        .is("facilityId", site)
        .maybe_is("itemId", item)
}

/// The order in which a carton went from one state to the next. Two changes on one day are told apart by
/// their place.
pub(crate) const AS_IT_HAPPENED: [Order; 2] =
    [Order::Rising("effectiveOn"), Order::Rising("lotSeq")];

/// These cartons with every state they were ever in, in the same order.
pub(crate) async fn on_the_shelf(
    caller: &mut Caller,
    lots: &[StockLot],
) -> Result<Vec<Lot>, Problem> {
    let changes = caller
        .parts::<StockLot, StockLotStatusChange>(lots, &AS_IT_HAPPENED)
        .await?;
    let mut histories: HashMap<Uuid, Vec<LotStatusChange>> = HashMap::new();
    for change in changes {
        histories
            .entry(change.lot_id)
            .or_default()
            .push(LotStatusChange {
                status: counted_as(change.status),
                effective_on: *change.effective_on,
            });
    }
    lots.iter()
        .map(|lot| {
            // The column would take a number below zero, and the days after the opening would then end
            // before it.
            let beyond_use_days = lot.beyond_use_days.map(u32::try_from).transpose();
            Ok(Lot {
                id: lot.id,
                item_id: lot.item_id,
                lot_number: lot.lot_number.clone(),
                status: counted_as(lot.status),
                status_history: histories.remove(&lot.id).unwrap_or_default(),
                expires_on: lot.expires_on.map(|day| *day),
                opened_on: lot.opened_on.map(|day| *day),
                beyond_use_days: beyond_use_days.map_err(Problem::internal)?,
                received_on: *lot.received_on,
            })
        })
        .collect()
}

/// What state a carton was in on a day.
///
/// The row knows only the state it is in now. A carton that was recalled on the tenth was good on the
/// first, and whoever reconciles the first has to be told so.
pub(crate) fn status_of(lot: &Lot, day: Day) -> StockLotStatus {
    match lot.status_at(*day) {
        LotStatus::Available => StockLotStatus::Available,
        LotStatus::Quarantined => StockLotStatus::Quarantined,
        LotStatus::Recalled => StockLotStatus::Recalled,
        LotStatus::Retired => StockLotStatus::Retired,
    }
}

const fn counted_as(status: StockLotStatus) -> LotStatus {
    match status {
        StockLotStatus::Available => LotStatus::Available,
        StockLotStatus::Quarantined => LotStatus::Quarantined,
        StockLotStatus::Recalled => LotStatus::Recalled,
        StockLotStatus::Retired => LotStatus::Retired,
    }
}

fn in_the_ledger(row: StockMovement) -> Result<Movement, Problem> {
    Ok(Movement {
        id: row.id,
        lot_id: row.lot_id,
        item_id: row.item_id,
        kind: match row.kind {
            StockMovementKind::Receipt => MovementKind::Receipt,
            StockMovementKind::Return => MovementKind::Return,
            StockMovementKind::TransferIn => MovementKind::TransferIn,
            StockMovementKind::CountSurplus => MovementKind::CountSurplus,
            StockMovementKind::Dispense => MovementKind::Dispense,
            StockMovementKind::Administer => MovementKind::Administer,
            StockMovementKind::Waste => MovementKind::Waste,
            StockMovementKind::TransferOut => MovementKind::TransferOut,
            StockMovementKind::CountShortfall => MovementKind::CountShortfall,
        },
        quantity: stored(row.quantity)?,
        occurred_on: *row.occurred_on,
        actor_id: row.actor_id,
        corrects_movement_id: row.corrects_movement_id,
        reason: row.reason,
    })
}

/// The day a question is about: the one that was asked for, or today at the site.
///
/// The site is read either way. One that is not there would otherwise look like one with empty shelves.
/// And today is the day where the stock is: in Los Angeles at five in the afternoon it is tomorrow
/// already by UTC, and a vial would be given up a day too early there.
pub(crate) async fn day(
    caller: &mut Caller,
    site: Uuid,
    asked: Option<Day>,
) -> Result<Day, Problem> {
    let site = caller.read::<Facility>(site).await?;
    asked.map_or_else(|| day_in(&site.timezone, caller.now()), Ok)
}
