//! Where everything is.
//!
//! An app asks at `path::definition(id)`, and the route itself is described with
//! `path::definition("{id}")`. So neither can move without the other.

use std::fmt::Display;

/// Every version of every form.
pub const DEFINITIONS: &str = "/bff/v0/forms/definitions";

/// Everything that was filled in.
pub const SUBMISSIONS: &str = "/bff/v0/forms/submissions";

/// One version of a form.
#[must_use]
pub fn definition(id: impl Display) -> String {
    format!("{DEFINITIONS}/{id}")
}

/// Where a version of a form is published.
#[must_use]
pub fn publish_definition(id: impl Display) -> String {
    format!("{DEFINITIONS}/{id}/publish")
}

/// Where a version of a form is retired.
#[must_use]
pub fn retire_definition(id: impl Display) -> String {
    format!("{DEFINITIONS}/{id}/retire")
}

/// One form that was filled in.
#[must_use]
pub fn submission(id: impl Display) -> String {
    format!("{SUBMISSIONS}/{id}")
}

/// Where somebody says that a form is filled in.
#[must_use]
pub fn complete_submission(id: impl Display) -> String {
    format!("{SUBMISSIONS}/{id}/complete")
}

/// Where a form that was filled in is signed.
#[must_use]
pub fn sign_submission(id: impl Display) -> String {
    format!("{SUBMISSIONS}/{id}/sign")
}

/// Where a signed one is corrected.
#[must_use]
pub fn amend_submission(id: impl Display) -> String {
    format!("{SUBMISSIONS}/{id}/amend")
}
