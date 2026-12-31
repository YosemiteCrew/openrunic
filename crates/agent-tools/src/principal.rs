//! Who a turn runs as.

use std::fmt;

use serde::Serialize;
use uuid::Uuid;

/// Which product a person is using.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    /// The practice's own.
    Staff,
    /// The patient portal.
    Patient,
}

/// Who a turn runs as.
///
/// It is made from the session before the model runs and handed to every tool by the runtime.
/// Nothing in it is ever read from what the model sent, which is what makes reading another
/// practice's rows or another patient's chart impossible and not only forbidden: a model that can
/// name one can reach one.
///
/// Emergency access to a chart is not on here, because it cannot be used through the assistant.
#[derive(Clone, Debug)]
pub struct Principal {
    /// The practice, which the API calls a tenant.
    pub practice: Uuid,
    /// The person asking: a member of staff, or on the portal a patient.
    pub user: Uuid,
    /// The roles that person holds.
    pub roles: Vec<String>,
    /// Which product they are using.
    pub surface: Surface,
    /// Why records are read, as the audit trail records it: an HL7 purpose of use such as `TREAT`.
    pub purpose_of_use: String,
    /// The chart they have open.
    ///
    /// It comes with the request and not from the conversation. The assistant cannot change to
    /// another patient. The person does, by opening that chart, which is checked and audited.
    pub chart: Option<Uuid>,
    /// What that person may do on their own, as the API's own policy says.
    pub scopes: Vec<String>,
}

/// The person's own credential.
///
/// It is not part of [`Principal`]. A principal is logged and hashed and a credential never is, so
/// it is kept apart and does not print.
#[derive(Clone)]
pub struct Credential(String);

impl Credential {
    /// Takes the value of the `Authorization` header the person's own request came with.
    #[must_use]
    pub fn new(authorization: impl Into<String>) -> Self {
        Self(authorization.into())
    }

    /// The value to send as the `Authorization` header.
    #[must_use]
    pub fn authorization(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Credential")
    }
}
