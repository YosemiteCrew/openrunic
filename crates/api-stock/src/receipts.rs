//! A delivery arrives.

use openrunic_api_core::{About, Body, Caller, Created, Method, Permission, Problem, Route, needs};
use openrunic_database::{
    Filter, Order,
    tables::stock::{
        StockItem, StockLot, StockLotStatus, StockLotStatusChange, StockMovement, StockPostingKind,
    },
};
use openrunic_inventory::{Movement, MovementKind, Quantity, packs_to_units};
use openrunic_schema::{Broken, Day, Rules};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    fields::{MOST, kept_exactly, maybe_trimmed, not_blank, quantity, refused, stored, trimmed},
    path,
    postings::{Act, StockPostingAnswer, post},
    shelf::Ends,
};

/// A delivery to book in.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewReceipt {
    /// Where it arrived.
    pub facility_id: Uuid,
    /// The day it arrived. It is asked for and not guessed: today would be wrong for whoever books in
    /// what came yesterday, and nothing could tell a wrong day from a right one afterwards.
    pub occurred_on: Day,
    /// Whatever else there is to say.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 500))]
    pub note: Option<String>,
    /// The number of the packing slip.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 120))]
    pub reference: Option<String>,
    /// What was in it.
    #[schemars(length(min = 1, max = 100))]
    pub lines: Vec<ReceiptLine>,
}

/// One carton of a delivery. How much is in it is said in one of two ways, and never in both.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(
    untagged,
    expecting = "expected a line with either packs or a quantity"
)]
pub enum ReceiptLine {
    /// In the packs of the supplier, which are counted out into units once, here.
    Packs {
        /// The carton.
        #[serde(flatten)]
        carton: Carton,
        /// How many packs.
        #[schemars(extend("exclusiveMinimum" = 0), range(max = MOST))]
        packs: f64,
    },
    /// In what the item is counted in.
    Units {
        /// The carton.
        #[serde(flatten)]
        carton: Carton,
        /// How many units.
        #[schemars(extend("exclusiveMinimum" = 0), range(max = MOST))]
        quantity: f64,
    },
}

/// What stands on a carton.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Carton {
    /// What is in it.
    pub item_id: Uuid,
    /// The number printed on it. When there is a carton of this item with this number at the site
    /// already, this is a second delivery into the same one. What else is said about it then changes nothing.
    #[serde(deserialize_with = "trimmed")]
    #[schemars(length(min = 1, max = 64))]
    pub lot_number: String,
    /// The last day it may be used, as printed on it. Left out means that it does not go off, which is
    /// not the same as a day that is far away.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_on: Option<Day>,
    /// How many days it may be used once it is open. It is kept with the carton and ends nothing yet, because there is no way
    /// to say that a carton was opened.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 3650))]
    pub beyond_use_days: Option<i32>,
    /// Who made it.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 200))]
    pub manufacturer: Option<String>,
    /// The NDC code of the package that came, which can be another than usual.
    #[serde(default, deserialize_with = "maybe_trimmed")]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub ndc_code: Option<String>,
    /// The day it came, when that is not the day of the delivery.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received_on: Option<Day>,
}

impl ReceiptLine {
    /// The carton, whichever way its content is counted.
    #[must_use]
    pub const fn carton(&self) -> &Carton {
        match self {
            Self::Packs { carton, .. } | Self::Units { carton, .. } => carton,
        }
    }
}

impl Rules for ReceiptLine {
    fn check(&self, broken: &mut Broken<'_>) {
        let (path, figure) = match self {
            Self::Packs { packs, .. } => ("packs", *packs),
            Self::Units { quantity, .. } => ("quantity", *quantity),
        };
        kept_exactly(broken, path, figure);
        let carton = self.carton();
        let texts = [
            ("lotNumber", Some(&carton.lot_number)),
            ("manufacturer", carton.manufacturer.as_ref()),
            ("ndcCode", carton.ndc_code.as_ref()),
        ];
        not_blank(broken, texts);
    }
}

impl Rules for NewReceipt {
    fn check(&self, broken: &mut Broken<'_>) {
        let texts = [
            ("note", self.note.as_ref()),
            ("reference", self.reference.as_ref()),
        ];
        not_blank(broken, texts);
        for (place, line) in self.lines.iter().enumerate() {
            broken.within(&format!("lines.{place}"), line);
        }
    }
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::POST,
        path::RECEIPTS,
        needs(Permission::InventoryWrite, receive),
        About {
            operation: "receiveStock",
            tag: "inventory",
            summary: "Book in a delivery.",
            description: "A line gives exactly one of `packs` and `quantity`; `packs` is converted once, \
                here, and an item with no pack size refuses it rather than treating four boxes as four \
                tablets. A lot number this site already knows posts against the existing lot instead of \
                creating a second one, because the same carton number arriving twice is a second delivery \
                into the same box.",
            answers: &[(201, "The posting, with every ledger line it wrote.")],
        },
    )
    .says(404, "No such stock item.")
}

/// A carton that is new at a site. Its fields are the columns.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NewLot<'a> {
    #[serde(flatten)]
    carton: &'a Carton,
    facility_id: Uuid,
}

async fn receive(
    caller: &mut Caller,
    Body(new): Body<NewReceipt>,
) -> Result<Created<StockPostingAnswer>, Problem> {
    let actor = caller.user().await?;
    let site = new.facility_id;
    // A carton that is new cannot be held, because it is not there yet. The item can. So when two
    // deliveries bring the same new carton at once, the second waits and finds what the first has added.
    let items = new.lines.iter().map(|line| line.carton().item_id);
    let items = Filter::default().is_one_of("id", items);
    let items = caller.hold_all::<StockItem>(&items).await?;
    let mut lots = known(caller, site, &new.lines).await?;
    let mut ends = last_lines(caller, &lots).await?;

    let mut movements = Vec::new();
    for (place, line) in new.lines.iter().enumerate() {
        let carton = line.carton();
        let item = items.iter().find(|item| item.id == carton.item_id);
        let item = item.ok_or_else(|| Problem::not_found("No such stock item."))?;
        let quantity = units(item, line, place)?;
        // Whatever this delivery has added is among them, so two lines about one new carton meet in it.
        let there = lots
            .iter()
            .find(|lot| lot.item_id == item.id && lot.lot_number == carton.lot_number);
        let lot_id = if let Some(lot) = there {
            lot.id
        } else {
            let lot = add(caller, carton, &new, actor).await?;
            let id = lot.id;
            lots.push(lot);
            id
        };
        movements.push(Movement {
            id: Uuid::now_v7(),
            lot_id,
            item_id: item.id,
            kind: MovementKind::Receipt,
            quantity,
            occurred_on: *new.occurred_on,
            actor_id: actor,
            corrects_movement_id: None,
            reason: None,
        });
    }

    let act = Act {
        reference: new.reference,
        note: new.note,
        ..Act::new(StockPostingKind::Receipt, site, new.occurred_on, actor)
    };
    let posting = caller.insert(&act).await?;
    let posting = post(caller, posting, movements, &mut ends, &[]).await?;
    Ok(Created::without_address(posting))
}

/// The cartons of a delivery that the site has already. Nobody else can write about them meanwhile.
async fn known(
    caller: &mut Caller,
    site: Uuid,
    lines: &[ReceiptLine],
) -> Result<Vec<StockLot>, Problem> {
    // It finds a few too many: the number of one line with the item of another. They are not looked at.
    let cartons = lines.iter().map(ReceiptLine::carton);
    let these = Filter::default()
        .is("facilityId", site)
        .is_one_of("itemId", cartons.clone().map(|carton| carton.item_id))
        .is_one_of("lotNumber", cartons.map(|carton| &carton.lot_number));
    let held = caller.hold_all::<StockLot>(&these).await?;
    Ok(held.iter().map(|lot| StockLot::clone(lot)).collect())
}

/// Where the ledger of each of these cartons ends. That is all a delivery has to know about what
/// happened to them before.
async fn last_lines(caller: &mut Caller, lots: &[StockLot]) -> Result<Ends, Problem> {
    let mut last = Vec::new();
    for lot in lots {
        let theirs = Filter::default()
            .is("facilityId", lot.facility_id)
            .is("lotId", lot.id);
        let order = [Order::Falling("lotSeq")];
        last.extend(caller.first::<StockMovement>(&theirs, &order).await?);
    }
    Ok(Ends::of(&last))
}

/// Adds a carton that is new at the site, and the first entry in the history of its states.
///
/// Without that entry the first change would also be the earliest thing known about it, and a carton that
/// came in August and was recalled in September would read as recalled in August too.
async fn add(
    caller: &mut Caller,
    carton: &Carton,
    delivery: &NewReceipt,
    actor: Uuid,
) -> Result<StockLot, Problem> {
    let received_on = carton.received_on.unwrap_or(delivery.occurred_on);
    let carton = Carton {
        received_on: Some(received_on),
        ..carton.clone()
    };
    let lot = NewLot {
        carton: &carton,
        facility_id: delivery.facility_id,
    };
    let lot: StockLot = caller.insert(&lot).await?;
    let first = json!({
        "status": StockLotStatus::Available, "effectiveOn": received_on, "lotSeq": 1, "actorId": actor,
    });
    let _: Vec<StockLotStatusChange> = caller.insert_parts(&lot, [first]).await?;
    Ok(lot)
}

/// How much came, in what the item is counted in.
///
/// Packs are counted out here and nowhere else, where somebody has the carton in their hands. An item
/// without a pack size is bought in the unit it is counted in, so nobody knows what four packs of it are.
/// To take them for four tablets would be a guess that nothing gives away.
fn units(item: &StockItem, line: &ReceiptLine, place: usize) -> Result<Quantity, Problem> {
    let packs = match line {
        ReceiptLine::Units {
            quantity: units, ..
        } => {
            return quantity(&format!("lines.{place}.quantity"), *units);
        }
        ReceiptLine::Packs { packs, .. } => *packs,
    };
    let path = format!("lines.{place}.packs");
    let Some(pack_size) = item.pack_size else {
        let (sku, unit) = (&item.sku, &item.unit);
        return Err(refused(
            "A delivery in packs needs the item to have a pack size.",
            path,
            format!("{sku} has no packSize; send the quantity in {unit} instead"),
        ));
    };
    let packs = quantity(&path, packs)?;
    let units = packs_to_units(packs, stored(pack_size)?);
    units.map_err(|error| {
        let detail = "The packs do not come to a quantity that can be kept.";
        refused(detail, path, error.to_string())
    })
}
