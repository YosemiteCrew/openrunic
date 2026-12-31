//! Where everything is.
//!
//! An app asks at `path::order(id)`, and the route itself is described with `path::order("{id}")`. So
//! neither can move without the other.

use std::fmt::Display;

/// Every order.
pub const ORDERS: &str = "/bff/v0/orders";

/// Every specimen.
pub const SPECIMENS: &str = "/bff/v0/specimens";

/// Every result report.
pub const RESULTS: &str = "/bff/v0/results";

/// Every imaging study.
pub const IMAGING_STUDIES: &str = "/bff/v0/imaging/studies";

/// The doses that the immunisation registry does not know about yet.
pub const PENDING_DOSES: &str = "/bff/v0/immunisations/registry/pending";

/// Where the message about some doses is built.
pub const REGISTRY_MESSAGE: &str = "/bff/v0/immunisations/registry/message";

/// Where it is recorded what the registry answered.
pub const REGISTRY_ACKNOWLEDGEMENT: &str = "/bff/v0/immunisations/registry/acknowledge";

/// One order.
#[must_use]
pub fn order(id: impl Display) -> String {
    format!("{ORDERS}/{id}")
}

/// Where an order is signed.
#[must_use]
pub fn sign_order(id: impl Display) -> String {
    format!("{ORDERS}/{id}/sign")
}

/// Where it is recorded that an order was sent.
#[must_use]
pub fn transmit_order(id: impl Display) -> String {
    format!("{ORDERS}/{id}/transmit")
}

/// Where an order is called off.
#[must_use]
pub fn cancel_order(id: impl Display) -> String {
    format!("{ORDERS}/{id}/cancel")
}

/// One specimen.
#[must_use]
pub fn specimen(id: impl Display) -> String {
    format!("{SPECIMENS}/{id}")
}

/// Where it is recorded that a specimen has arrived.
#[must_use]
pub fn receive_specimen(id: impl Display) -> String {
    format!("{SPECIMENS}/{id}/receive")
}

/// Where a specimen is turned down.
#[must_use]
pub fn reject_specimen(id: impl Display) -> String {
    format!("{SPECIMENS}/{id}/reject")
}

/// One result report.
#[must_use]
pub fn result(id: impl Display) -> String {
    format!("{RESULTS}/{id}")
}

/// The analytes of one result report.
#[must_use]
pub fn analytes(result: impl Display) -> String {
    format!("{RESULTS}/{result}/observations")
}

/// Where a result report is signed off.
#[must_use]
pub fn review_result(id: impl Display) -> String {
    format!("{RESULTS}/{id}/review")
}

/// One imaging study.
#[must_use]
pub fn imaging_study(id: impl Display) -> String {
    format!("{IMAGING_STUDIES}/{id}")
}
