//! Where everything is.
//!
//! An app asks at `path::payment(id)`, and the route itself is described with `path::payment("{id}")`.
//! So neither can move without the other.

use std::fmt::Display;

/// Every payment.
pub const PAYMENTS: &str = "/bff/v0/payments";

/// Every statement.
pub const STATEMENTS: &str = "/bff/v0/statements";

/// Which unpaid balances have to be chased today. Under the address of the statements it would be taken
/// for the identifier of one.
pub const WORKLIST: &str = "/bff/v0/collections/worklist";

/// What a patient owes altogether.
#[must_use]
pub fn balance(patient: impl Display) -> String {
    format!("/bff/v0/patients/{patient}/balance")
}

/// One payment.
#[must_use]
pub fn payment(id: impl Display) -> String {
    format!("{PAYMENTS}/{id}")
}

/// What one payment was applied to.
#[must_use]
pub fn allocations(id: impl Display) -> String {
    format!("{PAYMENTS}/{id}/allocations")
}

/// Where a payment that was pending is posted.
#[must_use]
pub fn post_payment(id: impl Display) -> String {
    format!("{PAYMENTS}/{id}/post")
}

/// Where a payment is voided.
#[must_use]
pub fn void_payment(id: impl Display) -> String {
    format!("{PAYMENTS}/{id}/void")
}

/// Where a payment is refunded.
#[must_use]
pub fn refund_payment(id: impl Display) -> String {
    format!("{PAYMENTS}/{id}/refund")
}

/// One statement.
#[must_use]
pub fn statement(id: impl Display) -> String {
    format!("{STATEMENTS}/{id}")
}

/// What one statement is made of, visit by visit.
#[must_use]
pub fn statement_lines(id: impl Display) -> String {
    format!("{STATEMENTS}/{id}/lines")
}

/// Where a draft becomes a statement that can be sent.
#[must_use]
pub fn generate_statement(id: impl Display) -> String {
    format!("{STATEMENTS}/{id}/generate")
}

/// Where a statement is sent for the first time.
#[must_use]
pub fn send_statement(id: impl Display) -> String {
    format!("{STATEMENTS}/{id}/send")
}

/// Where the next notice about a statement goes out.
#[must_use]
pub fn send_notice(id: impl Display) -> String {
    format!("{STATEMENTS}/{id}/notice")
}

/// Where the practice agrees not to chase a balance for a while.
#[must_use]
pub fn hold_statement(id: impl Display) -> String {
    format!("{STATEMENTS}/{id}/hold")
}

/// Where the practice gives a balance up.
#[must_use]
pub fn write_off_statement(id: impl Display) -> String {
    format!("{STATEMENTS}/{id}/write-off")
}
