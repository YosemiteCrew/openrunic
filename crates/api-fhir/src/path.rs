//! Where everything is.
//!
//! A program asks at `path::resource("Patient", id)`, and the route itself is described with
//! `path::resource("Patient", "{id}")`. So neither can move without the other.

use std::fmt::Display;

/// Where all of it is: the address that programs are given.
pub const BASE: &str = "/fhir";

/// What this server can do, for a program that asks before it begins.
pub const METADATA: &str = "/fhir/metadata";

/// How a program is started and signed in, as SMART on FHIR has it.
pub const SMART_CONFIGURATION: &str = "/fhir/.well-known/smart-configuration";

/// Where a program asks for everything the practice has.
pub const EXPORT: &str = "/fhir/$export";

/// Where a program asks for everything about the patients, and nothing about the practice itself.
pub const PATIENT_EXPORT: &str = "/fhir/Patient/$export";

/// What an export has in it. It is given up at the same address.
#[must_use]
pub fn export_status(id: impl Display) -> String {
    format!("{BASE}/$export-status/{id}")
}

/// What an export has of one kind of resource.
#[must_use]
pub fn export_file(id: impl Display, kind: &str) -> String {
    format!("{BASE}/$export-file/{id}/{kind}")
}

/// Every resource of a kind: where they are searched, and where a new one is sent.
#[must_use]
pub fn resources(kind: &str) -> String {
    format!("{BASE}/{kind}")
}

/// One resource.
#[must_use]
pub fn resource(kind: &str, id: impl Display) -> String {
    format!("{BASE}/{kind}/{id}")
}
