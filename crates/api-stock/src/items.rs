//! The catalogue: what the practice keeps on its shelves, what it is counted in, and when to order more.

use openrunic_api_core::{
    Body, Caller, Change, Created, Direction, Flag, Id, Json, Page, Paging, Permission, Problem,
    Query, Resource, Route,
};
use openrunic_database::{Filter, tables::stock::StockItem};
use openrunic_inventory::StockUnit;
use openrunic_schema::{Broken, Instant, Rules};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    fields::{MOST, kept_exactly, maybe_trimmed, not_blank, sought, trimmed},
    path,
};

/// Every unit an item can be counted in.
pub const UNITS: [StockUnit; 9] = [
    StockUnit::Each,
    StockUnit::Tablet,
    StockUnit::Capsule,
    StockUnit::Millilitre,
    StockUnit::Milligram,
    StockUnit::Dose,
    StockUnit::Vial,
    StockUnit::Gram,
    StockUnit::Patch,
];

/// What a unit looks like. The crate that knows the units publishes nothing, so it is said here.
fn unit(_: &mut SchemaGenerator) -> Schema {
    json_schema!({ "type": "string", "enum": UNITS })
}

/// Which items to list.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockItemQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// With this in their code or their name, in capitals or not.
    #[serde(default, deserialize_with = "sought")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 100))]
    pub q: Option<String>,
    /// Only those that are still kept, or only those that are not.
    pub active: Option<Flag>,
    /// Only controlled substances, or everything but them.
    pub controlled: Option<Flag>,
    /// Counted in this unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "unit")]
    pub unit: Option<StockUnit>,
    /// What to sort by.
    #[serde(default)]
    pub sort: StockItemSort,
    /// Which way.
    #[serde(default)]
    pub order: Direction,
}

/// What the catalogue can be sorted by.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StockItemSort {
    /// By name.
    #[default]
    Name,
    /// By the practice's own code.
    Sku,
    /// By when they were added.
    CreatedAt,
}

/// Something the practice begins to keep.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewStockItem {
    /// The practice's own code for it, which is what it orders by. It stays what it is.
    #[serde(deserialize_with = "trimmed")]
    #[schemars(length(min = 1, max = 64))]
    pub sku: String,
    /// What it is called.
    #[serde(deserialize_with = "trimmed")]
    #[schemars(length(min = 1, max = 200))]
    pub name: String,
    /// What it is counted in, and handed out in. It stays what it is, because it says what every
    /// quantity in the ledger means.
    #[schemars(schema_with = "unit")]
    pub unit: StockUnit,
    /// The RxNorm code, for a medicine.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub rxnorm_code: Option<String>,
    /// The NDC code, which names one package of it.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub ndc_code: Option<String>,
    /// The CVX code, for a vaccine.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 16))]
    pub cvx_code: Option<String>,
    /// How many units are in one pack of the supplier. Without this a delivery cannot be booked in packs.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0), range(max = MOST))]
    pub pack_size: Option<f64>,
    /// How little of it is left when it is time to order more. Zero is a level like any other: tell me
    /// when the shelf is empty. Without one it is never on the list of what to order.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = HIGHEST_LEVEL))]
    pub reorder_level: Option<f64>,
    /// Whether it is a controlled substance. Then somebody has to watch when it is destroyed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controlled: Option<bool>,
    /// The schedule, when it is a controlled substance.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 8))]
    pub controlled_schedule: Option<String>,
    /// Whether the practice still keeps it. It does unless something else is said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
}

/// The highest level the column has room for.
const HIGHEST_LEVEL: i64 = 999_999_999_999;

impl Rules for NewStockItem {
    fn check(&self, broken: &mut Broken<'_>) {
        let texts = [
            ("sku", Some(&self.sku)),
            ("name", Some(&self.name)),
            ("rxnormCode", self.rxnorm_code.as_ref()),
            ("ndcCode", self.ndc_code.as_ref()),
            ("cvxCode", self.cvx_code.as_ref()),
            ("controlledSchedule", self.controlled_schedule.as_ref()),
        ];
        not_blank(broken, texts);
        if let Some(pack_size) = self.pack_size {
            kept_exactly(broken, "packSize", pack_size);
        }
    }
}

/// What to change about an item. What is not mentioned stays as it is.
///
/// Neither its code nor its unit is among it. The practice orders by the one, and the other says what
/// every quantity in the ledger means: called boxes instead of tablets, everything that was ever counted
/// would be a different amount.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockItemChange {
    /// What it is called.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 200))]
    pub name: Option<String>,
    /// The RxNorm code, for a medicine.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub rxnorm_code: Option<String>,
    /// The NDC code, which names one package of it.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub ndc_code: Option<String>,
    /// The CVX code, for a vaccine.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 16))]
    pub cvx_code: Option<String>,
    /// How many units are in one pack of the supplier. What was booked in before stays as it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0), range(max = MOST))]
    pub pack_size: Option<f64>,
    /// How little of it is left when it is time to order more.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = HIGHEST_LEVEL))]
    pub reorder_level: Option<f64>,
    /// Whether it is a controlled substance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controlled: Option<bool>,
    /// The schedule, when it is a controlled substance.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 8))]
    pub controlled_schedule: Option<String>,
    /// Whether the practice still keeps it. One it does not keep stays in the catalogue, because what
    /// was done with it stays in the ledger.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
}

impl Rules for StockItemChange {
    fn check(&self, broken: &mut Broken<'_>) {
        let texts = [
            ("name", self.name.as_ref()),
            ("rxnormCode", self.rxnorm_code.as_ref()),
            ("ndcCode", self.ndc_code.as_ref()),
            ("cvxCode", self.cvx_code.as_ref()),
            ("controlledSchedule", self.controlled_schedule.as_ref()),
        ];
        not_blank(broken, texts);
        if let Some(pack_size) = self.pack_size {
            kept_exactly(broken, "packSize", pack_size);
        }
    }
}

/// Something the practice keeps. How much there is of it is not here: that is a question about one site
/// on one day, see [`balances`](crate::balances).
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockItemAnswer {
    /// Which one.
    pub id: Uuid,
    /// The practice's own code for it.
    pub sku: String,
    /// What it is called.
    pub name: String,
    /// What it is counted in.
    pub unit: String,
    /// The RxNorm code, for a medicine.
    pub rxnorm_code: Option<String>,
    /// The NDC code, which names one package of it.
    pub ndc_code: Option<String>,
    /// The CVX code, for a vaccine.
    pub cvx_code: Option<String>,
    /// How many units are in one pack of the supplier.
    pub pack_size: Option<f64>,
    /// How little of it is left when it is time to order more. Without one it is never on that list.
    pub reorder_level: Option<f64>,
    /// Whether it is a controlled substance.
    pub controlled: bool,
    /// The schedule, when it is a controlled substance.
    pub controlled_schedule: Option<String>,
    /// Whether the practice still keeps it.
    pub active: bool,
    /// When it was added.
    pub created_at: Instant,
    /// When anything about it was changed last.
    pub updated_at: Instant,
}

impl From<StockItem> for StockItemAnswer {
    fn from(row: StockItem) -> Self {
        Self {
            id: row.id,
            sku: row.sku,
            name: row.name,
            unit: row.unit,
            rxnorm_code: row.rxnorm_code,
            ndc_code: row.ndc_code,
            cvx_code: row.cvx_code,
            pack_size: row.pack_size,
            reorder_level: row.reorder_level,
            controlled: row.controlled,
            controlled_schedule: row.controlled_schedule,
            active: row.active,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

const ITEMS: Resource = Resource {
    path: path::ITEMS,
    one: "stock item",
    many: "stock items",
    operation: "StockItem",
    tag: "inventory",
    read: Permission::InventoryRead,
    write: Permission::InventoryWrite,
};

pub(crate) fn routes() -> Vec<Route> {
    vec![
        ITEMS.list(list).describe(
            "The catalogue screen is `active=true`; `q` matches the sku and the name, folded. Neither \
             `sku` nor `unit` can be amended: the sku is what the practice orders against, and the unit \
             is what every quantity already in the ledger means.",
        ),
        ITEMS
            .create(add)
            .says(409, "That sku belongs to another stock item."),
        ITEMS.read(read),
        ITEMS.update(amend),
    ]
}

async fn list(
    caller: &mut Caller,
    Query(query): Query<StockItemQuery>,
) -> Result<Json<Page<StockItemAnswer>>, Problem> {
    let filter = Filter::default()
        .maybe_is("active", query.active.map(bool::from))
        .maybe_is("controlled", query.controlled.map(bool::from))
        .maybe_is("unit", query.unit)
        .given(query.q, |filter, sought| {
            let with_it = |column| Filter::default().contains(column, &sought);
            filter.either([with_it("sku"), with_it("name")])
        });
    let order = match query.sort {
        StockItemSort::Name => query.order.of("name"),
        StockItemSort::Sku => query.order.of("sku"),
        StockItemSort::CreatedAt => query.order.of("createdAt"),
    };
    let page = caller
        .list::<StockItem>(&filter, &[order], query.paging)
        .await?;
    Ok(Json(page.map(StockItemAnswer::from)))
}

async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<StockItemAnswer>, Problem> {
    Ok(Json(caller.read::<StockItem>(id).await?.into()))
}

async fn add(
    caller: &mut Caller,
    Body(new): Body<NewStockItem>,
) -> Result<Created<StockItemAnswer>, Problem> {
    let item: StockItem = caller.insert(&new).await?;
    Ok(Created::at(path::item(item.id), item.into()))
}

async fn amend(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<StockItemChange>,
) -> Result<Json<StockItemAnswer>, Problem> {
    let item = caller.hold::<StockItem>(id).await?;
    Ok(Json(caller.update(item, &change).await?.into()))
}
