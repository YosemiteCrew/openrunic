//! What an installation says about its partners, and the secrets behind it.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{AdapterError, Failure, Host, MisconfiguredReason, Seam, issue_paths, seam::as_json};

/// The configuration of a seam. Whatever else is in it, these are.
///
/// It has references to secrets and never a secret, so it can be stored, shown to an administrator
/// and put into a support bundle. A field for the secret itself does not exist, and a field that
/// does not exist is refused.
pub trait Configuration: DeserializeOwned + JsonSchema + Serialize + Send + Sync + 'static {
    /// Where the host finds the credential for the partner.
    fn credential_ref(&self) -> &str;
    /// Where the host finds the secret that the partner signs its callbacks with.
    fn callback_secret_ref(&self) -> Option<&str>;
    /// How many milliseconds a [`Partner`](crate::Partner) waits for an answer before it is a
    /// [`Failure::Timeout`].
    fn timeout_ms(&self) -> u32;
}

/// Which of a partner's systems it is.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Environment {
    /// The one for trying things out.
    Sandbox,
    /// The one where it counts.
    Production,
}

/// Declares the configuration of a seam. The fields that all of them have are written here once.
macro_rules! config {
    (
        $(#[$about:meta])*
        pub struct $config:ident { $($(#[$extra:meta])* pub $field:ident: $type:ty,)+ }
    ) => {
        $(#[$about])*
        #[derive(
            Clone, Debug, serde::Deserialize, PartialEq, schemars::JsonSchema, serde::Serialize,
        )]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        pub struct $config {
            /// The name that this installation has for the vendor.
            #[schemars(length(min = 1, max = 64))]
            pub vendor_id: String,
            /// Which of the partner's systems to talk to.
            pub environment: $crate::Environment,
            /// Where the host finds the credential for the partner. It is never the credential.
            #[schemars(length(min = 1, max = 256))]
            pub credential_ref: String,
            /// Where the host finds the secret that the partner signs its callbacks with.
            #[serde(skip_serializing_if = "Option::is_none")]
            #[schemars(length(min = 1, max = 256))]
            pub callback_secret_ref: Option<String>,
            /// How long to wait for the partner, in milliseconds.
            #[schemars(range(min = 1, max = 600_000))]
            pub timeout_ms: u32,
            /// The address of the partner's system, when it is not the usual one.
            #[serde(skip_serializing_if = "Option::is_none")]
            #[schemars(url)]
            pub base_url: Option<String>,
            $($(#[$extra])* pub $field: $type,)+
        }

        impl $crate::Configuration for $config {
            fn credential_ref(&self) -> &str {
                &self.credential_ref
            }

            fn callback_secret_ref(&self) -> Option<&str> {
                self.callback_secret_ref.as_deref()
            }

            fn timeout_ms(&self) -> u32 {
                self.timeout_ms
            }
        }
    };
}

pub(crate) use config;

/// The secrets that a configuration refers to. They cannot be printed, not even by accident.
pub struct Secrets {
    /// What the partner knows us by.
    pub credential: String,
    /// What the partner signs its callbacks with, when it sends any.
    pub callback: Option<String>,
}

/// Checks a configuration and looks up its secrets, which is how every adapter starts.
///
/// # Errors
///
/// [`Failure::Misconfigured`] with the fields that are to blame: those that break a rule of the
/// seam, or else the reference that leads to no secret or to an empty one.
pub async fn secrets<S: Seam + ?Sized>(
    config: &S::Config,
    host: &dyn Host,
) -> Result<Secrets, AdapterError> {
    let refuse = |reason, issue_paths| AdapterError {
        capability: S::CAPABILITY,
        operation: "init",
        failure: Failure::Misconfigured {
            reason,
            issue_paths,
        },
    };
    openrunic_schema::read::<S::Config>(as_json(config))
        .map_err(|issues| refuse(MisconfiguredReason::Schema, issue_paths(&issues)))?;
    let look_up = async |reference: &str, field: &str| {
        let secret = host.secret(reference).await;
        secret.filter(|secret| !secret.is_empty()).ok_or_else(|| {
            refuse(
                MisconfiguredReason::SecretUnresolved,
                vec![field.to_owned()],
            )
        })
    };
    let credential = look_up(config.credential_ref(), "credentialRef").await?;
    let callback = match config.callback_secret_ref() {
        Some(reference) => Some(look_up(reference, "callbackSecretRef").await?),
        None => None,
    };
    Ok(Secrets {
        credential,
        callback,
    })
}
