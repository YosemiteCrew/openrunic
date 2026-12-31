//! What a page consists of, and what the answer to a form can be.

use std::fmt;

use axum::body::{Body, Bytes};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use maud::Html;
use openrunic_i18n::Language;
use serde::{Deserialize, Serialize};

use crate::failure::{Failure, FailureKind};
use crate::session::Session;

/// What the function of a page answers.
///
/// A [`Failure`] is passed on with `?`. It becomes a page that says what went wrong, with a way to try
/// again where that can help.
pub type Answer<T = Page> = Result<T, Failure>;

/// A page.
///
/// ```
/// use openrunic_app_core::Page;
/// # use maud::html;
///
/// let page = Page {
///     description: "Everybody who is registered.".into(),
///     ..Page::new("Patients", html! { p { "Nobody yet." } })
/// };
/// # assert_eq!(page.title, "Patients");
/// ```
///
/// The app draws its frame around it: the navigation, the top bar, the messages. An empty text and
/// `None` count as left out.
#[derive(Clone)]
pub struct Page {
    /// The heading, in the case of a sentence and without a full stop.
    pub title: String,
    /// What the tab of the browser says, when that is not the heading: the name of the patient.
    pub tab: String,
    /// One calm line under the heading.
    pub description: String,
    /// Where the page belongs. The last entry is the page itself, and is not a link.
    pub breadcrumb: Vec<Link>,
    /// What can be done here, to the right of the heading. At most one primary button.
    pub actions: Option<Html>,
    /// What steers the whole page, in the top bar: the day, a filter.
    pub controls: Option<Html>,
    /// What stands beside it: the patient, the numbers of the day.
    pub rail: Option<Html>,
    /// What the command palette can do here: some [`Command`](crate::Command)s.
    pub commands: Option<Html>,
    /// The page itself.
    pub body: Html,
    /// What a search engine or a shared link shows. Only a page that is open to everybody has it, and
    /// only a page that has it may be found.
    pub public: Option<Public>,
    /// The other servers that the program in the browser talks to from here, such as the voice of the
    /// practice. The frame says so for all its pages, because a browser keeps the rules it was given
    /// with the first one.
    pub connects: Vec<String>,
    /// What went wrong, when the page is about nothing else. Its words are for the staff, so the frame of an app for
    /// others can say it in its own.
    pub failure: Option<Failure>,
    /// Where somebody can try again, when something went wrong and that may help.
    pub again: Option<String>,
    /// Whether patients read it. The banner for when the server is gone is for the staff otherwise, and asks them to go on
    /// on paper.
    pub for_patients: bool,
}

/// What stands in the head of a page for search engines and for whoever shares its address.
#[derive(Clone)]
pub struct Public {
    /// The language of the page. Its address says it, and not the reader's browser.
    pub language: Language,
    /// The title as it stands in a list of results. Nothing is added to it.
    pub title: String,
    /// The page in a sentence.
    pub description: String,
    /// More of the head: the addresses in the other languages, what a preview shows.
    pub head: Option<Html>,
}

impl Page {
    /// A page with a heading and its content.
    pub fn new(title: impl Into<String>, body: Html) -> Self {
        Self {
            title: title.into(),
            tab: String::new(),
            description: String::new(),
            breadcrumb: Vec::new(),
            actions: None,
            controls: None,
            rail: None,
            commands: None,
            body,
            public: None,
            connects: Vec::new(),
            failure: None,
            again: None,
            for_patients: false,
        }
    }
}

impl fmt::Debug for Page {
    /// Without what is on it. That is somebody's record, and this ends up in logs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Page").finish_non_exhaustive()
    }
}

/// A label and where it leads.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Link {
    /// What it says.
    pub label: String,
    /// Where it leads. Empty for what is here already.
    pub address: String,
}

impl Link {
    /// A link to a page of the app, or to a place on this one.
    pub fn new(label: impl Into<String>, address: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            address: address.into(),
        }
    }
}

/// What the next page says once, after a change: "Patient registered".
///
/// It repeats what the API answered, not what was sent to it.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Message {
    /// How it is meant.
    pub tone: Tone,
    /// What happened, in a few words. Empty when `text` is short enough to say it.
    pub title: String,
    /// More about it.
    pub text: String,
    /// Where to go on from here.
    pub link: Option<Link>,
    /// How to take it back. The button for it stands in the place of the link.
    pub undo: Option<Undo>,
}

/// The button in a [`Message`] that takes back what was just done.
///
/// It sends a form, because taking something back changes something as well.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Undo {
    /// What it says, such as "Undo".
    pub label: String,
    /// Where the form goes.
    pub address: String,
    /// What it sends: which record it is about, and how that was before.
    pub fields: Vec<(String, String)>,
}

/// How a message is meant.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Tone {
    /// It is done.
    #[default]
    Success,
    /// Something to know.
    Info,
    /// It was not done.
    Danger,
}

impl Message {
    /// It is done.
    pub fn done(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            text: text.into(),
            ..Self::default()
        }
    }
}

/// The answer to a form, and a file.
///
/// A form is not answered with a page, because the browser would send it again when somebody loads that page
/// once more. [`Change`](crate::Change) has what there is instead: `done`, `again`, `ask` and `pieces`.
#[derive(Debug)]
pub struct Reply(Response);

/// What `serve` still has to draw. It travels with the response, because drawing a page needs the visit,
/// and for its frame perhaps the API.
#[derive(Clone)]
pub(crate) enum Drawn {
    /// Somebody looks at something.
    Page(Page),
    /// Somebody sent a form, and this is the page that says what about it.
    Again(StatusCode, Page),
    Failure(Failure),
    /// No page was asked: the form came from somewhere else, or the address takes none.
    Refused(StatusCode),
    /// Go to this address.
    Go(StatusCode, String),
    /// Something was changed. Go to this address, and say this there.
    Done(String, Message),
    /// Somebody signed in: the session begins, and they go to this address.
    Begin(Session, String),
    /// The session is over. This is where to go.
    End(String),
    /// It is an answer as it stands.
    AsItIs,
}

impl Reply {
    pub(crate) fn new(drawn: Drawn) -> Self {
        Self(drawn.into_response())
    }

    /// An answer that is not a page and is sent as it is.
    pub(crate) fn as_it_is(mut answer: Response) -> Self {
        answer.extensions_mut().insert(Drawn::AsItIs);
        Self(answer)
    }

    /// A file somebody asked for: `Reply::file("patients.csv", "text/csv; charset=utf-8", content)`.
    ///
    /// Give the link to it `download`, so that the program in the browser leaves it to the browser.
    #[must_use]
    pub fn file(name: &str, content_type: &'static str, content: Vec<u8>) -> Self {
        // A name with a quotation mark or a line break in it could end the header and begin another.
        let name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_graphic() && !"\"\\/%".contains(c) {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let mut answer = Self::raw(StatusCode::OK, content_type, content);
        let how = HeaderValue::from_str(&format!("attachment; filename=\"{name}\""));
        if let Ok(how) = how {
            answer.0.headers_mut().insert(CONTENT_DISPOSITION, how);
        }
        answer
    }

    /// An answer for the program in the browser, which has asked for it by itself: the way to the service that writes
    /// down what somebody says. Nobody sees it, so there is no page around it.
    ///
    /// # Errors
    ///
    /// When it cannot be written as JSON.
    pub fn json(value: &impl Serialize) -> Answer<Self> {
        let content = serde_json::to_vec(value);
        let content = content.map_err(|_| Failure::new(FailureKind::Broken))?;
        Ok(Self::raw(StatusCode::OK, "application/json", content))
    }

    /// A text with this status, for a program that asks.
    pub(crate) fn raw(
        status: StatusCode,
        content_type: &'static str,
        content: impl Into<Bytes>,
    ) -> Self {
        let mut answer = Response::new(Body::from(content.into()));
        *answer.status_mut() = status;
        let headers = answer.headers_mut();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
        Self::as_it_is(answer)
    }
}

impl From<Failure> for Drawn {
    fn from(failure: Failure) -> Self {
        Self::Failure(failure)
    }
}

impl IntoResponse for Drawn {
    /// Without `serve` around it nobody has checked who is asking, so there is no page: only an error.
    fn into_response(self) -> Response {
        let mut answer = StatusCode::INTERNAL_SERVER_ERROR.into_response();
        answer.extensions_mut().insert(self);
        answer
    }
}

impl IntoResponse for Page {
    fn into_response(self) -> Response {
        Drawn::Page(self).into_response()
    }
}

impl IntoResponse for Reply {
    fn into_response(self) -> Response {
        self.0
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        Drawn::Failure(self).into_response()
    }
}
