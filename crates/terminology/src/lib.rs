//! Bring-your-own code systems.
//!
//! This crate ships a loader, value sets and a service over them. It ships no terminology content,
//! and it never will: the clinically useful code systems are licensed, per country and per
//! deployment, and redistributing them would be making somebody else's licensing decision for
//! them. The deployer supplies the file, [`load`] verifies it, and its manifest records who
//! attested to the licence.
//!
//! Nothing here opens a file, a socket or a database. Codes are read through [`CodeStore`], which
//! a list of [`Concept`]s already is, so a test and a deployment run the same service.

mod concept;
mod content_hash;
mod loader;
mod service;
mod store;
mod value_set;

pub use concept::Concept;
pub use content_hash::ContentHash;
pub use loader::{
    Attestation, COLUMNS, CodeSystem, Format, LoadError, MAX_REPORTED_ROWS, Manifest, RowProblem,
    RowProblemKind, load,
};
pub use service::{
    Code, DEFAULT_MAX_EXPANSION, DEFAULT_PAGE, DEFAULT_SEARCH_PAGE, Error, Expansion, MAX_PAGE,
    Page, Refusal, Terminology, Verdict,
};
pub use store::{CodeStore, DisplayMatch, Filter, Order, Query, StoreError};
pub use value_set::{Rule, ValueSet};

/// Text without the blanks around it. A byte-order mark is one of them: it is as invisible as a
/// space, and what was copied out of a file can start with one.
fn trimmed(text: &str) -> &str {
    text.trim_matches(|letter: char| letter.is_whitespace() || letter == '\u{feff}')
}
