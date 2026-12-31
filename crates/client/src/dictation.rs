//! Asking by voice: what the microphone is doing, and what becomes of the words.
//!
//! Three rules hold here whatever hears the words.
//!
//! Permission is not a wish. A browser remembers that this address may use the microphone and does
//! not ask again, so only a press opens it: no page, no other record and no earlier session does.
//!
//! What is shown is the microphone and not the button. Between the press and the first sound lies
//! the question whether it may be used, and saying "listening" there would be a claim about an
//! open microphone that is not true.
//!
//! What belongs to one session never reaches the next. Whatever hears the words reports a last
//! result and an end after it was told to stop, and by then somebody may be looking at another
//! record.

use crate::text::{cut, trimmed};

/// Whether speech can become text here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hearing {
    /// This browser has nothing that could do it without sending the sound away, or has not said
    /// so yet. The control is not shown.
    #[default]
    Missing,
    /// The language of the page is not one it can do.
    NotThisLanguage,
    /// The device could do the language once somebody has installed it.
    NotInstalled,
    /// It can.
    Ready,
}

impl Hearing {
    /// Reads what the browser says about the language when it is asked what it can do on the device
    /// itself. A language that could be downloaded is not downloaded: nobody asked for that.
    #[must_use]
    pub fn on_the_device(answer: &str) -> Self {
        match answer {
            "available" => Self::Ready,
            "downloadable" | "downloading" => Self::NotInstalled,
            _ => Self::NotThisLanguage,
        }
    }
}

/// Why a session ended without words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The person or the browser said no to the microphone.
    Denied,
    /// The microphone worked and nobody said anything.
    NoSpeech,
    /// There is no microphone that could be opened.
    NoAudio,
    /// It would only have worked by sending the sound away, so nothing was sent.
    OffDevice,
    /// Something else.
    Failed,
}

impl Failure {
    /// Reads the name of an error of the browser's own speech recognition. `None` is for a session
    /// that was called off, which is no failure.
    #[must_use]
    pub fn of_recognition(name: &str) -> Option<Self> {
        Some(match name {
            "aborted" => return None,
            "not-allowed" | "service-not-allowed" => Self::Denied,
            "no-speech" => Self::NoSpeech,
            "audio-capture" => Self::NoAudio,
            "language-not-supported" | "network" => Self::OffDevice,
            _ => Self::Failed,
        })
    }

    /// Reads the name of the error with which a browser refuses to open the microphone.
    #[must_use]
    pub fn of_microphone(name: &str) -> Self {
        match name {
            "NotAllowedError" | "SecurityError" => Self::Denied,
            "NotFoundError" | "NotReadableError" | "OverconstrainedError" => Self::NoAudio,
            _ => Self::Failed,
        }
    }
}

/// What whatever hears the words reports about a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// The microphone is open.
    Listening,
    /// Words, which may still change unless they are settled.
    Heard {
        /// The words.
        words: String,
        /// Whether they are final.
        settled: bool,
    },
    /// The session is over.
    Ended,
    /// The session is over, and this is why.
    Failed(Failure),
}

/// What the microphone is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Nothing is open.
    #[default]
    Idle,
    /// Somebody asked for it. The browser may be asking whether it may be used.
    Starting,
    /// Sound is being heard.
    Listening,
}

/// One control and its microphone.
#[derive(Clone, Debug, Default)]
pub struct Dictation {
    session: u32,
    phase: Phase,
    heard: String,
    failure: Option<Failure>,
}

impl Dictation {
    /// Somebody pressed the button. Says the number of the session that begins, or `None` while one
    /// is open: a second press is not a second microphone.
    pub fn ask(&mut self) -> Option<u32> {
        if self.phase != Phase::Idle {
            return None;
        }
        *self = Self {
            session: self.session.wrapping_add(1),
            phase: Phase::Starting,
            ..Self::default()
        };
        Some(self.session)
    }

    /// Takes a report about a session and says the words that are settled with it. They go into the
    /// field and are kept nowhere else. A report about any session but the open one is dropped.
    pub fn report(&mut self, session: u32, report: Report) -> Option<String> {
        if session != self.session || self.phase == Phase::Idle {
            return None;
        }
        match report {
            Report::Listening => self.phase = Phase::Listening,
            Report::Heard { words, settled } => {
                self.heard.clear();
                if settled {
                    return Some(words);
                }
                self.heard = words;
            }
            Report::Ended => self.close(None),
            Report::Failed(failure) => self.close(Some(failure)),
        }
        None
    }

    /// Ends whatever is open and forgets how the last session ended: another record, another
    /// language, or a page nobody looks at any more. What is in the field stays, because it is
    /// theirs.
    pub fn revoke(&mut self) {
        self.close(None);
    }

    fn close(&mut self, failure: Option<Failure>) {
        self.phase = Phase::Idle;
        self.heard.clear();
        self.failure = failure;
    }

    /// Whether a session is open, from the press to its end.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// The words that may still change.
    #[must_use]
    pub fn heard(&self) -> &str {
        &self.heard
    }

    /// The attribute of the control with the sentence to say now, if there is something to say. An
    /// open microphone comes before how the last session ended.
    #[must_use]
    pub fn says(&self) -> Option<&'static str> {
        match (self.phase, self.failure) {
            (Phase::Starting, _) => Some("data-starting"),
            (Phase::Listening, _) => Some("data-listening"),
            (Phase::Idle, None) => None,
            (Phase::Idle, Some(Failure::Denied)) => Some("data-denied"),
            (Phase::Idle, Some(Failure::NoSpeech)) => Some("data-no-speech"),
            (Phase::Idle, Some(Failure::NoAudio)) => Some("data-no-audio"),
            (Phase::Idle, Some(Failure::OffDevice)) => Some("data-off-device"),
            (Phase::Idle, Some(Failure::Failed)) => Some("data-failed"),
        }
    }
}

/// The attribute with the sentence under the button: what happens to the sound when it is pressed,
/// or why it cannot be. `None` where the control is not shown at all.
#[must_use]
pub fn note(hearing: Hearing, by_service: bool) -> Option<&'static str> {
    match (hearing, by_service) {
        (Hearing::Missing, _) => None,
        (Hearing::Ready, false) => Some("data-hint"),
        (Hearing::Ready, true) => Some("data-hint-service"),
        (Hearing::NotThisLanguage, false) => Some("data-no-language"),
        (Hearing::NotThisLanguage, true) => Some("data-no-language-service"),
        (Hearing::NotInstalled, _) => Some("data-not-installed"),
    }
}

/// Adds what was said to what is in the field. Somebody who typed half a question and said the rest
/// meant both halves. `limit` is what the field takes: a browser only holds typing to it, not a
/// value that is set.
#[must_use]
pub fn add(current: &str, said: &str, limit: Option<usize>) -> String {
    let said = trimmed(said);
    if said.is_empty() {
        return current.to_owned();
    }
    let before = current.trim_end_matches(crate::text::is_space);
    let space = if before.is_empty() { "" } else { " " };
    let text = format!("{before}{space}{said}");
    match limit {
        Some(limit) => cut(&text, limit).to_owned(),
        None => text,
    }
}
