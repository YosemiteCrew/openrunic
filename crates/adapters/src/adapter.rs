//! What every adapter is, and what it may reach for.

use std::pin::Pin;

use openrunic_schema::Instant;
use serde::Serialize;

use crate::{CallbackRequest, Capability, Failure, Feature, VerifiedCallback};

/// Something that is on its way.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What all adapters have in common, whatever they do.
///
/// There is no adapter that is not ready. Whatever makes one checks the configuration and looks up
/// the secrets first, so an installation that lacks one fails when it starts, with somebody
/// watching, and not at the first prescription of the day.
///
/// An adapter stores nothing. It answers, and the service that asked decides what the answer means.
/// If it could store, another vendor would bring another idea of when a payment counts as posted.
pub trait Adapter: Send + Sync {
    /// Who the vendor is and what it offers. This does not ask the partner.
    fn descriptor(&self) -> &Descriptor;

    /// Asks how the partner is.
    fn health(&self) -> BoxFuture<'_, Health>;

    /// Makes sure that a callback comes from the partner, and only then reads it.
    ///
    /// It does not wait for anything, so whoever receives the callback can turn it away at once.
    ///
    /// # Errors
    ///
    /// When the signature is not the partner's, or what it signed is not a callback.
    fn verify_callback(&self, request: &CallbackRequest) -> Result<VerifiedCallback, Failure>;
}

/// Who a vendor is and what it offers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Descriptor {
    /// The name that this installation has for the vendor. It goes into every record of a call, and
    /// nothing is ever decided on it.
    pub vendor_id: String,
    /// What people read.
    pub display_name: String,
    /// The optional parts of the seam that the vendor has.
    pub features: Vec<Feature>,
}

impl Descriptor {
    /// Whether the vendor offers something optional.
    #[must_use]
    pub fn supports(&self, feature: Feature) -> bool {
        self.features.contains(&feature)
    }
}

/// How a partner is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Health {
    /// Whether it works.
    pub state: HealthState,
    /// When it was asked.
    pub checked_at: Instant,
    /// A short code that says more. It is part of the program, and never something that the partner
    /// sent.
    pub detail: Option<&'static str>,
}

/// Whether a partner works.
///
/// The state in the middle is the one that whoever is on call needs. It is the difference between a
/// queue that will empty by itself and one that will not.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HealthState {
    /// It does what it is asked.
    Healthy,
    /// It answers, and not all of it works.
    Degraded,
    /// It takes no work.
    Unavailable,
}

/// Everything that an adapter may reach for. Whoever runs the adapters provides it.
///
/// It is handed over, so that a test can run a whole seam with invented secrets and so that no
/// adapter comes by a connection to the database.
pub trait Host: Send + Sync {
    /// The secret that a configuration refers to. `None` when there is none by that name.
    fn secret<'a>(&'a self, reference: &'a str) -> BoxFuture<'a, Option<String>>;

    /// Takes note of something that happened at a partner.
    ///
    /// The same thing can be noted twice. Whoever got no answer asks again, and a partner that
    /// gives its first answer again does not say that it is an old one.
    fn emit(&self, event: Event);

    /// Writes a line to the log.
    fn log(&self, entry: LogEntry);
}

/// Something that happened at a partner. It may name the partner's references and never a patient.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    /// What happened, such as `erx.transmitPrescription.succeeded`.
    #[serde(rename = "type")]
    pub event_type: String,
    /// When it did.
    pub occurred_at: Instant,
    /// What it happened to, by the partner's own reference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_ref: Option<String>,
}

/// A line in the log.
///
/// It has no message. The code is part of the program, so it can be searched for and counted, and
/// what somebody would have put into a sentence is what must not be written down.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    /// How much it matters.
    pub level: Level,
    /// What happened, such as `adapter.initialized`.
    pub code: &'static str,
    /// The seam it happened at.
    pub capability: Capability,
    /// What the partner was being asked, when that is what it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<&'static str>,
}

/// How much a line in the log matters.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Of use while looking for something.
    Debug,
    /// Something ordinary.
    Info,
    /// Something is not as it should be, and work goes on.
    Warn,
    /// Something did not work.
    Error,
}
