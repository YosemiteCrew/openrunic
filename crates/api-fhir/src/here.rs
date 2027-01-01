//! Where this server is, and what the installation says about itself to other programs.

use std::sync::Arc;

use openrunic_api_core::{
    Described, Problem, Shared,
    axum::{
        extract::FromRequestParts,
        http::{header::HOST, request::Parts},
    },
    openapi::Operation,
    settings::{Launch, Settings},
};

use crate::path;

/// What the installation says about itself to other programs.
///
/// Whoever starts the server reads it from the settings and shares it:
/// `server.with(Arc::new(Installation::from(&settings)))`. Without it no route here answers, because an
/// installation that has a place to sign in would look like one that has none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Installation {
    /// Where somebody signs in who starts a program, if there is such a place.
    pub launch: Option<Launch>,
    /// The address that the forms of the practice are published under, without a slash at the end.
    pub base: Option<String>,
}

impl From<&Settings> for Installation {
    fn from(settings: &Settings) -> Self {
        Self {
            launch: settings.launch.clone(),
            base: settings.fhir_base.clone(),
        }
    }
}

/// Where this server is for whoever is asking.
pub(crate) struct Here {
    /// The address they asked at, up to and with `/fhir`. Every link in an answer begins with it.
    pub base: String,
    /// What the installation says about itself.
    pub installation: Arc<Installation>,
}

impl Described for Here {
    fn describe(_: &mut Operation) {}
}

impl<S: Send + Sync> FromRequestParts<S> for Here {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        let Shared(installation) = Shared::from_request_parts(parts, state).await?;
        let host = parts.headers.get(HOST).and_then(|host| host.to_str().ok());
        // What encrypts the connection stands in front of this server and says so, and every link has to
        // lead there as well.
        let is_encrypted = parts
            .headers
            .get("x-forwarded-proto")
            .is_some_and(|scheme| scheme.as_bytes().starts_with(b"https"));
        let scheme = if is_encrypted { "https" } else { "http" };
        let base = match host {
            Some(host) => format!("{scheme}://{host}{}", path::BASE),
            // An address without a server is one on the same server.
            None => path::BASE.to_owned(),
        };
        Ok(Self { base, installation })
    }
}
