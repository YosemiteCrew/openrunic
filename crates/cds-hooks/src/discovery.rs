//! Discovery, which is how anything finds this server at all.
//!
//! `GET /cds-services` is the entry point of the whole protocol: an EMR asks what this server offers
//! and gets back a list it can wire into its own workflow. It is unauthenticated by convention, and
//! it must be, because a client needs it before it has been configured with anything.
//!
//! That makes what goes in it a disclosure decision. Service ids, hooks and descriptions are the
//! contract and belong there. Nothing about this practice, its patients or its configuration does -
//! the document is identical whichever organisation asks.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::Error;

/// One service, as the discovery document describes it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceDefinition {
    /// The hook it answers: `patient-view`, `order-select`, `order-sign`.
    pub hook: &'static str,
    /// The last part of the address it is called at.
    pub id: &'static str,
    /// A name for whoever is configuring the EMR.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<&'static str>,
    /// What it says, and when.
    pub description: &'static str,
    /// FHIR queries the EMR may run and pass in, saving a round trip.
    ///
    /// Advertised as a convenience and never depended on: this server reads the chart it already
    /// holds. A service that required prefetch would fail against every EMR that chose not to send
    /// it, and the specification explicitly allows that choice.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub prefetch: BTreeMap<&'static str, &'static str>,
    /// What the calling token must be allowed to do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_requirements: Option<&'static str>,
}

/// The document served at `/cds-services`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiscoveryDocument<'a> {
    /// Every service, in order of id.
    pub services: Vec<&'a ServiceDefinition>,
}

/// The document, with the services sorted so two servers can be compared.
#[must_use]
pub fn discovery_document<'a>(
    services: impl IntoIterator<Item = &'a ServiceDefinition>,
) -> DiscoveryDocument<'a> {
    let mut services: Vec<_> = services.into_iter().collect();
    services.sort_by_key(|service| service.id);
    DiscoveryDocument { services }
}

/// Finds a service by id, refusing rather than falling through.
///
/// # Errors
///
/// [`Error::NoSuchService`] rather than an empty card list, because those mean different things to a
/// calling EMR: no cards is "we looked and found nothing to say", and that is a clinically
/// load-bearing statement to make about a service that was never consulted.
pub fn service_by_id<'a, T: AsRef<ServiceDefinition>>(
    services: &'a [T],
    id: &str,
) -> Result<&'a T, Error> {
    services
        .iter()
        .find(|service| service.as_ref().id == id)
        .ok_or_else(|| Error::NoSuchService(id.to_owned()))
}
