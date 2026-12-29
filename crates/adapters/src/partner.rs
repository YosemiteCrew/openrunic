//! The partners of an installation, and the record of every call to one.

use std::{sync::Arc, time::Duration};

use openrunic_schema::Instant;
use serde::Serialize;
use tokio::time::timeout;
use uuid::Uuid;

use crate::{
    AdapterError, AddressVerify, BoxFuture, CallbackRequest, Capability, Clearinghouse,
    Configuration, Descriptor, Erx, Failure, Fax, Health, HealthState, Labs, Operation, Payments,
    Performs, Seam, Sms, VerifiedCallback, Video,
    seam::{as_json, within_contract},
};

/// The partners that an installation has, at most one for each seam.
///
/// There are none to begin with, and nothing stands in for one that is missing.
#[derive(Default)]
#[expect(missing_docs, reason = "each is named after its seam")]
pub struct Partners {
    pub erx: Option<Partner<dyn Erx>>,
    pub clearinghouse: Option<Partner<dyn Clearinghouse>>,
    pub labs: Option<Partner<dyn Labs>>,
    pub payments: Option<Partner<dyn Payments>>,
    pub fax: Option<Partner<dyn Fax>>,
    pub sms: Option<Partner<dyn Sms>>,
    pub video: Option<Partner<dyn Video>>,
    pub address_verify: Option<Partner<dyn AddressVerify>>,
}

/// An adapter as the rest of the application gets to see it.
///
/// What holds for every vendor is seen to here, because it would be forgotten in one of them: that
/// the vendor offers what is asked, that request and answer are within the contract, that nobody
/// waits longer than the configuration says, that a failure is told in codes, and that the call is
/// recorded. The adapter itself cannot be reached from here, so nobody calls it past the record.
///
/// Asking needs a Tokio runtime that keeps time, and panics without one.
///
/// ```
/// use openrunic_adapters::{
///     AdapterError, Failure, ItemOutcome, Partners, clearinghouse::SubmitClaim,
/// };
///
/// async fn send(partners: &Partners, claim: SubmitClaim) {
///     let Some(clearinghouse) = &partners.clearinghouse else {
///         return tell_somebody("no clearinghouse was chosen");
///     };
///     match clearinghouse.perform(claim).await {
///         Ok(receipt) => record(&receipt.submission_ref),
///         // The claim may have arrived. Sent again, it would be there twice.
///         Err(AdapterError { failure: Failure::Timeout { .. }, .. }) => find_out_first(),
///         Err(error) if error.failure.is_retryable() => try_again_later(),
///         Err(AdapterError { failure: Failure::Partial { outcomes }, .. }) => sort(&outcomes),
///         Err(error) => tell_somebody(&error.to_string()),
///     }
/// }
/// # fn record(_: &str) {}
/// # fn find_out_first() {}
/// # fn try_again_later() {}
/// # fn sort(_: &[ItemOutcome]) {}
/// # fn tell_somebody(_: &str) {}
/// ```
pub struct Partner<S: Seam + ?Sized> {
    adapter: Arc<S>,
    config: S::Config,
    recorder: Arc<dyn Recorder>,
}

impl<S: Seam + ?Sized> Partner<S> {
    /// Puts an adapter to work, with the configuration it was started with.
    pub fn new(adapter: Arc<S>, config: S::Config, recorder: Arc<dyn Recorder>) -> Self {
        Self {
            adapter,
            config,
            recorder,
        }
    }

    /// Who the vendor is and what it offers.
    #[must_use]
    pub fn descriptor(&self) -> &Descriptor {
        self.adapter.descriptor()
    }

    /// Asks the partner for something.
    ///
    /// Whoever stops waiting for the answer ends the call, and it is as after a
    /// [`Failure::Timeout`]: the partner may have done the work, and nobody here will hear of it.
    /// So whatever changes something at a partner has to be waited for to its end.
    ///
    /// # Errors
    ///
    /// Whatever went wrong, as a value. Expected or not, it is for the caller to decide what
    /// follows.
    pub async fn perform<O: Operation>(&self, operation: O) -> Result<O::Answer, AdapterError>
    where
        S: Performs<O>,
    {
        let call = self.begin(O::NAME);
        call.end(self.ask(operation).await)
    }

    async fn ask<O: Operation>(&self, operation: O) -> Result<O::Answer, Failure>
    where
        S: Performs<O>,
    {
        let supported = |feature: &_| self.descriptor().supports(*feature);
        if let Some(feature) = operation.needs().filter(|feature| !supported(feature)) {
            return Err(Failure::UnsupportedOperation { feature });
        }
        let answer = self.adapter.perform(within_contract(&operation)?);
        O::read(as_json(&self.in_time(answer).await??))
    }

    /// Asks how the partner is. One that does not answer in time is unavailable.
    pub async fn health(&self) -> Health {
        let call = self.begin("healthCheck");
        let checked_at = call.record.started_at;
        let health = self.in_time(self.adapter.health()).await;
        call.end(health).unwrap_or_else(|error| Health {
            state: HealthState::Unavailable,
            checked_at,
            detail: Some(error.failure.kind()),
        })
    }

    /// Waits for the partner as long as the configuration says, and drops the call after that.
    async fn in_time<T>(&self, answer: BoxFuture<'_, T>) -> Result<T, Failure> {
        let after_ms = self.config.timeout_ms();
        let answer = timeout(Duration::from_millis(after_ms.into()), answer);
        answer.await.map_err(|_| Failure::Timeout { after_ms })
    }

    /// Makes sure that a callback comes from the partner, and reads it.
    ///
    /// # Errors
    ///
    /// When the signature is not the partner's, or what it signed is not a callback.
    pub fn verify_callback(
        &self,
        request: &CallbackRequest,
    ) -> Result<VerifiedCallback, AdapterError> {
        let call = self.begin("verifyCallback");
        call.end(self.adapter.verify_callback(request))
    }

    fn begin(&self, operation: &'static str) -> Call<'_> {
        let recorder = &*self.recorder;
        Call {
            recorder,
            record: CallRecord {
                capability: S::CAPABILITY,
                vendor_id: self.descriptor().vendor_id.clone(),
                contract_version: S::CONTRACT_VERSION,
                operation,
                started_at: recorder.now(),
                duration_ms: 0,
                outcome: Outcome::Error,
                error_kind: Some("unfinished"),
                correlation_id: recorder.correlation_id(),
            },
        }
    }
}

impl Partner<dyn Erx> {
    /// Whether the practice is enrolled to prescribe controlled substances electronically.
    ///
    /// [`Feature::Epcs`](crate::Feature::Epcs) says that the vendor can send such a prescription,
    /// and this says that the practice may. They are two questions, and both have to be answered
    /// with yes.
    #[must_use]
    pub fn is_enrolled_for_epcs(&self) -> bool {
        self.config.epcs
    }
}

/// Keeps the records of calls. Whoever runs the application decides where they go.
pub trait Recorder: Send + Sync {
    /// Takes the record of a call that is over.
    fn record(&self, call: &CallRecord);

    /// The time.
    fn now(&self) -> Instant {
        Instant::now()
    }

    /// What to find a call by. A host that is answering a request has an id for that request, and
    /// with it the record leads back to what caused the call.
    fn correlation_id(&self) -> String {
        Uuid::new_v4().to_string()
    }
}

/// What is kept about one call to a partner.
///
/// Everything here is a code, a time or a duration. There is no room for what was sent or answered,
/// for a patient, a card reference or a message, and that is on purpose. One of these is written
/// for every call at every seam, so what it could carry would end up in every log, every support
/// bundle and every screenshot of one.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallRecord {
    /// The seam.
    pub capability: Capability,
    /// The vendor, by the name this installation has for it.
    pub vendor_id: String,
    /// The version of the contract.
    pub contract_version: &'static str,
    /// What was asked.
    pub operation: &'static str,
    /// When it was asked.
    pub started_at: Instant,
    /// How long the answer took.
    pub duration_ms: i64,
    /// Whether there was one.
    pub outcome: Outcome,
    /// The kind of failure, and nothing when there was an answer. It is `unfinished` when the call
    /// never came to an end, because the adapter panicked or whoever was waiting for it went away.
    /// Nobody here knows then whether the partner has done the work.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<&'static str>,
    /// What to find the call by.
    pub correlation_id: String,
}

/// How a call ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// With an answer.
    Success,
    /// Without one.
    Error,
}

/// A call that is under way. It is recorded when it is dropped, which is however it ends.
struct Call<'a> {
    recorder: &'a dyn Recorder,
    record: CallRecord,
}

impl Call<'_> {
    /// Notes how the call ended, and adds to a failure where it happened.
    fn end<T>(mut self, result: Result<T, Failure>) -> Result<T, AdapterError> {
        match result {
            Ok(answer) => {
                self.record.outcome = Outcome::Success;
                self.record.error_kind = None;
                Ok(answer)
            }
            Err(failure) => {
                self.record.error_kind = Some(failure.kind());
                Err(AdapterError {
                    capability: self.record.capability,
                    operation: self.record.operation,
                    failure: failure.in_codes(),
                })
            }
        }
    }
}

impl Drop for Call<'_> {
    fn drop(&mut self) {
        let took = self.recorder.now().as_millisecond() - self.record.started_at.as_millisecond();
        self.record.duration_ms = took.max(0);
        self.recorder.record(&self.record);
    }
}
