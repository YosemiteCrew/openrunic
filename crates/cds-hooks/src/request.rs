//! Reading a hook request, and the one field this server refuses to honour.
//!
//! A CDS Hooks request arrives from an EMR that is not this one. Two fields in it are worth stopping
//! over:
//!
//! `fhirServer` is a URL the calling EMR offers so a service can fetch more of the chart. Honouring
//! it is a server-side request forgery with a specification behind it: the caller names a host and
//! this process connects to it. Some CDS services genuinely need it. This one does not - it answers
//! about a patient in its own database - so the field is read, recorded, and never dereferenced, and
//! `fhirAuthorization` is not read at all because there is nothing to authenticate to.
//!
//! `prefetch` is chart data the EMR supplies to save a round trip. It is accepted and ignored for the
//! same reason: this server already holds the chart, and trusting a caller's copy of it would let the
//! caller decide what the safety screening screens against.
//!
//! Both decisions are recorded on the parsed request rather than hidden, so a route can audit that a
//! caller offered a server and was not followed.

use serde_json::{Map, Value};
use uuid::Uuid;

use crate::Error;

/// The length of a UUID written with its hyphens.
const UUID_LENGTH: usize = 36;

/// A hook invocation that has been checked.
#[derive(Debug, Clone, PartialEq)]
pub struct CdsRequest {
    /// The hook being invoked.
    pub hook: String,
    /// A UUID the EMR generates per invocation, for correlating logs.
    pub hook_instance: String,
    /// The FHIR server the caller offered, if any. Recorded, never dereferenced: following it would
    /// let a caller choose what this process connects to.
    pub offered_fhir_server: Option<String>,
    /// True when the caller sent prefetch data, which this server does not use.
    pub prefetch_offered: bool,
    context: Map<String, Value>,
}

impl CdsRequest {
    /// Validates a request body.
    ///
    /// Strict about the three fields the specification makes required, because a service that guesses
    /// at a missing `hookInstance` produces logs nobody can correlate, and one that guesses at a
    /// missing `context` answers about the wrong patient.
    ///
    /// # Errors
    ///
    /// [`Error::Malformed`], naming the field.
    pub fn parse(body: &Value) -> Result<Self, Error> {
        let malformed = |message: &str| Error::Malformed(message.to_owned());
        let body = body
            .as_object()
            .ok_or_else(|| malformed("The request body must be a JSON object."))?;
        let hook = text(body, "hook")
            .ok_or_else(|| malformed("`hook` is required and must name the hook being invoked."))?;
        let hook_instance = text(body, "hookInstance")
            .filter(|id| id.len() == UUID_LENGTH && Uuid::try_parse(id).is_ok())
            .ok_or_else(|| malformed("`hookInstance` is required and must be a UUID."))?;
        let context = body
            .get("context")
            .and_then(Value::as_object)
            .ok_or_else(|| malformed("`context` is required and must be an object."))?;
        Ok(Self {
            hook: hook.to_owned(),
            hook_instance: hook_instance.to_owned(),
            offered_fhir_server: text(body, "fhirServer").map(str::to_owned),
            prefetch_offered: body
                .get("prefetch")
                .is_some_and(|prefetch| prefetch.is_object() || prefetch.is_array()),
            context: context.clone(),
        })
    }

    /// A string out of the hook context, if it is there and not empty.
    #[must_use]
    pub fn context(&self, key: &str) -> Option<&str> {
        text(&self.context, key)
    }

    /// A string the hook cannot be answered without.
    ///
    /// # Errors
    ///
    /// [`Error::Malformed`], naming the field, rather than an answer built on a guess.
    pub fn require_context(&self, key: &str) -> Result<&str, Error> {
        self.context(key).ok_or_else(|| {
            Error::Malformed(format!(
                "`context.{key}` is required for the {} hook.",
                self.hook
            ))
        })
    }

    /// The draft orders a prescriber is working on, as FHIR resources.
    ///
    /// `context.draftOrders` is a Bundle, and the entries are the orders. A caller that sends
    /// something else gets an empty list rather than an error: a malformed bundle is the caller's
    /// defect, and refusing the whole invocation over it would replace a safety check with an error
    /// dialog.
    pub fn draft_orders(&self) -> impl Iterator<Item = &Map<String, Value>> {
        self.context
            .get("draftOrders")
            .and_then(|bundle| bundle.get("entry"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.get("resource")?.as_object())
    }
}

/// A string that is there and not empty.
fn text<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    object
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}
