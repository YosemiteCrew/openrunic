//! The partners of an installation: whoever carries its prescriptions and has the rooms for its visits by
//! video.

use std::sync::Arc;

use openrunic_adapters::{
    AdapterError, BoxFuture, CallRecord, Environment, Event, Host, LogEntry, Partner, Recorder,
    erx::{Erx, ErxConfig},
    mock::{self, Options},
    video::{Video, VideoConfig},
};
use openrunic_api_core::{Log, Route, current_request, settings::Mode};
use openrunic_api_exchange::visits::Rooms;
use openrunic_api_medications::Network;

/// Whom the routes can ask. A route that finds nobody says so with a 501.
#[derive(Default)]
pub struct Partners {
    network: Option<Arc<Network>>,
    rooms: Option<Arc<Rooms>>,
}

impl Partners {
    /// Gives a route whoever is there.
    pub fn for_the(&self, mut route: Route) -> Route {
        if let Some(network) = &self.network {
            route = route.with(Arc::clone(network));
        }
        if let Some(rooms) = &self.rooms {
            route = route.with(Arc::clone(rooms));
        }
        route
    }
}

/// What the demo vendors are set up with. Nothing of it leads anywhere.
const PRETENDED: &str = "development";

/// The partners of an installation of this kind.
///
/// A practice has none until there is an adapter for the vendor it has chosen, and is told so. The demo
/// vendors are for working on the software only. They would open a room at an address that leads nowhere, and
/// a practice would find out with a patient waiting.
///
/// The demo network is not enrolled for controlled substances. So an ordinary prescription can be sent, and
/// what is said about the others can be seen too.
pub async fn of(mode: Mode, log: &Log) -> Result<Partners, AdapterError> {
    if mode == Mode::Production {
        return Ok(Partners::default());
    }
    let recorder: Arc<dyn Recorder> = Arc::new(Calls(Arc::clone(log)));
    let prescribing = ErxConfig {
        vendor_id: "mock-erx".to_owned(),
        environment: Environment::Sandbox,
        credential_ref: PRETENDED.to_owned(),
        callback_secret_ref: None,
        timeout_ms: 10_000,
        base_url: None,
        network_account_id: PRETENDED.to_owned(),
        epcs: false,
    };
    let erx = mock::Erx::start(&prescribing, Arc::new(Nobody), Options::default()).await?;
    let telehealth = VideoConfig {
        vendor_id: "mock-video".to_owned(),
        environment: Environment::Sandbox,
        credential_ref: PRETENDED.to_owned(),
        callback_secret_ref: None,
        timeout_ms: 10_000,
        base_url: None,
        region: "local".to_owned(),
        max_participants: 8,
    };
    let video = mock::Video::start(&telehealth, Arc::new(Nobody), Options::default()).await?;
    let network: Partner<dyn Erx> = Partner::new(Arc::new(erx), prescribing, Arc::clone(&recorder));
    let rooms: Partner<dyn Video> = Partner::new(Arc::new(video), telehealth, recorder);
    Ok(Partners {
        network: Some(Arc::new(Network::from(network))),
        rooms: Some(Arc::new(Rooms::from(rooms))),
    })
}

/// What stands behind the demo vendors. They ask nobody, so nothing they are given is a secret.
struct Nobody;

impl Host for Nobody {
    fn secret<'a>(&'a self, reference: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move { Some(reference.to_owned()) })
    }

    fn emit(&self, _: Event) {}

    /// Each call is in the log already, see [`Calls`].
    fn log(&self, _: LogEntry) {}
}

/// Writes every call to a partner into the log, with the number of the request that has made it. There is
/// nothing in a record that a patient could be known by.
struct Calls(Log);

impl Recorder for Calls {
    fn record(&self, call: &CallRecord) {
        let CallRecord {
            capability,
            vendor_id,
            operation,
            duration_ms,
            error_kind,
            correlation_id,
            ..
        } = call;
        let outcome = error_kind.unwrap_or("success");
        (self.0)(&format!(
            "{capability}.{operation} {vendor_id} {outcome} {duration_ms}ms {correlation_id}"
        ));
    }

    fn correlation_id(&self) -> String {
        current_request().unwrap_or_default()
    }
}
