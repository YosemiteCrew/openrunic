//! Reading answers aloud: which answer is being read, and how the last one ended.
//!
//! An answer that was cut off was not heard. Whatever speaks reports the same end for one it was
//! told to stop as for one it read to the last word, so an end only counts while its answer is
//! still the one being read. Somebody who hears an amount has to be able to trust that they heard
//! all of it.

use std::collections::HashSet;

use crate::language::speaks;

/// Whether answers can be read aloud here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    /// This browser cannot speak at all. The control is not shown.
    Missing,
    /// It could, but there is no voice on this device.
    NoVoice,
    /// None of its voices speaks the language of the page.
    NotThisLanguage,
    /// It can.
    Ready,
}

impl Voice {
    /// Reads the languages of the voices there are, `None` where the browser cannot speak at all.
    #[must_use]
    pub fn of(languages: Option<&[String]>, wanted: &str) -> Self {
        match languages {
            None => Self::Missing,
            Some([]) => Self::NoVoice,
            Some(languages) if speaks(languages.iter().map(String::as_str), wanted) => Self::Ready,
            Some(_) => Self::NotThisLanguage,
        }
    }

    /// The attribute with the reason why the switch cannot be used.
    #[must_use]
    pub fn note(self) -> Option<&'static str> {
        match self {
            Self::Missing | Self::Ready => None,
            Self::NoVoice => Some("data-no-voice"),
            Self::NotThisLanguage => Some("data-no-language"),
        }
    }
}

/// An answer that is read, in exactly the words that are on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The `id` of its element.
    pub id: String,
    /// What is read.
    pub text: String,
}

/// How the last answer ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// Read to the last word.
    Heard,
    /// Cut off.
    Interrupted,
    /// It could not be read.
    Failed,
}

/// The switch, and what is being read.
#[derive(Clone, Debug, Default)]
pub struct Reading {
    is_on: bool,
    speaking: Option<Answer>,
    /// Every answer that was there to be read, also while the switch was off: turning it on asks
    /// for the next answer and not for the whole conversation.
    offered: HashSet<String>,
    ended: Option<(String, Ending)>,
}

impl Reading {
    /// Turns it on or off. Off in the middle of an answer cuts it off.
    pub fn switch(&mut self, on: bool) {
        self.is_on = on;
        if !on {
            self.interrupt();
        }
    }

    /// Stops the answer that is being read and leaves the switch on.
    pub fn interrupt(&mut self) {
        self.stop(Ending::Interrupted);
    }

    /// The answer in the element with this `id` is complete. It is read when the switch is on, in
    /// place of any other, and each one only once. `text` is only asked for when it is read.
    pub fn offer(&mut self, id: &str, text: impl FnOnce() -> String) {
        if self.offered.insert(id.to_owned()) && self.is_on {
            self.speaking = Some(Answer {
                id: id.to_owned(),
                text: text(),
            });
            self.ended = None;
        }
    }

    /// The voice reports the end of an answer. It only counts for the one that is being read.
    pub fn ended(&mut self, id: &str, ending: Ending) {
        if self.speaking.as_ref().is_some_and(|answer| answer.id == id) {
            self.stop(ending);
        }
    }

    /// Forgets everything, the wish to be read to as well: another record, or a page nobody looks
    /// at. Sound without the words beside it would be a record read into a room somebody has left.
    pub fn revoke(&mut self) {
        *self = Self::default();
    }

    /// The voice went away. Whoever turned it on would wait for a sound that never comes.
    pub fn silence(&mut self, voice: Voice) {
        match voice {
            Voice::Ready => {}
            Voice::Missing => self.revoke(),
            Voice::NoVoice | Voice::NotThisLanguage => self.switch(false),
        }
    }

    fn stop(&mut self, ending: Ending) {
        if let Some(answer) = self.speaking.take() {
            self.ended = Some((answer.id, ending));
        }
    }

    /// Whether the switch is on.
    #[must_use]
    pub fn is_on(&self) -> bool {
        self.is_on
    }

    /// The answer that is being read.
    #[must_use]
    pub fn speaking(&self) -> Option<&Answer> {
        self.speaking.as_ref()
    }

    /// The attribute with the sentence to say now. `last` is the `id` of the last answer or question
    /// on the screen: how an earlier one ended is no longer about what somebody sees.
    #[must_use]
    pub fn says(&self, last: Option<&str>) -> Option<&'static str> {
        if self.speaking.is_some() {
            return Some("data-reading");
        }
        match &self.ended {
            Some((id, Ending::Interrupted)) if Some(id.as_str()) == last => {
                Some("data-interrupted")
            }
            Some((id, Ending::Failed)) if Some(id.as_str()) == last => Some("data-failed"),
            _ => None,
        }
    }
}
