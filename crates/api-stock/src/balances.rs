//! How much there is: of one item, of what is about to go off, and of what has to be ordered.
//!
//! None of it is stored. Each of these adds up every movement at the site from the first one on.

use jiff::{SignedDuration, civil::Date};
use openrunic_api_core::{
    About, Caller, Event, Id, Json, Method, Permission, Problem, Query, Route, needs,
};
use openrunic_database::{
    Filter, Order,
    tables::{
        Table,
        practice::Facility,
        stock::{StockItem, StockLotStatus},
    },
};
use openrunic_inventory::{Lot, Quantity};
use openrunic_schema::Day;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    fields::{figure, stored},
    path,
    shelf::{Stock, day, status_of},
};

/// Where to look, and on which day.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceQuery {
    /// At this site.
    pub facility_id: Uuid,
    /// On this day. Today at the site, unless one is said.
    pub as_of: Option<Day>,
}

/// What is about to go off, and where.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpiringQuery {
    /// At this site.
    pub facility_id: Uuid,
    /// Counted from this day. Today at the site, unless one is said.
    pub as_of: Option<Day>,
    /// Only of this item.
    pub item_id: Option<Uuid>,
    /// Within so many days.
    #[serde(default = "a_month")]
    #[schemars(range(max = 365))]
    pub days: u32,
}

const fn a_month() -> u32 {
    30
}

/// What a site has of one item.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemStock {
    /// The item.
    pub item_id: Uuid,
    /// The site.
    pub facility_id: Uuid,
    /// The day that was asked about.
    pub as_of: Day,
    /// Everything that is there, also what has gone off or was recalled. Whoever clears the shelf needs
    /// this, and nobody should order by it.
    pub on_hand: f64,
    /// What could be handed out.
    pub usable: f64,
    /// Whether that is little enough to order more.
    pub needs_reorder: bool,
    /// The cartons that may be used, in the order they would be: what goes off first comes first.
    pub lots: Vec<LotBalance>,
    /// All others, each with the reason. One that has not come yet has none, because nothing is wrong
    /// with it.
    pub unusable: Vec<LotBalance>,
}

/// How much is in one carton.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotBalance {
    /// The carton.
    pub lot_id: Uuid,
    /// The number printed on it.
    pub lot_number: String,
    /// What state it was in on that day.
    pub status: StockLotStatus,
    /// The last day it may be used, as printed on it.
    pub expires_on: Option<Day>,
    /// When it was opened. It is always missing, because there is no way to say so yet.
    pub opened_on: Option<Day>,
    /// When it came.
    pub received_on: Day,
    /// How much is in it. It is less than nothing when more was taken out than was ever booked in, which
    /// is something to look into.
    pub on_hand: f64,
    /// The last day it may be used: what is printed on it, or so many days after it was opened,
    /// whichever comes first.
    pub last_usable_day: Option<Day>,
    /// Why nothing may be taken from it, as a sentence.
    pub unusable_reason: Option<String>,
}

/// What goes off soon.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpiringStock {
    /// The day it was counted from.
    pub as_of: Day,
    /// The last day that was looked at.
    pub through: Day,
    /// The cartons, the most urgent first.
    pub data: Vec<ExpiringLot>,
}

/// A carton that goes off soon.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpiringLot {
    /// The carton, and how much is in it.
    #[serde(flatten)]
    pub lot: LotBalance,
    /// What is in it.
    pub item_id: Uuid,
}

/// What has to be ordered.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReorderList {
    /// The day that was asked about.
    pub as_of: Day,
    /// The items, by name.
    pub data: Vec<ItemToOrder>,
}

/// An item of which there is not enough left.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemToOrder {
    /// The item.
    pub item_id: Uuid,
    /// The practice's own code for it.
    pub sku: String,
    /// What it is called.
    pub name: String,
    /// What it is counted in.
    pub unit: String,
    /// How little of it is left when it is time to order more.
    pub reorder_level: f64,
    /// Everything that is there. A lot of it and little that is usable means that there is something to
    /// clear away.
    pub on_hand: f64,
    /// What could be handed out.
    pub usable: f64,
}

pub(crate) fn routes() -> Vec<Route> {
    let about = About {
        operation: "",
        tag: "inventory",
        summary: "",
        description: "",
        answers: &[],
    };
    let stock_of_item = Route::new(
        Method::GET,
        path::stock_of("{id}"),
        needs(Permission::InventoryRead, stock_of_item),
        About {
            operation: "readStockItemBalance",
            summary: "What is on the shelf for one item at one site.",
            description: "Publishes `onHand` and `usable` separately, because they answer different \
                questions: `onHand` is what is physically present, expired and quarantined stock \
                included, and `usable` is what an allocation would actually hand out. `needsReorder` \
                judges against the second, deliberately - an item with a hundred units in an expired lot \
                can supply nobody.",
            answers: &[(200, "The balance, and the lots behind it.")],
            ..about
        },
    );
    let expiring = Route::new(
        Method::GET,
        path::EXPIRING,
        needs(Permission::InventoryRead, expiring),
        About {
            operation: "listExpiringStock",
            summary: "Lots about to go off that still hold something.",
            description: "Already-expired lots are excluded rather than listed first: they are waste to \
                dispose of, not stock to use up, and mixing the two puts two different jobs under one \
                heading. Lots at zero are dropped for the same reason - an empty lot expiring next week \
                is not work.",
            answers: &[(200, "The tray, soonest first.")],
            ..about
        },
    );
    let reorder = Route::new(
        Method::GET,
        path::REORDER,
        needs(Permission::InventoryRead, reorder),
        About {
            operation: "listReorderStock",
            summary: "Items whose usable stock has fallen to their reorder level.",
            description: "Inclusive: the reorder level is the quantity at which somebody should already \
                be ordering, not the last one before it. Both `onHand` and `usable` are returned, because \
                the gap between them is itself the finding.",
            answers: &[(200, "What to order.")],
            ..about
        },
    );
    vec![
        stock_of_item.id_is("Stock item id (UUIDv7)."),
        expiring.says(404, "No such facility."),
        reorder.says(404, "No such facility."),
    ]
}

async fn stock_of_item(
    caller: &mut Caller,
    Id(id): Id,
    Query(query): Query<BalanceQuery>,
) -> Result<Json<ItemStock>, Problem> {
    let site = query.facility_id;
    let stock = Stock::at(caller, site, Some(id)).await?;
    let item = caller.read::<StockItem>(id).await?;
    let day = day(caller, site, query.as_of).await?;

    let Stock { shelf, ledger, .. } = &stock;
    let usable = shelf.fefo(*day);
    let lots = usable.iter().map(|lot| stock.balance_of(lot, day));
    let others = shelf.lots().iter().filter(|lot| !usable.contains(lot));
    let level = item.reorder_level.map(level).transpose()?;
    let answer = ItemStock {
        item_id: id,
        facility_id: site,
        as_of: day,
        on_hand: figure(ledger.item_balance(id, *day))?,
        usable: figure(shelf.usable_balance(ledger, id, *day))?,
        needs_reorder: shelf.needs_reorder(ledger, id, level, *day),
        lots: lots.collect::<Result<_, _>>()?,
        unusable: others
            .map(|lot| stock.balance_of(lot, day))
            .collect::<Result<_, _>>()?,
    };
    asked(caller, StockItem::NAME, id, site, day);
    Ok(Json(answer))
}

async fn expiring(
    caller: &mut Caller,
    Query(query): Query<ExpiringQuery>,
) -> Result<Json<ExpiringStock>, Problem> {
    let site = query.facility_id;
    let stock = Stock::at(caller, site, query.item_id).await?;
    let day = day(caller, site, query.as_of).await?;

    let mut data = Vec::new();
    for lot in stock.shelf.expiring_within(*day, query.days) {
        let item_id = lot.item_id;
        let lot = stock.balance_of(lot, day)?;
        // An empty carton that goes off next week is no work for anybody, and a list full of them is one
        // that nobody reads any more.
        if lot.on_hand > 0.0 {
            data.push(ExpiringLot { lot, item_id });
        }
    }
    asked(caller, Facility::NAME, site, site, day);
    let through = day.checked_add(SignedDuration::from_hours(24 * i64::from(query.days)));
    Ok(Json(ExpiringStock {
        as_of: day,
        through: through.unwrap_or(Date::MAX).into(),
        data,
    }))
}

async fn reorder(
    caller: &mut Caller,
    Query(query): Query<BalanceQuery>,
) -> Result<Json<ReorderList>, Problem> {
    let site = query.facility_id;
    let Stock { shelf, ledger, .. } = Stock::at(caller, site, None).await?;
    let day = day(caller, site, query.as_of).await?;
    let kept = Filter::default().is("active", true);
    let items = caller
        .all::<StockItem>(&kept, &[Order::Rising("name")])
        .await?;

    let mut data = Vec::new();
    for item in items {
        // An item without a level is one that nobody wants to be told about, which is not the same as one
        // to order when nothing is left of it.
        let Some(reorder_level) = item.reorder_level else {
            continue;
        };
        if shelf.needs_reorder(&ledger, item.id, Some(level(reorder_level)?), *day) {
            data.push(ItemToOrder {
                item_id: item.id,
                sku: item.sku,
                name: item.name,
                unit: item.unit,
                reorder_level,
                on_hand: figure(ledger.item_balance(item.id, *day))?,
                usable: figure(shelf.usable_balance(&ledger, item.id, *day))?,
            });
        }
    }
    asked(caller, Facility::NAME, site, site, day);
    Ok(Json(ReorderList { as_of: day, data }))
}

/// A reorder level as the ledger counts. The column has room for a higher one than the ledger has for a
/// figure, and such a level is taken for the highest figure there is.
fn level(level: f64) -> Result<Quantity, Problem> {
    stored(level.min(crate::fields::MOST as f64))
}

impl Stock {
    /// What a carton is, and how much is in it.
    fn balance_of(&self, lot: &Lot, day: Day) -> Result<LotBalance, Problem> {
        Ok(LotBalance {
            lot_id: lot.id,
            lot_number: lot.lot_number.clone(),
            status: status_of(lot, day),
            expires_on: lot.expires_on.map(Day::from),
            opened_on: lot.opened_on.map(Day::from),
            received_on: lot.received_on.into(),
            on_hand: figure(self.ledger.lot_balance(lot.id, *day))?,
            last_usable_day: lot.last_usable_day(*day).map(Day::from),
            unusable_reason: lot.unusable_reason(*day),
        })
    }
}

/// Writes down that somebody asked how much there is. The rows that were read do not say so.
fn asked(caller: &mut Caller, target: &'static str, id: Uuid, site: Uuid, day: Day) {
    caller.note(Event {
        action: "stock.balance.read",
        target,
        id: id.to_string(),
        chart: None,
        facility: Some(site),
        metadata: json!({ "asOf": day }),
    });
}
