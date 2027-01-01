//! Whose form it is.
//!
//! People share a computer at a practice. A page that somebody has left open is still there after somebody else has
//! signed in, and what is pressed on it then must not go out under the wrong name. So every form says whose page it stands
//! on. A form with a text keeps it when the session of whoever typed it is over, and has it closed: whoever comes to the
//! screen next can neither read it nor send it as their own.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use axum::body::Bytes;
use serde::{Deserialize, Serialize};

use crate::failure::{Failure, FailureKind};
use crate::page::Answer;
use crate::serve::Server;
use crate::session::Session;

/// The field of a form that is kept when the session of whoever fills it in has ended. In the page that keeps it, this
/// field has the whole form in it, closed.
pub(crate) const KEPT: &str = "kept";

/// What the field says as long as there is nothing to keep.
pub(crate) const WANTED: &str = "true";

/// The field of every form that says whose page it stands on.
pub(crate) const SIGNED_IN_AS: &str = "signed-in-as";

tokio::task_local! {
    /// Who is signed in while a page is drawn. A form asks for it here, so that nobody who writes one has to think of it.
    pub(crate) static READER: Option<String>;
}

/// What has become of a form. The visit is there before anybody has read the form, so this is written down later.
#[derive(Clone, Debug, Default)]
pub(crate) struct Fate(Arc<Known>);

#[derive(Debug, Default)]
struct Known {
    /// It comes from the page that had kept it.
    is_sent_again: AtomicBool,
    /// It was sent before, and nobody knows whether it was saved then.
    is_unsure: AtomicBool,
    /// The API was asked to save something of it now, and has not said no.
    may_be_saved: AtomicBool,
}

impl Fate {
    pub fn is_sent_again(&self) -> bool {
        self.0.is_sent_again.load(Ordering::Relaxed)
    }

    /// Whether saving this would perhaps save it a second time.
    pub fn is_unsure(&self) -> bool {
        self.0.is_unsure.load(Ordering::Relaxed)
    }

    /// Writes down what the API has said when it was asked to save something.
    pub fn hear<T>(&self, answer: &Answer<T>) {
        let is_no =
            |failure: &Failure| failure.kind.is_a_no() || failure.kind == FailureKind::SignedOut;
        if !answer.as_ref().is_err_and(is_no) {
            self.0.may_be_saved.store(true, Ordering::Relaxed);
        }
    }
}

/// What a form has sent, and who has typed it.
#[derive(Clone, Deserialize, Serialize)]
struct Kept {
    subject: String,
    sent: String,
    /// Whether the API may have saved it already, or a part of it.
    #[serde(default)]
    may_be_saved: bool,
}

/// The form that a request brings with it, set aside until it is known whether whoever sent it may still do so. A copy
/// is the same one.
#[derive(Clone)]
pub(crate) struct Typed {
    server: Arc<Server>,
    /// Whose session the browser has, whether it still counts or not. The first answer after it is over takes it away,
    /// also one to another tab. Then only the form says who has typed something.
    subject: Option<String>,
    kept: Arc<OnceLock<Kept>>,
    fate: Fate,
}

impl Typed {
    pub fn new(server: &Arc<Server>, session: Option<&Session>, fate: Fate) -> Self {
        Self {
            server: Arc::clone(server),
            subject: session.map(|session| session.person.subject.clone()),
            kept: Arc::default(),
            fate,
        }
    }

    /// Sets a form aside if it wants that. One that comes from the page that keeps it was typed by whoever is named in
    /// it, and not by whoever sends it now.
    pub fn set_aside(&self, sent: &Bytes) {
        let kept = match field(sent, KEPT).as_deref() {
            None => None,
            Some(WANTED) => {
                let subject = field(sent, SIGNED_IN_AS).or_else(|| self.subject.clone());
                subject.map(|subject| Kept {
                    subject,
                    sent: String::from_utf8_lossy(sent).into_owned(),
                    may_be_saved: false,
                })
            }
            Some(closed) => self.server.cookies.kept.open(closed),
        };
        if let Some(kept) = kept {
            self.kept.get_or_init(|| kept);
        }
    }

    /// What a form means to send: itself, or what the page that keeps one has in it.
    ///
    /// # Errors
    ///
    /// When it was not this server that has closed it, and when somebody else has typed it.
    pub fn open(&self, sent: Bytes) -> Answer<Bytes> {
        self.set_aside(&sent);
        if field(&sent, KEPT).is_none_or(|field| field == WANTED) {
            return Ok(sent);
        }
        let kept = self.kept.get().filter(|_| !self.is_by_somebody_else());
        let kept = kept.ok_or_else(|| Failure::new(FailureKind::Refused))?;
        let known = &self.fate.0;
        known.is_sent_again.store(true, Ordering::Relaxed);
        known.is_unsure.store(kept.may_be_saved, Ordering::Relaxed);
        Ok(Bytes::from(kept.sent.clone()))
    }

    /// Whether the browser has the session of somebody else than whoever has typed this.
    pub fn is_by_somebody_else(&self) -> bool {
        let kept = self.kept.get();
        kept.is_some_and(|kept| self.subject.as_ref() != Some(&kept.subject))
    }

    /// Whether the API may have saved this or a part of it, now or when it was sent before.
    pub fn may_be_saved(&self) -> bool {
        let before = self.kept.get().is_some_and(|kept| kept.may_be_saved);
        before || self.fate.0.may_be_saved.load(Ordering::Relaxed)
    }

    /// All of it for the page that keeps it, if there is something to keep.
    pub fn closed(&self) -> Option<String> {
        let kept = Kept {
            may_be_saved: self.may_be_saved(),
            ..self.kept.get()?.clone()
        };
        self.server.cookies.kept.close(&kept)
    }
}

/// What a form has in one of the fields that are about this.
fn field(sent: &[u8], which: &str) -> Option<String> {
    let mut pairs = form_urlencoded::parse(sent);
    let found = pairs.find(|(name, _)| name == which);
    found.map(|(_, text)| text.into_owned())
}
