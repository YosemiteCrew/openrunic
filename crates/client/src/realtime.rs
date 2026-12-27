//! What a transcription service says over a live connection, and when a question is over.
//!
//! Only what somebody said counts. Such a service can also answer, in words, in a voice or by
//! asking to use a tool, and none of that is asked for or looked at.
//!
//! The hard part is the end. When somebody presses stop, words can still be on their way: the
//! service may not have said yet that it heard anything. So a question is over when everything the
//! service has mentioned is settled, and not with the first text that arrives.

use std::collections::{BTreeMap, BTreeSet};

use crate::dictation::{Failure, Report};

/// The message that says there is nothing more to come.
pub const COMMIT: &str = r#"{"type":"input_audio_buffer.commit"}"#;

/// A message of the service, as far as anybody reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    /// Its type.
    pub kind: String,
    /// The stretch of speech it is about.
    pub item: Option<String>,
    /// The words in it.
    pub text: Option<String>,
}

/// One question, from the press to its last word.
#[derive(Clone, Debug, Default)]
pub struct Question {
    /// Whether the service itself decides where a stretch of speech ends.
    service_decides: bool,
    is_audio_flowing: bool,
    is_stopping: bool,
    /// Nothing was reported when stop was pressed, so the connection decides when it is over.
    is_lingering: bool,
    /// The service was told that nothing more comes and has not confirmed it.
    awaits_commit: bool,
    /// Every stretch that is not settled, with the words so far.
    pending: BTreeMap<String, Stretch>,
    settled: BTreeSet<String>,
}

#[derive(Clone, Debug, Default)]
struct Stretch {
    words: String,
    is_committed: bool,
}

/// What has to happen after a press on stop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stop {
    /// The service has to be told that nothing more comes, with [`COMMIT`].
    pub commit: bool,
    /// Nothing is on its way, so the question is over.
    pub is_over: bool,
}

impl Question {
    /// Begins a question. `turns` says who decides where a stretch of speech ends, as the service
    /// was set up: `server` for the service, anything else for the person who presses stop.
    #[must_use]
    pub fn new(turns: &str) -> Self {
        Self {
            service_decides: turns == "server",
            ..Self::default()
        }
    }

    /// The microphone is open and sound is flowing.
    pub fn listening(&mut self) -> Report {
        self.is_audio_flowing = true;
        Report::Listening
    }

    /// Reads a message and says what there is to report. After [`Report::Ended`] or
    /// [`Report::Failed`] the question is over and the connection has to be closed.
    pub fn read(&mut self, message: Message) -> Vec<Report> {
        let Message { kind, item, text } = message;
        match (kind.as_str(), item, text) {
            ("conversation.item.input_audio_transcription.delta", Some(item), Some(text)) => {
                let Some(stretch) = self.stretch(item) else {
                    return Vec::new();
                };
                stretch.words.push_str(&text);
                vec![Report::Heard {
                    words: stretch.words.clone(),
                    settled: false,
                }]
            }
            ("conversation.item.input_audio_transcription.completed", Some(item), Some(words)) => {
                self.pending.remove(&item);
                if !self.settled.insert(item) {
                    return Vec::new();
                }
                let settled = Report::Heard {
                    words,
                    settled: true,
                };
                std::iter::once(settled).chain(self.end()).collect()
            }
            ("input_audio_buffer.speech_started", Some(item), _) => {
                self.stretch(item);
                Vec::new()
            }
            ("input_audio_buffer.committed", Some(item), _) => {
                if let Some(stretch) = self.stretch(item) {
                    stretch.is_committed = true;
                }
                self.awaits_commit = false;
                self.end().into_iter().collect()
            }
            ("conversation.item.input_audio_transcription.failed" | "error", ..) => {
                vec![Report::Failed(Failure::Failed)]
            }
            _ => Vec::new(),
        }
    }

    /// Somebody pressed stop. The microphone is off from now on, and what was said still counts.
    ///
    /// The service is only told that nothing more comes when it is waiting for that. Telling it
    /// when everything is settled is an error on its side, and would end a dictation that worked
    /// as one that failed.
    pub fn stop(&mut self) -> Stop {
        if self.is_stopping {
            return Stop::default();
        }
        self.is_stopping = true;
        self.is_lingering = self.service_decides
            && self.is_audio_flowing
            && self.pending.is_empty()
            && self.settled.is_empty();
        self.awaits_commit =
            !self.service_decides || self.pending.values().any(|stretch| !stretch.is_committed);
        Stop {
            commit: self.awaits_commit,
            is_over: self.end().is_some(),
        }
    }

    /// The stretch with this name, which is a new one the first time. `None` when it is settled:
    /// whatever still arrives about it is a repetition.
    fn stretch(&mut self, item: String) -> Option<&mut Stretch> {
        (!self.settled.contains(&item)).then(|| self.pending.entry(item).or_default())
    }

    fn end(&self) -> Option<Report> {
        let is_over = self.is_stopping
            && !self.is_lingering
            && !self.awaits_commit
            && self.pending.is_empty();
        is_over.then_some(Report::Ended)
    }
}
