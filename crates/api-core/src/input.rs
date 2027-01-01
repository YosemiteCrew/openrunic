//! What a request brings along, read and checked before a route sees it.
//!
//! Every input also says what it adds to the published description of the route, and it is checked
//! against that same description. So nothing can be accepted that is not published, or the other way
//! round.

use std::{ops::Deref, sync::Arc, time::Duration};

use axum::{
    body::{self, Bytes},
    extract::{FromRequest, FromRequestParts, Path, RawPathParams, RawQuery, Request},
    http::{Extensions, HeaderMap, Uri, request::Parts},
};
use openrunic_schema::{Issue, Reader, Rules, document, has_format};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::DeserializeOwned, de::Error};
use serde_json::{Map, Value, json};
use tokio::time::timeout;
use url::form_urlencoded;
use uuid::Uuid;

use crate::{
    Caller, Problem,
    openapi::{Operation, closed, published},
};

/// How much a body may hold. The largest that anybody has a reason to send is a chart from another
/// practice, with its scans.
const LARGEST_BODY: usize = 16 * 1024 * 1024;

/// How long a body may take to arrive. A chart with its scans takes minutes over a slow line, and nothing
/// here waits for it meanwhile.
const ARRIVAL: Duration = Duration::from_secs(300);

/// What an input or an answer has to say about a route.
pub trait Described {
    /// Adds it.
    fn describe(operation: &mut Operation);
}

/// The identifier in the path, as in `/bff/v0/patients/{id}`.
#[derive(Clone, Copy, Debug)]
pub struct Id(pub Uuid);

impl Described for Id {
    fn describe(operation: &mut Operation) {
        operation.has_id = true;
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Id {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        let fields = RawPathParams::from_request_parts(parts, state).await.ok();
        let id = fields.iter().flatten().find(|(name, _)| *name == "id");
        let id = id.filter(|(_, text)| has_format("uuid", text));
        id.and_then(|(_, text)| Uuid::try_parse(text).ok())
            .map(Self)
            .ok_or_else(|| {
                Problem::malformed("The id path parameter is not valid.").at("id", "Invalid UUID")
            })
    }
}

/// What the path calls something that has a name of its own and no identifier of ours, as in
/// `/bff/v0/quality/measures/{id}/report`. The description of `T` says what such a name looks like, and
/// it is the one that is published.
#[derive(Clone, Debug)]
pub struct Named<T>(pub T);

impl<T: DeserializeOwned + JsonSchema + 'static> Described for Named<T> {
    fn describe(operation: &mut Operation) {
        let description = document::<T>();
        operation.reads::<T>(&description);
        operation.named = Some(published(description));
    }
}

impl<T: DeserializeOwned + 'static, S: Send + Sync> FromRequestParts<S> for Named<T> {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        let fields = RawPathParams::from_request_parts(parts, state).await.ok();
        let name = fields.iter().flatten().find(|(name, _)| *name == "id");
        let name = name.map(|(_, text)| Value::from(text)).unwrap_or_default();
        let refused = |issues: Vec<Issue>| {
            let refusal = Problem::malformed("The id path parameter is not valid.");
            let at_id = |refusal: Problem, issue: Issue| refusal.at("id", &issue.message);
            issues.into_iter().fold(refusal, at_id)
        };
        reader::<T>(&parts.extensions)?
            .read(name)
            .map(Self)
            .map_err(refused)
    }
}

/// The query string. Every parameter is a field of `T`, and one that is not is refused: with
/// `?famliy=` for a filter nobody notices that the list is that of everybody.
#[derive(Clone, Debug)]
pub struct Query<T>(pub T);

impl<T: DeserializeOwned + JsonSchema + 'static> Described for Query<T> {
    fn describe(operation: &mut Operation) {
        let description = closed(document::<T>());
        operation.reads::<T>(&description);
        operation.query = Some(published(description));
    }
}

impl<T: DeserializeOwned + 'static, S: Send + Sync> FromRequestParts<S> for Query<T> {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Problem> {
        let reader = reader::<T>(&parts.extensions)?;
        let fields = reader.from_text(once_each(parts.uri.query().unwrap_or_default())?);
        let refused = |issues| Problem::malformed("The query string is not valid.").with(issues);
        reader.read(fields).map(Self).map_err(refused)
    }
}

/// The parameters of a query string.
///
/// Two values for one parameter are refused. One of them would win, and whoever sent both would not
/// be told which.
fn once_each(query: &str) -> Result<Vec<(String, String)>, Problem> {
    let fields: Vec<(String, String)> = form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    let mut seen: Vec<&str> = Vec::new();
    let mut repeated: Vec<&str> = Vec::new();
    for (name, _) in &fields {
        if !seen.contains(&name.as_str()) {
            seen.push(name);
        } else if !repeated.contains(&name.as_str()) {
            repeated.push(name);
        }
    }
    if repeated.is_empty() {
        return Ok(fields);
    }
    let detail = format!(
        "Repeated query parameter{}: {}. Send each parameter once; this server does not combine two \
         values for the same parameter.",
        if repeated.len() == 1 { "" } else { "s" },
        repeated.join(", "),
    );
    let twice = |name: &&str| Issue {
        path: (*name).to_owned(),
        message: "sent more than once".to_owned(),
    };
    Err(Problem::malformed(detail).with(repeated.iter().map(twice).collect()))
}

/// The address of a list with what is asked of it, for whoever sends the request.
///
/// ```
/// # use openrunic_api_core::with_query;
/// #[derive(serde::Serialize)]
/// struct Sought {
///     family: Option<String>,
///     active: Option<bool>,
/// }
///
/// let sought = Sought { family: Some("Lee & Li".to_owned()), active: None };
/// assert_eq!(with_query("/patients", &sought).unwrap(), "/patients?family=Lee+%26+Li");
/// ```
///
/// # Errors
///
/// When it is not something with named fields.
pub fn with_query(path: &str, query: &impl Serialize) -> Result<String, serde_json::Error> {
    let fields: Map<String, Value> = serde_json::from_value(serde_json::to_value(query)?)?;
    let mut text = form_urlencoded::Serializer::new(String::new());
    for (name, value) in &fields {
        match value {
            Value::Null => {}
            Value::String(value) => {
                text.append_pair(name, value);
            }
            other => {
                text.append_pair(name, &other.to_string());
            }
        }
    }
    let query = text.finish();
    let separator = if query.is_empty() { "" } else { "?" };
    Ok(format!("{path}{separator}{query}"))
}

/// A set of identifiers in a query string: `?ids=` and up to a hundred of them with commas between.
#[derive(Clone, Debug, PartialEq)]
pub struct Ids(pub Vec<Uuid>);

impl IntoIterator for Ids {
    type Item = Uuid;
    type IntoIter = std::vec::IntoIter<Uuid>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl JsonSchema for Ids {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Ids".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string" })
    }
}

impl Serialize for Ids {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let ids: Vec<_> = self.0.iter().map(Uuid::to_string).collect();
        serializer.serialize_str(&ids.join(","))
    }
}

impl<'de> Deserialize<'de> for Ids {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let mut ids = Vec::new();
        for (place, id) in text.split(',').enumerate() {
            let id = Some(id).filter(|id| has_format("uuid", id));
            match id.and_then(|id| Uuid::try_parse(id).ok()) {
                Some(id) => ids.push(id),
                None => {
                    let place = place + 1;
                    return Err(D::Error::custom(format!("Invalid UUID at place {place}")));
                }
            }
        }
        if ids.len() > 100 {
            return Err(D::Error::custom(
                "Too big: expected array to have <=100 items",
            ));
        }
        Ok(Self(ids))
    }
}

/// The body of a request that adds or starts something.
#[derive(Clone, Debug)]
pub struct Body<T>(pub T);

/// The body of a request that changes something. At least one field has to be given.
#[derive(Clone, Debug)]
pub struct Change<T>(pub T);

/// The body of a request that needs none, such as the one that signs an order. Leaving it out is the
/// same as sending `{}`.
#[derive(Clone, Debug)]
pub struct MaybeBody<T>(pub T);

/// A body with nothing in it.
#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Serialize)]
pub struct Nothing {}

impl Rules for Nothing {}

/// Any JSON at all, for a route that has its own way of checking it. It is not published.
#[derive(Clone, Debug)]
pub struct AnyJson(pub Value);

impl<T: DeserializeOwned + JsonSchema + 'static> Described for Body<T> {
    fn describe(operation: &mut Operation) {
        let description = closed(document::<T>());
        operation.reads::<T>(&description);
        operation.body = Some(published(description));
    }
}

impl<T: DeserializeOwned + JsonSchema + 'static> Described for Change<T> {
    fn describe(operation: &mut Operation) {
        Body::<T>::describe(operation);
    }
}

impl<T: DeserializeOwned + JsonSchema + 'static> Described for MaybeBody<T> {
    fn describe(operation: &mut Operation) {
        Body::<T>::describe(operation);
    }
}

impl Described for AnyJson {
    fn describe(_: &mut Operation) {}
}

impl<T: DeserializeOwned + Rules + 'static, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = Problem;

    async fn from_request(request: Request, _: &S) -> Result<Self, Problem> {
        let reader = reader::<T>(request.extensions())?;
        checked(&reader, sent(request).await?).map(Self)
    }
}

impl<T: DeserializeOwned + Rules + 'static, S: Send + Sync> FromRequest<S> for Change<T> {
    type Rejection = Problem;

    async fn from_request(request: Request, _: &S) -> Result<Self, Problem> {
        let reader = reader::<T>(request.extensions())?;
        let change = sent(request).await?;
        if change == json!({}) {
            return Err(Problem::invalid(
                "",
                "the patch must change at least one field",
            ));
        }
        checked(&reader, change).map(Self)
    }
}

impl<T: DeserializeOwned + Rules + 'static, S: Send + Sync> FromRequest<S> for MaybeBody<T> {
    type Rejection = Problem;

    async fn from_request(request: Request, _: &S) -> Result<Self, Problem> {
        let reader = reader::<T>(request.extensions())?;
        let body = bytes(request.into_body()).await?;
        let body = if body.trim_ascii().is_empty() {
            json!({})
        } else {
            parsed(&body)?
        };
        checked(&reader, body).map(Self)
    }
}

impl<S: Send + Sync> FromRequest<S> for AnyJson {
    type Rejection = Problem;

    async fn from_request(request: Request, _: &S) -> Result<Self, Problem> {
        sent(request).await.map(Self)
    }
}

/// The same request with its whole body at hand.
pub(crate) async fn arrived(request: Request) -> Result<Request, Problem> {
    let (parts, body) = request.into_parts();
    Ok(Request::from_parts(parts, bytes(body).await?.into()))
}

async fn bytes(body: body::Body) -> Result<Bytes, Problem> {
    let read = timeout(ARRIVAL, body::to_bytes(body, LARGEST_BODY)).await;
    read.ok().and_then(Result::ok).ok_or_else(|| {
        let largest = LARGEST_BODY / 1024 / 1024;
        Problem::malformed(format!(
            "The request body did not arrive, or is larger than {largest} MiB."
        ))
    })
}

fn parsed(body: &[u8]) -> Result<Value, Problem> {
    let refused = |_| Problem::malformed("The request body is not valid JSON.");
    serde_json::from_slice(body).map_err(refused)
}

async fn sent(request: Request) -> Result<Value, Problem> {
    parsed(&bytes(request.into_body()).await?)
}

fn checked<T: DeserializeOwned + Rules>(reader: &Reader<T>, body: Value) -> Result<T, Problem> {
    let refused = |issues| Problem::validation("The request body failed validation.", issues);
    reader.read_with_rules(body).map_err(refused)
}

/// What reads a `T`, which the route has at hand since it was described.
fn reader<T: 'static>(at_hand: &Extensions) -> Result<Arc<Reader<T>>, Problem> {
    let reader = at_hand.get::<Arc<Reader<T>>>().cloned();
    reader.ok_or_else(|| Problem::internal("a route is served that nobody has described"))
}

/// Something the server has for its routes, or a group of routes for its own: a store, a setting.
///
/// Whoever starts the server puts it there with [`Server::with`](crate::Server::with), and a group with
/// [`Route::with`](crate::Route::with).
#[derive(Debug)]
pub struct Shared<T: ?Sized>(pub Arc<T>);

impl<T: ?Sized> Deref for Shared<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: ?Sized> Described for Shared<T> {
    fn describe(_: &mut Operation) {}
}

impl<T: ?Sized + Send + Sync + 'static, S: Send + Sync> FromRequestParts<S> for Shared<T> {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Problem> {
        let shared = parts.extensions.get::<Arc<T>>().cloned();
        shared.map(Self).ok_or_else(|| {
            let what = std::any::type_name::<T>();
            Problem::internal(format!("the server was started without {what}"))
        })
    }
}

/// A service outside the practice, such as a pharmacy network, if this installation has one.
///
/// It is handed out only by [`after`](Self::after) and [`if_any_after`](Self::if_any_after), because
/// nothing in the database may wait for somebody else. Whoever starts the server puts it there with
/// [`Server::with`](crate::Server::with).
#[derive(Debug)]
pub struct Outside<T: ?Sized>(Option<Arc<T>>);

impl<T: ?Sized> Outside<T> {
    /// Keeps what was done so far, and hands out the service.
    ///
    /// What was read or held before may have changed when the service has answered, so whatever is
    /// changed then has to be held again.
    ///
    /// # Errors
    ///
    /// 501 with this sentence when there is no such service, and 500 when what was done cannot be kept.
    pub async fn after(self, caller: &mut Caller, none: &str) -> Result<Arc<T>, Problem> {
        let service = self.if_any_after(caller).await?;
        service.ok_or_else(|| Problem::not_implemented(none))
    }

    /// The same for a route that goes on without the service when there is none.
    ///
    /// # Errors
    ///
    /// 500 when what was done cannot be kept.
    pub async fn if_any_after(self, caller: &mut Caller) -> Result<Option<Arc<T>>, Problem> {
        if self.0.is_some() {
            caller.keep().await?;
        }
        Ok(self.0)
    }
}

impl<T: ?Sized> Described for Outside<T> {
    fn describe(_: &mut Operation) {}
}

impl<T: ?Sized + Send + Sync + 'static, S: Send + Sync> FromRequestParts<S> for Outside<T> {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Problem> {
        Ok(Self(parts.extensions.get::<Arc<T>>().cloned()))
    }
}

// What axum reads by itself, for routes that are not in the published document.

impl Described for HeaderMap {
    fn describe(_: &mut Operation) {}
}

impl Described for Uri {
    fn describe(_: &mut Operation) {}
}

impl Described for RawQuery {
    fn describe(_: &mut Operation) {}
}

impl<T> Described for Path<T> {
    fn describe(_: &mut Operation) {}
}
