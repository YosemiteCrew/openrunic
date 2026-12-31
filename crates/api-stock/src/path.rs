//! Where everything is.
//!
//! An app asks at `path::item(id)`, and the route itself is described with `path::item("{id}")`. So
//! neither can move without the other.

use std::fmt::Display;

/// Everything the practice keeps, as its catalogue lists it.
pub const ITEMS: &str = "/bff/v0/inventory/items";

/// The cartons at a site.
pub const LOTS: &str = "/bff/v0/inventory/lots";

/// What is about to go off.
pub const EXPIRING: &str = "/bff/v0/inventory/expiring";

/// What has to be ordered.
pub const REORDER: &str = "/bff/v0/inventory/reorder";

/// Where a delivery is booked in.
pub const RECEIPTS: &str = "/bff/v0/inventory/receipts";

/// Where something is handed to a patient to take away.
pub const DISPENSES: &str = "/bff/v0/inventory/dispenses";

/// Where a dose is given from stock.
pub const ADMINISTRATIONS: &str = "/bff/v0/inventory/administrations";

/// Where something is thrown away.
pub const WASTAGES: &str = "/bff/v0/inventory/wastages";

/// Where a count of the shelf is held against the ledger.
pub const COUNTS: &str = "/bff/v0/inventory/counts";

/// Where cartons are recalled, set aside, retired, or released again.
pub const STATUS_CHANGES: &str = "/bff/v0/inventory/status-changes";

/// One item of the catalogue.
#[must_use]
pub fn item(id: impl Display) -> String {
    format!("{ITEMS}/{id}")
}

/// What a site has of one item.
#[must_use]
pub fn stock_of(item: impl Display) -> String {
    format!("{ITEMS}/{item}/stock")
}
