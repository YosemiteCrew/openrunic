//! One question and what came back, and what of that may be shown.
//!
//! Everything that ADR-0005 and ADR-0006 say about it is decided here and nowhere else, so it can be read in one place,
//! and no page can come to another conclusion. The rule that matters most is in [`Turn::settle`]: an answer whose records
//! have not arrived is a list of claims that nobody can check, so it is not shown at all, and the page says why.

use maud::{Html, html};
use openrunic_api_assistant::turns::{Event, Source, StepState, TurnOutcome};

/// The code of a failure that no API has reported: there was no answer, or it broke off.
pub const UNREACHED: &str = "AGENT_TRANSPORT_FAILED";

/// The code for a change that was proposed to a patient. Nobody but the practice changes a record.
pub const UNEXPECTED_DRAFT: &str = "ASSISTANT_UNEXPECTED_DRAFT";

/// Who reads the answers. ADR-0006 shows a patient less than ADR-0005 shows the staff, because a patient has nobody
/// beside them who knows the record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reader {
    /// Somebody who works at the practice.
    Staff,
    /// A patient. Nothing of a turn that failed is shown to them, and a change that is proposed is a failure.
    Patient,
}

/// How a turn ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    /// The assistant has said everything.
    Completed,
    /// Whoever asked has stopped it, or has asked something else.
    Stopped,
    /// It broke off.
    Failed,
    /// It was never asked. The portal answers some questions with the way to somebody who may.
    Redirected,
}

/// Why nothing is shown although there was something.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Withheld {
    /// The records that it was drawn from did not arrive.
    Unsourced,
    /// It was stopped before the first sentence was complete.
    Incomplete,
}

/// Something the assistant does on the way to an answer, in the words of the API.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Step {
    /// What tells it from the others of the turn.
    key: String,
    /// What it is, such as "Read the latest visit".
    pub label: String,
    /// Whether it is over.
    pub is_done: bool,
}

/// A change that the assistant proposes. Nothing has happened yet.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Draft {
    /// What it would come to: what each line is about, and what it would say.
    pub effect: Vec<(String, String)>,
    /// Whether any of it comes from what a patient or somebody outside of the practice wrote.
    pub is_from_outside: bool,
}

/// Something the assistant has left to a person.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Deferral {
    /// What it would have used.
    pub tool: String,
    /// Why it has not.
    pub reason: String,
}

/// Something that went wrong.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Trouble {
    /// What it was. The words for it belong to the page.
    pub code: String,
    /// What the API says about it, for a code that the page does not know. A patient never reads it.
    pub detail: String,
}

/// What a new event has changed on the screen.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Heard {
    /// Nothing.
    Nothing,
    /// The last paragraph goes on with these words, and nothing else is different.
    Words(String),
    /// Something else.
    More,
}

/// One question and what came back.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    /// The id of its element.
    pub id: String,
    /// What was asked.
    pub question: String,
    /// The answer. It is empty when nothing of it may be shown.
    pub answer: String,
    /// What the assistant did for it.
    pub steps: Vec<Step>,
    /// The records that the answer was drawn from.
    pub sources: Vec<Source>,
    /// What it proposes to change.
    pub drafts: Vec<Draft>,
    /// What it has left to a person.
    pub deferrals: Vec<Deferral>,
    /// What went wrong.
    pub failures: Vec<Trouble>,
    /// How it ended, and `None` while it goes on.
    pub outcome: Option<Outcome>,
    /// Why the answer is empty, when there was one.
    pub withheld: Option<Withheld>,
    reader: Reader,
}

impl Turn {
    /// A question that was just asked. `number` counts them from 0 in every conversation.
    #[must_use]
    pub fn new(number: u32, question: &str, reader: Reader) -> Self {
        Self {
            id: format!("assistant-turn-{number}"),
            question: question.to_owned(),
            answer: String::new(),
            steps: Vec::new(),
            sources: Vec::new(),
            drafts: Vec::new(),
            deferrals: Vec::new(),
            failures: Vec::new(),
            outcome: None,
            withheld: None,
            reader,
        }
    }

    /// A question that the assistant is never asked, see [`Outcome::Redirected`].
    #[must_use]
    pub fn redirected(number: u32, question: &str, reader: Reader) -> Self {
        Self {
            outcome: Some(Outcome::Redirected),
            ..Self::new(number, question, reader)
        }
    }

    /// Adds what the API says next. What arrives after the end is not added.
    pub fn hear(&mut self, event: Event) -> Heard {
        if self.is_over() {
            return Heard::Nothing;
        }
        match event {
            // The question was on the screen before the API has heard of it.
            Event::TurnStarted { .. } => return Heard::Nothing,
            Event::TextDelta { text } => return self.go_on(&text),
            Event::Step {
                label,
                state,
                tool_id,
            } => {
                // For a patient two tools that do the same are one step.
                let key = match self.reader {
                    Reader::Staff => tool_id,
                    Reader::Patient => label.clone(),
                };
                self.step(key, label, state == StepState::Done);
            }
            Event::Sources { entries } => self.sources.extend(entries),
            Event::Proposal { .. } if self.reader == Reader::Patient => {
                self.failures.push(Trouble {
                    code: UNEXPECTED_DRAFT.to_owned(),
                    detail: String::new(),
                })
            }
            Event::Proposal { proposal, .. } => self.drafts.push(Draft {
                effect: proposal
                    .effect
                    .into_iter()
                    .map(|line| (line.label, line.value))
                    .collect(),
                is_from_outside: proposal.derived_from_untrusted,
            }),
            Event::Deferred { tool_id, reason } => self.deferrals.push(Deferral {
                tool: tool_id,
                reason,
            }),
            Event::Failed { code, detail, .. } => self.failures.push(Trouble { code, detail }),
            Event::TurnFinished { outcome, .. } => self.settle(match outcome {
                TurnOutcome::Completed => Outcome::Completed,
                TurnOutcome::Failed => Outcome::Failed,
            }),
        }
        Heard::More
    }

    /// The same turn as it would be if somebody stopped it now. One that is over stays as it is: whoever presses the
    /// button a moment too late must not lose the end of a complete answer.
    #[must_use]
    pub fn stopped(&self) -> Self {
        self.ended(|turn| turn.settle(Outcome::Stopped))
    }

    /// The same turn as it would be if nothing more arrived.
    #[must_use]
    pub fn broken_off(&self) -> Self {
        self.ended(|turn| {
            turn.failures.push(Trouble {
                code: UNREACHED.to_owned(),
                detail: String::new(),
            });
            turn.settle(Outcome::Failed);
        })
    }

    fn ended(&self, end: impl FnOnce(&mut Self)) -> Self {
        let mut turn = self.clone();
        if !turn.is_over() {
            end(&mut turn);
        }
        turn
    }

    /// Whether nothing more will come.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.outcome.is_some()
    }

    /// Whether the answer may be read aloud, in exactly the words that are on the screen.
    ///
    /// Something that failed, was left to a person or is only proposed stands beside the answer and changes what it
    /// means, and a voice that reads the answer alone would sound more certain than the page. An answer that somebody
    /// has stopped is one that they did not want to hear.
    #[must_use]
    pub fn may_be_read_aloud(&self) -> bool {
        self.outcome == Some(Outcome::Completed)
            && self.failures.is_empty()
            && self.deferrals.is_empty()
            && self.drafts.is_empty()
            && !self.answer.is_empty()
    }

    /// Whether the answer may be read while it is being written.
    ///
    /// The staff can judge what they read. A patient cannot, and would remember an answer that is taken away again
    /// because it came without its records. So for them there is not a word of it before those have come.
    fn may_be_followed(&self) -> bool {
        self.reader == Reader::Staff || !self.sources.is_empty()
    }

    /// The paragraphs of the answer, each with this class. There are none as long as it may not be read.
    ///
    /// While the answer goes on, the last one has an id, so that more can be added to it. When it is complete and may be
    /// read aloud, it is marked for that.
    #[must_use]
    pub fn paragraphs(&self, class: &str) -> Html {
        // Of an answer that is over this hides nothing: without records there is none left.
        let all = paragraphs(if self.may_be_followed() {
            &self.answer
        } else {
            ""
        });
        let last = all.len().saturating_sub(1);
        let id = |place: usize| (!self.is_over() && place == last).then(|| self.growing());
        let drawn = html! {
            @for (place, text) in all.iter().enumerate() {
                p class=(class) id=[id(place)] { (text) }
                // A voice makes a pause here.
                "\n\n"
            }
        };
        html! {
            @if self.may_be_read_aloud() { div data-answer { (drawn) } } @else { (drawn) }
        }
    }

    /// The id of the paragraph that is still being written.
    pub(crate) fn growing(&self) -> String {
        format!("{}-text", self.id)
    }

    /// The answer goes on.
    fn go_on(&mut self, text: &str) -> Heard {
        let place = |answer: &str| {
            let all = paragraphs(answer);
            all.last().map(|last| (all.len(), last.len()))
        };
        let before = place(&self.answer);
        self.answer.push_str(text);
        let after = place(&self.answer);
        match (before, after) {
            _ if before == after || !self.may_be_followed() => Heard::Nothing,
            (Some((count, length)), Some((now, _))) if count == now => {
                let more = paragraphs(&self.answer)
                    .last()
                    .and_then(|last| last.get(length..));
                more.map_or(Heard::More, |more| Heard::Words(more.to_owned()))
            }
            _ => Heard::More,
        }
    }

    /// A step begins, or is over. One that is over does not begin again.
    fn step(&mut self, key: String, label: String, is_done: bool) {
        match self.steps.iter_mut().find(|step| step.key == key) {
            Some(known) => known.is_done |= is_done,
            None => self.steps.push(Step {
                key,
                label,
                is_done,
            }),
        }
    }

    /// Decides what of the turn may be shown now that it is over.
    fn settle(&mut self, outcome: Outcome) {
        self.outcome = Some(outcome);
        let said = self.answer.trim();
        let kept = if outcome == Outcome::Stopped {
            whole_sentences(said)
        } else {
            said
        };
        let is_kept_from = outcome == Outcome::Failed && self.reader == Reader::Patient;
        self.withheld = if said.is_empty() || is_kept_from {
            None
        } else if self.sources.is_empty() {
            Some(Withheld::Unsourced)
        } else {
            kept.is_empty().then_some(Withheld::Incomplete)
        };
        self.answer = if self.withheld.is_some() || is_kept_from {
            String::new()
        } else {
            kept.to_owned()
        };
        if is_kept_from {
            // Without an answer above them they would read like the records of one that somebody has checked.
            self.sources.clear();
        }
    }
}

/// An answer is written in paragraphs with empty lines between them.
fn paragraphs(answer: &str) -> Vec<&str> {
    let all = answer
        .split("\n\n")
        .map(|text| text.trim_start_matches('\n'));
    all.filter(|text| !text.trim().is_empty()).collect()
}

/// Everything up to the end of the last sentence that is complete.
///
/// A sentence that ends in the middle is not a shorter answer. Half of a clinical sentence can say the opposite of the
/// whole one.
fn whole_sentences(text: &str) -> &str {
    let mut ends = text
        .match_indices(['.', '!', '?'])
        .filter_map(|(at, sign)| {
            let rest = text.get(at + sign.len()..)?;
            let rest = rest.strip_prefix(['"', '\'', ')', ']']).unwrap_or(rest);
            let is_end = rest.is_empty() || rest.starts_with(char::is_whitespace);
            is_end.then_some(text.len() - rest.len())
        });
    text.get(..ends.next_back().unwrap_or_default())
        .unwrap_or_default()
}
