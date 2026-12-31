//! What a route answers with.

use axum::{
    body::Body,
    http::{
        HeaderValue, StatusCode,
        header::{CONTENT_TYPE, LOCATION},
    },
    response::Response,
};
use openrunic_schema::document_as_written;
use schemars::JsonSchema;
use serde::Serialize;

use crate::{
    Problem,
    input::Described,
    openapi::{Operation, closed, published},
};

/// Something a route can answer with.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not something a route can answer with",
    note = "use `Json<T>`, `Created<T>`, `NoContent`, or `Either` of two of them"
)]
pub trait Answer: Described + Send {
    /// The answer as it is sent.
    ///
    /// # Errors
    ///
    /// When it cannot be written down.
    fn into_response(self) -> Result<Response, Problem>;
}

fn json<T: Serialize>(status: StatusCode, value: &T) -> Result<Response, Problem> {
    let mut response = content(JSON, openrunic_schema::json::write(value)?);
    *response.status_mut() = status;
    Ok(response)
}

pub(crate) const JSON: &str = "application/json";

/// 200, with something.
#[derive(Clone, Debug)]
pub struct Json<T>(pub T);

impl<T: JsonSchema> Described for Json<T> {
    fn describe(operation: &mut Operation) {
        let content = published(closed(document_as_written::<T>()));
        operation.answers.insert(200, Some(content));
    }
}

impl<T: Serialize + JsonSchema + Send> Answer for Json<T> {
    fn into_response(self) -> Result<Response, Problem> {
        json(StatusCode::OK, &self.0)
    }
}

/// 201, with what was added and where to find it.
#[derive(Clone, Debug)]
pub struct Created<T> {
    address: Option<String>,
    content: T,
}

impl<T> Created<T> {
    /// What was added is at this address from now on.
    #[must_use]
    pub fn at(address: String, content: T) -> Self {
        Self {
            address: Some(address),
            content,
        }
    }

    /// There is no address where it could be read again.
    #[must_use]
    pub fn without_address(content: T) -> Self {
        Self {
            address: None,
            content,
        }
    }
}

impl<T: JsonSchema> Described for Created<T> {
    fn describe(operation: &mut Operation) {
        let content = published(closed(document_as_written::<T>()));
        operation.answers.insert(201, Some(content));
    }
}

impl<T: Serialize + JsonSchema + Send> Answer for Created<T> {
    fn into_response(self) -> Result<Response, Problem> {
        let mut response = json(StatusCode::CREATED, &self.content)?;
        if let Some(address) = self.address {
            let address = HeaderValue::try_from(address).map_err(Problem::internal)?;
            response.headers_mut().insert(LOCATION, address);
        }
        Ok(response)
    }
}

/// 204: it was done, and there is nothing to say about it.
#[derive(Clone, Copy, Debug)]
pub struct NoContent;

impl Described for NoContent {
    fn describe(operation: &mut Operation) {
        operation.answers.insert(204, None);
    }
}

impl Answer for NoContent {
    fn into_response(self) -> Result<Response, Problem> {
        let mut response = Response::new(Body::empty());
        *response.status_mut() = StatusCode::NO_CONTENT;
        Ok(response)
    }
}

/// One of two answers.
#[derive(Clone, Debug)]
pub enum Either<Left, Right> {
    /// The first.
    Left(Left),
    /// The second.
    Right(Right),
}

impl<Left: Described, Right: Described> Described for Either<Left, Right> {
    fn describe(operation: &mut Operation) {
        Left::describe(operation);
        Right::describe(operation);
    }
}

impl<Left: Answer, Right: Answer> Answer for Either<Left, Right> {
    fn into_response(self) -> Result<Response, Problem> {
        match self {
            Self::Left(answer) => answer.into_response(),
            Self::Right(answer) => answer.into_response(),
        }
    }
}

/// 200, with something that is no JSON, or JSON of a kind of its own: XML, FHIR, or a stream.
///
/// A route that answers with a [`Response`] can set any status and header in it. What is published about
/// it is only what the route [says](crate::Route::says).
///
/// ```
/// # use openrunic_api_core::content;
/// let answer = content("application/xml; charset=utf-8", "<ClinicalDocument/>");
/// assert_eq!(answer.headers()["content-type"], "application/xml; charset=utf-8");
/// ```
#[must_use]
pub fn content(kind: &'static str, content: impl Into<Body>) -> Response {
    let mut response = Response::new(content.into());
    let kind = HeaderValue::from_static(kind);
    response.headers_mut().insert(CONTENT_TYPE, kind);
    response
}

impl Described for Response {
    fn describe(operation: &mut Operation) {
        operation.speaks_for_itself = true;
    }
}

impl Answer for Response {
    fn into_response(self) -> Result<Response, Problem> {
        Ok(self)
    }
}
