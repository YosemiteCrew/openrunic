//! The assistant, as the apps reach it: which tools somebody has, a turn, what becomes of a change it
//! prepared, and a session for dictation.
//!
//! What it is and what it may do is decided in `openrunic-agent` and `openrunic-agent-tools`. This crate
//! gives it addresses, says who is asking, and writes down what it did. What is sent and answered is in
//! [`tools`], [`turns`], [`proposals`] and [`realtime`], and every address is in [`path`]. An app needs
//! nothing else.
//!
//! None of it is there until somebody sets it up, see [`set_up`].

pub mod path;
pub mod proposals;
pub mod realtime;
mod session;
mod this_api;
pub mod tools;
pub mod turns;

use std::{error::Error, sync::Arc};

use openrunic_agent::{Assistant, Parts};
use openrunic_agent_tools::HttpApi;
use openrunic_api_core::{Route, settings::Variables};

pub use this_api::ThisApi;

use realtime::{Dictation, DictationSettings, Minter};

/// The heading of every route here in the published document.
const TAG: &str = "agent";

/// Where the tools ask, when that is not this server.
const API: &str = "OPENRUNIC_AGENT_API_BASE_URL";

/// The routes of the assistant that an operator has set up, and none when nobody has.
///
/// Having none is how openrunic comes, and it is an ordinary state. Every address here is then answered
/// like any other that does not exist, and the published document does not name it. To refuse it would say
/// that there is something to get at.
///
/// `source` finds a setting by its name. `minter` asks the service for dictation, if whoever runs this has
/// one. What is wrong with the settings goes to `log`, and stops the assistant and nothing else: nobody has
/// to wait for an appointment because of it.
pub fn set_up(
    source: impl Fn(&str) -> Option<String>,
    this_api: Arc<ThisApi>,
    minter: Option<Arc<dyn Minter>>,
    log: &dyn Fn(&str),
) -> Vec<Route> {
    let assistant = read(&source, this_api).unwrap_or_else(|reason| {
        log(&format!("openrunic agent subsystem disabled: {reason}"));
        None
    });
    let dictation = minter.and_then(|minter| match DictationSettings::read(&source) {
        Ok(settings) => Some(Dictation::new(settings?, minter)),
        Err(reason) => {
            log(&format!("openrunic realtime dictation disabled: {reason}"));
            None
        }
    });
    // Dictation fills in what somebody asks the assistant. Without one there is nothing to fill in.
    assistant.map_or_else(Vec::new, |assistant| routes(&assistant, dictation))
}

fn read(
    source: &impl Fn(&str) -> Option<String>,
    this_api: Arc<ThisApi>,
) -> Result<Option<Assistant>, Box<dyn Error>> {
    let Some(mut parts) = Parts::read(source, this_api)? else {
        return Ok(None);
    };
    let mut variables = Variables::new(source);
    let elsewhere = variables.url(API);
    variables.finish()?;
    if let Some(address) = elsewhere {
        parts.api = Arc::new(HttpApi::new(&address)?);
    }
    Ok(Some(Assistant::new(parts)))
}

/// Every route of this group, for this assistant.
///
/// Whoever starts a server takes [`set_up`]. This is for a test that brings a model of its own.
#[must_use]
pub fn routes(assistant: &Assistant, dictation: Option<Dictation>) -> Vec<Route> {
    let told = dictation
        .as_ref()
        .map(|dictation| dictation.settings.told());
    let mut routes = vec![
        tools::route(told),
        turns::route(),
        proposals::approve_route(),
        proposals::reject_route(),
    ];
    routes.extend(dictation.map(realtime::route));
    let shared = Arc::new(assistant.clone());
    routes
        .into_iter()
        .map(|route| route.with(Arc::clone(&shared)))
        .collect()
}
