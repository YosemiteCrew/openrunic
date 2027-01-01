//! The API of openrunic: every group of routes in one program, with its settings, its partners and its
//! documents.
//!
//! What a route does is in the crate of its group, and what holds for all of them is in
//! `openrunic-api-core`. This crate puts them together and starts them.

mod partners;
mod program;
#[cfg(feature = "testing")]
pub mod testing;

use std::sync::Arc;

use openrunic_adapters::AdapterError;
use openrunic_api_assistant::ThisApi;
use openrunic_api_core::{Log, Route, axum::Router, settings::Settings};
use openrunic_api_fhir::Installation;

pub use program::{health, run};

/// Every route that is there without anybody's setting it up. The assistant is not among them, see
/// [`Api::new`].
#[must_use]
pub fn routes() -> Vec<Route> {
    let groups = [
        openrunic_api_patients::routes(),
        openrunic_api_clinical::routes(),
        openrunic_api_medications::routes(),
        openrunic_api_orders::routes(),
        openrunic_api_inbox::routes(),
        openrunic_api_claims::routes(),
        openrunic_api_payments::routes(),
        openrunic_api_stock::routes(),
        openrunic_api_forms::routes(),
        openrunic_api_platform::routes(),
        openrunic_api_exchange::routes(),
        openrunic_api_portal::routes(),
        openrunic_api_fhir::routes(),
    ];
    groups.into_iter().flatten().collect()
}

/// The routes of an installation, with what they need besides the database.
pub struct Api {
    /// The routes.
    pub routes: Vec<Route>,
    this_api: Arc<ThisApi>,
}

impl Api {
    /// What the settings ask for: partners that only pretend while somebody works on the software and none
    /// in a practice, what other programs are told about the installation, and the assistant if somebody has
    /// set one up.
    ///
    /// # Errors
    ///
    /// When a partner cannot be started.
    pub async fn new(
        settings: &Settings,
        source: impl Fn(&str) -> Option<String>,
        log: &Log,
    ) -> Result<Self, AdapterError> {
        let this_api = ThisApi::new();
        let minter = None;
        let say = |line: &str| log(line);
        let mut routes = routes();
        routes.extend(openrunic_api_assistant::set_up(
            source,
            Arc::clone(&this_api),
            minter,
            &say,
        ));
        let installation = Arc::new(Installation::from(settings));
        let partners = partners::of(settings.mode, log).await?;
        let equip = |route: Route| partners.for_the(route.with(Arc::clone(&installation)));
        let routes = routes.into_iter().map(equip).collect();
        Ok(Self { routes, this_api })
    }

    /// Lets the assistant ask this server, once all its routes are there. Before that its tools fail.
    pub fn open(&self, server: Router) {
        self.this_api.open(server);
    }
}
