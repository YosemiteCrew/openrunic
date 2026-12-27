//! An answer that arrives bit by bit: what the API says while it is still at work, and the page that grows
//! with it.

use std::convert::Infallible;
use std::mem::take;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};

use axum::body::Body;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderName, HeaderValue};
use axum::response::Response;
use futures_core::Stream;
use maud::{Html, html};
use serde::de::DeserializeOwned;

use crate::api::Api;
use crate::page::Answer;

/// The program in the browser says with this that it can put the pieces of an answer where they belong, and
/// finds out by it whether the answer consists of any.
pub(crate) const STREAM: HeaderName = HeaderName::from_static("x-openrunic-stream");

/// What the API says bit by bit: server-sent events, each with one value in JSON.
///
/// It comes from [`Change::stream`](crate::Change::stream).
pub struct Events {
    answer: reqwest::Response,
    api: Api,
    path: String,
    /// What has arrived and is no whole line yet.
    waiting: Vec<u8>,
    /// What the event says that is arriving.
    said: Vec<u8>,
    is_over: bool,
}

impl Events {
    pub(crate) fn new(answer: reqwest::Response, api: Api, path: &str) -> Self {
        Self {
            answer,
            api,
            path: path.to_owned(),
            waiting: Vec::new(),
            said: Vec::new(),
            is_over: false,
        }
    }

    /// Waits for what the API says next. `None` means that it has said everything.
    ///
    /// An event that is no `T` is passed over: an API that is newer than this app may say more, and what it
    /// says besides is no reason to throw away the rest.
    ///
    /// # Errors
    ///
    /// When the connection to the API breaks before it has said everything.
    pub async fn next<T: DeserializeOwned>(&mut self) -> Answer<Option<T>> {
        loop {
            while let Some(said) = self.event() {
                if let Ok(event) = serde_json::from_slice(&said) {
                    return Ok(Some(event));
                }
            }
            if self.is_over {
                return Ok(None);
            }
            match self.answer.chunk().await {
                Ok(Some(bytes)) => self.waiting.extend_from_slice(&bytes),
                // The last event counts as well when the empty line after it is missing.
                Ok(None) => {
                    self.is_over = true;
                    self.waiting.extend_from_slice(b"\n\n");
                }
                Err(error) => return Err(self.api.silent(&self.path, &error)),
            }
        }
    }

    /// Reads line by line until an event is complete, which is what an empty line says.
    fn event(&mut self) -> Option<Vec<u8>> {
        while let Some(end) = self.waiting.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.waiting.drain(..=end).collect();
            let line = line.strip_suffix(b"\n").unwrap_or(&line);
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if line.is_empty() && !self.said.is_empty() {
                return Some(take(&mut self.said));
            }
            // An event has other lines as well, such as its name. It is the value that says what it is.
            if let Some(more) = line.strip_prefix(b"data:") {
                if !self.said.is_empty() {
                    self.said.push(b'\n');
                }
                self.said.extend_from_slice(more);
            }
        }
        None
    }
}

/// Adds to a page that somebody is looking at. It comes from [`Change::pieces`](crate::Change::pieces).
///
/// Each function names the element it is for the way a link does: `#answer`.
#[derive(Clone, Default)]
pub struct Pieces(Arc<Mutex<String>>);

impl Pieces {
    /// Adds something at the end of an element.
    pub fn append(&self, into: &str, piece: Html) {
        self.write(into, "append", None, &piece);
    }

    /// Puts something in the place of everything in an element.
    pub fn replace(&self, into: &str, piece: Html) {
        self.write(into, "replace", None, &piece);
    }

    /// What [`replace`](Self::replace) is to do when somebody presses the button that stops the answer. The
    /// browser has to know it before, because nothing arrives any more by then.
    pub fn replace_if_stopped(&self, into: &str, piece: Html) {
        self.write(into, "replace", Some("stopped"), &piece);
    }

    /// The same for when the connection breaks.
    pub fn replace_if_lost(&self, into: &str, piece: Html) {
        self.write(into, "replace", Some("lost"), &piece);
    }

    fn write(&self, into: &str, how: &str, when: Option<&str>, piece: &Html) {
        let piece = html! {
            template data-into=(into) data-how=(how) data-when=[when] { (piece) }
        };
        self.lock().push_str(&piece.into_string());
    }

    fn lock(&self) -> MutexGuard<'_, String> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The body of such an answer.
///
/// The work goes on while the browser asks for more of it. When the browser is gone nobody asks, so the work
/// is dropped with the connection, and with it the question to the API.
struct Growing {
    /// `None` once it is done.
    work: Option<Pin<Box<dyn Future<Output = ()> + Send>>>,
    pieces: Pieces,
}

impl Stream for Growing {
    type Item = Result<String, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let growing = &mut *self;
        if let Some(work) = &mut growing.work
            && work.as_mut().poll(context).is_ready()
        {
            growing.work = None;
        }
        let written = take(&mut *growing.pieces.lock());
        match &growing.work {
            _ if !written.is_empty() => Poll::Ready(Some(Ok(written))),
            Some(_) => Poll::Pending,
            None => Poll::Ready(None),
        }
    }
}

/// An answer that is written while `work` goes on.
pub(crate) fn growing(pieces: Pieces, work: impl Future<Output = ()> + Send + 'static) -> Response {
    let work = Some(Box::pin(work) as Pin<Box<_>>);
    let mut answer = Response::new(Body::from_stream(Growing { work, pieces }));
    let headers = answer.headers_mut();
    let html = HeaderValue::from_static("text/html; charset=utf-8");
    headers.insert(CONTENT_TYPE, html);
    headers.insert(STREAM, HeaderValue::from_static("1"));
    answer
}
