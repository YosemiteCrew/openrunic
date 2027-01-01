//! How a program is started and signed in, as SMART on FHIR has it.

use openrunic_api_core::{
    Method, Problem, Response, Route, Visitor, anyone,
    axum::http::{HeaderValue, header::CACHE_CONTROL},
    content,
};
use openrunic_schema::json;
use serde::{Deserialize, Serialize};

use crate::{here::Here, path};

/// What a program reads before it sends somebody to sign in.
///
/// Everybody may read it, because nobody has signed in yet who needs it. It says only what is so: an
/// installation without a place to sign in names none and promises no launch.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SmartConfiguration {
    /// The address of this server.
    pub issuer: String,
    /// The page on which somebody agrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authorization_endpoint: Option<String>,
    /// Where the program gets its token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_endpoint: Option<String>,
    /// What of SMART on FHIR this server can do.
    pub capabilities: Vec<String>,
    /// How a program proves that the answer it got was meant for it.
    pub code_challenge_methods_supported: Vec<String>,
    /// How it gets a token.
    pub grant_types_supported: Vec<String>,
    /// What it can ask to be allowed.
    pub scopes_supported: Vec<String>,
    /// What it gets back once somebody has agreed.
    pub response_types_supported: Vec<String>,
}

pub(crate) fn route() -> Route {
    Route::unlisted(Method::GET, path::SMART_CONFIGURATION, anyone(read))
}

async fn read(_: &mut Visitor, here: Here) -> Result<Response, Problem> {
    let words = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
    let launch = here.installation.launch.clone();
    let mut capabilities: Vec<String> = Vec::new();
    if launch.is_some() {
        let begin = [
            "launch-standalone",
            "client-public",
            "context-standalone-patient",
        ];
        capabilities.extend(begin.map(str::to_owned));
    }
    capabilities.extend(["permission-patient", "permission-user"].map(str::to_owned));
    let (authorization, token) = launch
        .map(|launch| (launch.authorization_endpoint, launch.token_endpoint))
        .unzip();
    let configuration = SmartConfiguration {
        issuer: here.base,
        authorization_endpoint: authorization,
        token_endpoint: token,
        capabilities,
        code_challenge_methods_supported: words(&["S256"]),
        grant_types_supported: words(&["authorization_code"]),
        scopes_supported: words(&[
            "openid",
            "fhirUser",
            "launch/patient",
            "patient/*.read",
            "user/*.read",
            "user/*.write",
        ]),
        response_types_supported: words(&["code"]),
    };
    let mut answer = content("application/json", json::write(&configuration)?);
    let five_minutes = HeaderValue::from_static("public, max-age=300");
    answer.headers_mut().insert(CACHE_CONTROL, five_minutes);
    Ok(answer)
}
