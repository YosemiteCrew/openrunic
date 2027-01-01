//! What a page is given: who is there, in which language, when, and the way to the API.

use std::collections::BTreeSet;
use std::ops::Deref;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Path, RawPathParams, Request, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use jiff::Timestamp;
use maud::Html;
use openrunic_i18n::{Language, say};
use reqwest::Method;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;
use uuid::Uuid;

use crate::address::{ROWS, address, landing, nth_page};
use crate::cookie::Way;
use crate::draw::Again;
use crate::failure::{Failure, FailureKind};
use crate::form::{Form, Mistakes};
use crate::kept::{Fate, READER, Typed};
use crate::page::{Answer, Drawn, Message, Page, Reply};
use crate::sent::{self, Sent};
use crate::serve::Server;
use crate::session::{Person, Session};
use crate::settings::Settings;
use crate::stream::{self, Events, Pieces};
use crate::{draw, oidc};

/// Somebody who is signed in looks at something.
///
/// A page asks for this and there is no other way to the API, so there is no page that forgot to find out
/// who is there. It cannot change anything: that takes a [`Change`]. All it can tell the API is that somebody was
/// shown something: [`Visit::seen`].
///
/// ```
/// use axum::{Router, routing::get};
/// use openrunic_app_core::{Answer, Page, Visit};
/// # use maud::html;
///
/// async fn hello(visit: Visit) -> Answer {
///     Ok(Page::new("Hello", html! { p { (visit.person.display_name) } }))
/// }
///
/// let pages: Router = Router::new().route("/hello", get(hello));
/// # let _ = pages;
/// ```
#[derive(Clone)]
pub struct Visit {
    /// The language they read. Every text is looked up in it: `say!(visit.t, "nav.patients")`.
    pub t: Language,
    /// Who they are.
    pub person: Person,
    /// When this is: one moment for the whole page.
    pub now: Timestamp,
    /// Where they are, without what stands behind the question mark.
    pub path: String,
    /// The same with it, for trying again. `None` when they sent a form: going there again would lose what they typed.
    pub(crate) again: Option<String>,
    /// When their session is over, whatever they do.
    pub(crate) ends: Timestamp,
    pub(crate) token: String,
    /// Whether the program in the browser has sent this and can put the pieces of an answer where they
    /// belong.
    pub(crate) takes_pieces: bool,
    /// What has become of the form that they have sent.
    pub(crate) fate: Fate,
    /// In `State`, because it is the program's own and nothing that came with the request. That is also how the tools
    /// that follow what a visitor sends can tell the two apart.
    pub(crate) server: State<Arc<Server>>,
}

/// What is read of one page of a list, whatever is in it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rows<T> {
    data: Vec<T>,
    page: Pages,
    left_out: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pages {
    total: u64,
    total_pages: u64,
}

/// How often a list is read when it changes each time meanwhile.
const TIMES: usize = 5;

impl Visit {
    /// The settings of this server.
    #[must_use]
    pub fn settings(&self) -> &Settings {
        &self.server.settings
    }

    /// Asks the API for something: `visit.get::<PatientAnswer>(&path::patient(id)).await?`.
    ///
    /// # Errors
    ///
    /// When the API refuses, does not know it, or does not answer. Pass it on with `?`, or give it to
    /// [`Visit::part`].
    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Answer<T> {
        self.call(Method::GET, path, None::<&()>).await
    }

    /// Asks the API for what fits: `visit.find::<Patients>(path::PATIENTS, &filter).await?`. What is `None` in
    /// the filter is not asked for.
    ///
    /// # Errors
    ///
    /// As [`Visit::get`].
    pub async fn find<T: DeserializeOwned>(
        &self,
        path: &str,
        filter: &(impl Serialize + Sync),
    ) -> Answer<T> {
        self.get(&address(path, filter)).await
    }

    /// Tells the API that they are shown something, such as a message: `visit.seen(&path::read_message(id)).await`. It
    /// is for an address that takes this for true once and changes nothing when it is told again.
    ///
    /// The page stands whether the API takes it or not. What it did not take is new to them again the next time.
    pub async fn seen(&self, path: &str) {
        let _: Answer<IgnoredAny> = self.call(Method::POST, path, None::<&()>).await;
    }

    /// Asks the API for everything that fits, page after page: `visit.all::<MedicationAnswer>(path, &filter)`.
    ///
    /// This is for what has to be complete, such as the medicines of a patient. Half of them would look like
    /// all of them. For a list that somebody looks through use [`Visit::find`], and say on the page how many
    /// there are.
    ///
    /// Each page is a question of its own. When something comes or goes in between, the rows behind it are on another
    /// page than before, so one of them would be missing or there twice. So the list is read again when there are more
    /// or fewer of them than on the first page. As many that have come as have gone are not noticed.
    ///
    /// # Errors
    ///
    /// As [`Visit::get`], for whichever page it is, and when the list has changed each time.
    pub async fn all<T: DeserializeOwned>(
        &self,
        path: &str,
        filter: &(impl Serialize + Sync),
    ) -> Answer<Vec<T>> {
        Ok(self.every_page(path, filter, false).await?.0)
    }

    /// The same for a list that is about many patients, such as the visits of today:
    /// `visit.all_open::<EncounterAnswer>(path, &filter)`. What is in charts that are closed to whoever is looking is not in
    /// it, and the number says how many rows that is.
    ///
    /// The API keeps the whole list back from [`Visit::all`] because of one closed chart, and hardly anybody may open every
    /// chart of a practice. So whoever shows such a list says the number as well: [`closed`](crate::closed) does.
    ///
    /// # Errors
    ///
    /// As [`Visit::all`].
    pub async fn all_open<T: DeserializeOwned>(
        &self,
        path: &str,
        filter: &(impl Serialize + Sync),
    ) -> Answer<(Vec<T>, u64)> {
        self.every_page(path, filter, true).await
    }

    async fn every_page<T: DeserializeOwned>(
        &self,
        path: &str,
        filter: &(impl Serialize + Sync),
        open_only: bool,
    ) -> Answer<(Vec<T>, u64)> {
        'again: for _ in 0..TIMES {
            let (mut all, mut total) = (Vec::new(), None);
            for page in 1.. {
                let address = nth_page(path, filter, page, open_only);
                let rows: Rows<T> = self.get(&address).await?;
                if *total.get_or_insert(rows.page.total) != rows.page.total {
                    continue 'again;
                }
                // An empty page ends it as well, so that an API that has lost count cannot keep us here.
                let is_last = page >= rows.page.total_pages || rows.data.is_empty();
                all.extend(rows.data);
                if is_last {
                    return Ok((all, rows.left_out.unwrap_or_default()));
                }
            }
        }
        Err(Failure::new(FailureKind::Broken))
    }

    /// The rows with these identifiers, for the names in a list of something else: whose results these are.
    ///
    /// It is one question for a hundred of them, which is as many as the API takes at once, and none when there are
    /// none. It never fails, because a list of work without the names is still a list of work. Whoever is not among the
    /// answers is shown as missing on the page, and never as anybody else.
    pub async fn named<T: DeserializeOwned>(
        &self,
        path: &str,
        ids: impl IntoIterator<Item = Uuid>,
    ) -> Vec<T> {
        #[derive(Serialize)]
        struct These<'a> {
            ids: &'a [Uuid],
        }
        let ids: BTreeSet<Uuid> = ids.into_iter().collect();
        let ids: Vec<Uuid> = ids.into_iter().collect();
        let mut named = Vec::new();
        for ids in ids.chunks(ROWS) {
            let rows: Answer<Rows<T>> = self.get(&nth_page(path, &These { ids }, 1, false)).await;
            named.extend(rows.map(|rows| rows.data).unwrap_or_default());
        }
        named
    }

    /// Draws something that stands beside what the page is about, whether it came or not.
    ///
    /// When it did not, the page still stands, and says in this place what went wrong. It is never an
    /// empty list: nobody could tell that from "there are none". For what somebody looked for with a form there is
    /// [`Form::part`].
    ///
    /// # Errors
    ///
    /// Only when nobody is signed in any more, because then there is no page either.
    pub fn part<T>(
        &self,
        subject: &str,
        answer: Answer<T>,
        draw: impl FnOnce(T) -> Html,
    ) -> Answer<Html> {
        let again = self.again.as_deref().map(Again::Open);
        draw::part(self.t, subject, answer, draw, again.as_ref())
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&(impl Serialize + Sync)>,
    ) -> Answer<T> {
        self.server.api.ask(&self.token, method, path, body).await
    }
}

/// Somebody who is signed in sent a form.
///
/// It is a [`Visit`] as well, and it is the only one that can change something. A browser never sends one by
/// following a link, and a request that did not come from a page of ours never gets here.
#[derive(Clone)]
pub struct Change<F> {
    /// What was in the form.
    pub values: F,
    /// The names of the fields that somebody has left, while they are still filling it in.
    left: Vec<String>,
    visit: Visit,
}

impl<F> Deref for Change<F> {
    type Target = Visit;

    fn deref(&self) -> &Visit {
        &self.visit
    }
}

impl<F> Change<F> {
    /// Has the API record something.
    ///
    /// # Errors
    ///
    /// What the API refused, field by field, ready to be shown in the form: [`Change::again`]. It is not a
    /// [`Failure`] and cannot be passed on with `?`, because what somebody typed would be gone then.
    ///
    /// A page that had kept the form may not know whether all of it was saved then. In that case the API is not asked a
    /// second time: the form comes back and says so, and whoever sent it can look before they save it once more.
    pub async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &(impl Serialize + Sync),
    ) -> Result<T, Mistakes> {
        self.save(Method::POST, path, body).await
    }

    /// Asks the API a question that is too long for an address, such as whether a medicine goes with the others that
    /// somebody takes: `change.check::<ScreeningAnswer>(path::SCREEN, &medicine).await`. The answer is only looked at,
    /// and nothing is recorded.
    ///
    /// # Errors
    ///
    /// As [`Visit::get`]. It is not one of the mistakes in the form, as with [`Change::post`]: that a medicine could not
    /// be checked is something to say on the page, and nothing that whoever typed it can put right.
    pub async fn check<T: DeserializeOwned>(
        &self,
        path: &str,
        question: &(impl Serialize + Sync),
    ) -> Answer<T> {
        self.visit.call(Method::POST, path, Some(question)).await
    }

    /// Has the API change something.
    ///
    /// # Errors
    ///
    /// As [`Change::post`].
    pub async fn patch<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &(impl Serialize + Sync),
    ) -> Result<T, Mistakes> {
        self.save(Method::PATCH, path, body).await
    }

    async fn save<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &(impl Serialize + Sync),
    ) -> Result<T, Mistakes> {
        if self.visit.fate.is_unsure() {
            return Err(Failure::new(FailureKind::Unreachable).into());
        }
        let answer = self.visit.call(method, path, Some(body)).await;
        self.visit.fate.hear(&answer);
        Ok(answer?)
    }

    /// Has the API work on something and tell bit by bit how far it is: the assistant.
    ///
    /// ```
    /// use maud::html;
    /// use openrunic_app_core::{Answer, Change, Page, Reply};
    /// use serde_json::{Value, json};
    ///
    /// # #[derive(serde::Deserialize)] struct Question { question: String }
    /// async fn ask(change: Change<Question>) -> Answer<Reply> {
    ///     let question = json!({ "message": change.values.question });
    ///     let mut events = match change.stream("/bff/v0/agent/turns", &question).await {
    ///         Ok(events) => events,
    ///         Err(mistakes) => return change.again(&mistakes, Page::new("Assistant", html! {})),
    ///     };
    ///     if change.takes_pieces() {
    ///         return change.pieces("#answer", "this answer", async move |pieces| {
    ///             while let Some(event) = events.next::<Value>().await? {
    ///                 pieces.append("#answer", html! { p { (event["text"].as_str().unwrap_or_default()) } });
    ///             }
    ///             Ok(())
    ///         });
    ///     }
    ///     // Without the program in the browser there is one page, once all of it is there.
    ///     let mut text = String::new();
    ///     while let Some(event) = events.next::<Value>().await? {
    ///         text += event["text"].as_str().unwrap_or_default();
    ///     }
    ///     change.ask(Page::new("Assistant", html! { p id="answer" { (text) } }))
    /// }
    /// ```
    ///
    /// # Errors
    ///
    /// As [`Change::post`], when the API does not even begin.
    pub async fn stream(
        &self,
        path: &str,
        body: &(impl Serialize + Sync),
    ) -> Result<Events, Mistakes> {
        let api = &self.visit.server.api;
        Ok(api.stream(&self.visit.token, path, body).await?)
    }

    /// Whether the page can grow while the API goes on. Otherwise the answer is a page, once everything is
    /// there.
    #[must_use]
    pub fn takes_pieces(&self) -> bool {
        self.visit.takes_pieces
    }

    /// Whether this comes from the page that had kept it when the session ended. The answer takes the place of that
    /// page, so it has to be a whole one, also where the program in the browser takes only the form out of it otherwise.
    #[must_use]
    pub fn is_sent_again(&self) -> bool {
        self.visit.fate.is_sent_again()
    }

    /// Answers bit by bit: `work` adds to the page what arrives, and may take a while.
    ///
    /// When it ends with a failure, what went wrong is added to the element `into`, which was to show
    /// `subject`. When somebody goes away in the meantime, `work` ends where it is waiting.
    ///
    /// # Errors
    ///
    /// Never, as [`Change::done`].
    pub fn pieces<Work>(
        &self,
        into: &str,
        subject: &str,
        work: impl FnOnce(Pieces) -> Work,
    ) -> Answer<Reply>
    where
        Work: Future<Output = Answer<()>> + Send + 'static,
    {
        let pieces = Pieces::default();
        let work = work(pieces.clone());
        let (t, last) = (self.t, pieces.clone());
        let (into, subject) = (into.to_owned(), subject.to_owned());
        let work = async move {
            if let Err(failure) = work.await {
                last.append(&into, draw::failure(t, &failure, &subject, None));
            }
        };
        // The answer has begun long before the last form in it is drawn.
        let reader = Some(self.person.subject.clone());
        let answer = stream::growing(pieces, READER.scope(reader, work));
        Ok(Reply::as_it_is(answer))
    }

    /// The form with what was typed, and with what is wrong with it.
    pub fn form<'a>(&'a self, mistakes: &'a Mistakes) -> Form<'a, F> {
        Form::sent(&self.values, mistakes)
    }

    /// The same while somebody is still filling it in: the answer to [`PostForm::live`](crate::PostForm::live).
    ///
    /// Only the fields that they have been in and left say what is wrong with them. Nobody wants to hear that a
    /// date is not complete while they are typing it. Once the form was sent and came back, all of them do, and what
    /// is put right goes away at once.
    pub fn form_so_far<'a>(&'a self, mistakes: &'a Mistakes) -> Form<'a, F> {
        self.form(mistakes).so_far(&self.left)
    }

    /// It is done. The browser goes to `address`, and the page there says so, once.
    ///
    /// # Errors
    ///
    /// Never. It is an `Answer`, so that it can be the last line of a page.
    pub fn done(&self, address: impl Into<String>, message: Message) -> Answer<Reply> {
        Ok(Reply::new(Drawn::Done(address.into(), message)))
    }

    /// Nothing was changed, so there is nothing to say. The browser goes to `address`, where the button leads that
    /// somebody has pressed.
    ///
    /// # Errors
    ///
    /// Never, as [`Change::done`].
    pub fn go(&self, address: impl Into<String>) -> Answer<Reply> {
        let address = address.into();
        Ok(Reply::new(Drawn::Go(StatusCode::SEE_OTHER, address)))
    }

    /// It is not done: the page again, with everything that was typed and what is wrong with it.
    ///
    /// # Errors
    ///
    /// When the session ended in the meantime. Then there is no page to show.
    pub fn again(&self, mistakes: &Mistakes, page: Page) -> Answer<Reply> {
        match &mistakes.failure {
            Some(failure) if failure.kind == FailureKind::SignedOut => Err(Failure::clone(failure)),
            _ => Ok(Reply::new(Drawn::Again(
                StatusCode::UNPROCESSABLE_ENTITY,
                page,
            ))),
        }
    }

    /// Nothing is done yet: the page with a question ("Really?"), or with what was found while somebody
    /// types.
    ///
    /// # Errors
    ///
    /// Never, as [`Change::done`].
    pub fn ask(&self, page: Page) -> Answer<Reply> {
        Ok(Reply::new(Drawn::Again(StatusCode::OK, page)))
    }
}

/// Somebody on a page that is open to everybody.
#[derive(Clone)]
pub struct Guest {
    /// The language they read.
    pub t: Language,
    /// When this is.
    pub now: Timestamp,
    /// Where they are, without what stands behind the question mark.
    pub path: String,
    /// Who they are, when they are signed in all the same.
    pub person: Option<Person>,
    /// How the browser reaches this server.
    pub(crate) way: Way,
    /// In `State` for the reason that [`Visit`] has.
    pub(crate) server: State<Arc<Server>>,
}

impl Guest {
    /// The settings of this server.
    #[must_use]
    pub fn settings(&self) -> &Settings {
        &self.server.settings
    }

    /// Sends somebody on who has nothing to see at this address.
    #[must_use]
    pub fn go(&self, address: impl Into<String>) -> Reply {
        Reply::new(Drawn::Go(StatusCode::TEMPORARY_REDIRECT, address.into()))
    }
}

/// Somebody who is not signed in sent a form: the one for signing in.
pub struct Entry<F> {
    /// What was in the form.
    pub values: F,
    guest: Guest,
}

impl<F> Deref for Entry<F> {
    type Target = Guest;

    fn deref(&self) -> &Guest {
        &self.guest
    }
}

impl<F> Entry<F> {
    /// Asks the API for something with a token that somebody just gave us. Whether it is a good one is the
    /// API's decision.
    ///
    /// # Errors
    ///
    /// [`FailureKind::SignedOut`] when the API does not accept the token.
    pub async fn get<T: DeserializeOwned>(&self, token: &str, path: &str) -> Answer<T> {
        let server = &self.server;
        server.api.ask(token, Method::GET, path, None::<&()>).await
    }

    /// Signs somebody in, and sends them where they wanted to go: `next`, or the first page.
    ///
    /// Every session begins here, or at the end of [`sign_in_server`](crate::sign_in_server). It is a new
    /// one each time, whatever the browser had before.
    ///
    /// # Errors
    ///
    /// When the token is longer than a browser keeps.
    pub fn enter(&self, token: String, person: Person, next: Option<&str>) -> Answer<Reply> {
        self.guest.enter(token, person, next).map(Reply::new)
    }

    /// The form with what was typed, and with what is wrong with it.
    pub fn form<'a>(&'a self, mistakes: &'a Mistakes) -> Form<'a, F> {
        Form::sent(&self.values, mistakes)
    }

    /// The page again, with what was typed and what is wrong with it.
    ///
    /// # Errors
    ///
    /// Never, as [`Change::done`].
    pub fn again(&self, page: Page) -> Answer<Reply> {
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        Ok(Reply::new(Drawn::Again(status, page)))
    }
}

impl Guest {
    pub(crate) fn enter(&self, token: String, person: Person, next: Option<&str>) -> Answer<Drawn> {
        let begun = oidc::random().map(|number| Session {
            number,
            token,
            person,
            started: self.now,
            seen: self.now,
        });
        // Whether it fits is found out here, where somebody can still be told, and not when the browser
        // has dropped it.
        let begun = begun.filter(|session| self.server.cookies.session.fits(session));
        let session = begun.ok_or_else(|| Failure::new(FailureKind::Broken))?;
        let next = landing(next, self.server.app.home).to_owned();
        Ok(Drawn::Begin(session, next))
    }
}

/// What the address of a page says behind the question mark: a day, a filter, a drawer that is open.
///
/// ```
/// use openrunic_app_core::{Answer, Asked, Page, Visit};
/// use serde::Deserialize;
/// # use maud::html;
///
/// #[derive(Default, Deserialize)]
/// #[serde(default)]
/// struct Shown {
///     q: String,
///     page: Option<u32>,
/// }
///
/// async fn list(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
/// #   let _ = (visit, shown.page);
///     Ok(Page::new("Patients", html! { p { (shown.q) } }))
/// }
/// ```
///
/// An address can be typed, kept for a year, or come from somewhere else. What makes no sense in it counts as not
/// said, and the page is shown all the same.
pub struct Asked<T>(pub T);

impl<S: Sync, T: Default + DeserializeOwned> FromRequestParts<S> for Asked<T> {
    type Rejection = Failure;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Answer<Self> {
        let query = parts.uri.query().unwrap_or_default();
        Ok(Self(sent::query(query).unwrap_or_default()))
    }
}

/// The identifier in an address such as `/patients/{id}`, or several: `Id<(Uuid, Uuid)>`.
///
/// What is not one is not found, as everything else that is not there. One that is a word, `Id<String>`, has letters
/// and digits in it and `-`, `_`, `.` or `:` between them, because it becomes a part of a path to the API, where a
/// slash or two dots would lead to something else.
pub struct Id<T = Uuid>(pub T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for Id<T> {
    type Rejection = Failure;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Answer<Self> {
        let none = || Failure::new(FailureKind::NotFound);
        let words = RawPathParams::from_request_parts(parts, state).await;
        let words = words.map_err(|_| none())?;
        if !words.iter().all(|(_, word)| is_plain(word)) {
            return Err(none());
        }
        let path = Path::from_request_parts(parts, state).await;
        path.map(|Path(id)| Self(id)).map_err(|_| none())
    }
}

fn is_plain(word: &str) -> bool {
    let is_known = |sign: u8| sign.is_ascii_alphanumeric() || b"-_.:".contains(&sign);
    !word.starts_with('.') && word.bytes().all(is_known)
}

impl<S: Sync> FromRequestParts<S> for Visit {
    type Rejection = Failure;

    /// `serve` puts it there when somebody is signed in. An open page that asks for it although nobody is
    /// leads to the page for signing in.
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Answer<Self> {
        let visit = parts.extensions.get::<Self>().cloned();
        visit.ok_or_else(|| Failure::new(FailureKind::SignedOut))
    }
}

impl<S: Sync> FromRequestParts<S> for Guest {
    type Rejection = Failure;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Answer<Self> {
        let guest = parts.extensions.get::<Self>().cloned();
        guest.ok_or_else(|| Failure::new(FailureKind::Broken))
    }
}

impl<S: Send + Sync, F: DeserializeOwned> FromRequest<S> for Change<F> {
    type Rejection = Failure;

    async fn from_request(request: Request, state: &S) -> Answer<Self> {
        let (visit, sent) = received::<S, Visit, F>(request, state).await?;
        let is_theirs = |subject| subject == visit.person.subject;
        if !sent.signed_in_as.is_none_or(is_theirs) {
            return Err(Failure {
                detail: say!(visit.t, "auth.signedOut.other").to_owned(),
                ..Failure::new(FailureKind::Refused)
            });
        }
        let visit = Visit {
            again: None,
            ..visit
        };
        Ok(Self {
            values: sent.values,
            left: sent.left,
            visit,
        })
    }
}

impl<S: Send + Sync, F: DeserializeOwned> FromRequest<S> for Entry<F> {
    type Rejection = Failure;

    async fn from_request(request: Request, state: &S) -> Answer<Self> {
        // Whose page it stands on does not matter here: everybody may come in, and everybody may leave.
        let (guest, sent) = received::<S, Guest, F>(request, state).await?;
        let values = sent.values;
        Ok(Self { values, guest })
    }
}

/// How long a form may take to arrive. That is enough for a long note over a bad line.
const PATIENCE: Duration = Duration::from_secs(30);

/// Waits for what a form has sent.
pub(crate) async fn arrived<S: Send + Sync>(request: Request, state: &S) -> Answer<Bytes> {
    let sent = timeout(PATIENCE, Bytes::from_request(request, state)).await;
    let sent = sent.ok().and_then(Result::ok);
    sent.ok_or_else(|| Failure::new(FailureKind::Refused))
}

/// Who sent a form, and what is in it.
async fn received<S, Who, F>(request: Request, state: &S) -> Answer<(Who, Sent<F>)>
where
    S: Send + Sync,
    Who: FromRequestParts<S, Rejection = Failure>,
    F: DeserializeOwned,
{
    // An address that somebody can follow must not change anything, whatever its page asks for.
    if request.method() != Method::POST {
        return Err(Failure::new(FailureKind::Broken));
    }
    let (mut parts, body) = request.into_parts();
    let who = Who::from_request_parts(&mut parts, state).await?;
    let typed = parts.extensions.get::<Typed>().cloned();
    let typed = typed.ok_or_else(|| Failure::new(FailureKind::Broken))?;
    let sent = arrived(Request::from_parts(parts, body), state).await?;
    let sent = typed.open(sent)?;
    let form = sent::form(&sent).map_err(|error| Failure {
        detail: error.to_string(),
        ..Failure::new(FailureKind::Refused)
    })?;
    Ok((who, form))
}
