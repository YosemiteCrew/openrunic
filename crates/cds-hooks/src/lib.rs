//! CDS Hooks 2.0: the open contract by which an EMR asks for advice at the moment a clinician is
//! deciding, and gets back cards to show them.
//!
//! This crate is the protocol half - types, request validation, discovery and card construction -
//! and holds no clinical logic and no chart access. What the cards actually say is decided by the
//! API, where the repositories are, so that this can be tested without a database and so the
//! security-relevant reading of a request has one place to be reviewed.
//!
//! It is the only standard way a third party's decision support can appear inside somebody else's
//! chart, which is why it is worth implementing exactly rather than approximately: a client written
//! against the specification is a client this server has never seen, and every field it expects has
//! to be where it expects it.

mod cards;
mod discovery;
mod error;
mod request;

pub use cards::{
    ActionType, Card, CdsResponse, Coding, Indicator, Link, LinkType, OrderAction,
    SelectionBehavior, Source, Suggestion,
};
pub use discovery::{DiscoveryDocument, ServiceDefinition, discovery_document, service_by_id};
pub use error::Error;
pub use request::CdsRequest;
