//! The words behind an item of the inbox: everything that was said in a conversation, and what somebody has answered in a
//! form. The item says only that there is something to read.

use std::collections::{BTreeMap, BTreeSet};

use maud::{Html, html};
use openrunic_api_forms::definitions::DefinitionAnswer;
use openrunic_api_forms::path::{definition, submission};
use openrunic_api_forms::submissions::SubmissionAnswer;
use openrunic_api_inbox::messages::{MessageAnswer, MessageQuery, ThreadAnswer};
use openrunic_api_inbox::path::{messages, thread};
use openrunic_api_inbox::tasks::TaskAnswer;
use openrunic_app_core::{Answer, Failure, FailureKind, Visit, format};
use openrunic_database::tables::forms::{FormSubmission, FormSubmissionStatus};
use openrunic_database::tables::inbox::{MessageSenderType, MessageThread, ThreadKind};
use openrunic_forms_engine::{self as engine, Choice, Field, Kind, is_blank};
use openrunic_i18n::{Language, Number, say};
use openrunic_schema::Instant;
use openrunic_ui::{Description, DescriptionList};
use serde_json::Value;
use uuid::Uuid;

use crate::inbox::{same_patient, subject};
use crate::people::{self, Patients};

/// The conversation that an item is about.
pub(crate) async fn conversation(visit: &Visit, task: &TaskAnswer) -> Answer<ThreadAnswer> {
    let id = subject::<MessageThread>(task);
    let id = id.ok_or_else(|| Failure::new(FailureKind::NotFound))?;
    visit.get(&thread(id)).await
}

/// Everything that was said in a conversation.
pub(crate) struct Said {
    /// When the conversation was changed last, as far as it is on the page. Every message changes it.
    pub(crate) until: Instant,
    /// Whether the patient reads it. The staff talk about a patient among themselves as well.
    pub(crate) is_with_the_patient: bool,
    /// Each message with whoever wrote it, the oldest first.
    messages: Vec<(String, MessageAnswer)>,
}

impl Said {
    /// Reads the conversation first and then what was said in it.
    ///
    /// A message that is sent between the two is on the page and still counts as new, so whoever answers has to look once
    /// more. The other way round it would be missing, and nobody would hear of it.
    pub(crate) async fn read(
        visit: &Visit,
        task: &TaskAnswer,
        patients: &Patients,
    ) -> Answer<Self> {
        let conversation = conversation(visit, task).await?;
        same_patient(visit.t, task, conversation.patient_id)?;
        let there = messages(conversation.id);
        let said: Vec<MessageAnswer> = visit.all(&there, &MessageQuery::default()).await?;
        let staff: BTreeSet<Uuid> = said.iter().filter_map(|said| said.sender_user_id).collect();
        let mut names = BTreeMap::new();
        for id in staff {
            names.insert(id, people::clinician(visit, Some(id)).await);
        }
        let t = visit.t;
        let patient = conversation.patient_id.and_then(|id| patients.find(id));
        let patient = patient.map(|patient| patient.name.full());
        let who = |said: &MessageAnswer| {
            let (name, or_else) = match said.sender_type {
                MessageSenderType::User => (
                    said.sender_user_id.and_then(|id| names.get(&id)),
                    say!(t, "inbox.said.staff"),
                ),
                MessageSenderType::Patient => (patient.as_ref(), say!(t, "inbox.said.patient")),
                MessageSenderType::RelatedPerson => (None, say!(t, "inbox.said.relative")),
                MessageSenderType::System => (None, say!(t, "inbox.said.automatic")),
            };
            name.map_or(or_else, String::as_str).to_owned()
        };
        Ok(Self {
            until: conversation.updated_at,
            is_with_the_patient: conversation.kind == ThreadKind::Patient,
            messages: said.into_iter().map(|said| (who(&said), said)).collect(),
        })
    }

    pub(crate) fn draw(&self, visit: &Visit) -> Html {
        let t = visit.t;
        if self.messages.is_empty() {
            return html! { p class="or-body" { (say!(t, "inbox.said.nothing")) } };
        }
        html! {
            ol class="or-said" aria-label=(say!(t, "inbox.said.label")) {
                @for (who, said) in &self.messages {
                    @let when = format::recent_moment(t, *said.sent_at, visit.now);
                    li {
                        p class="or-caption or-muted" { (say!(t, "inbox.said.who", who = who, when = when)) }
                        p class="or-body or-written" { (said.body) }
                    }
                }
            }
        }
    }
}

/// What somebody has filled in, with the form that asks for it.
pub(crate) struct Filled {
    asked: DefinitionAnswer,
    sent: SubmissionAnswer,
}

/// Something that stands on the page of a form.
enum Line {
    Heading(String),
    Text(String),
    /// A question, and the answer to it.
    Answer(String, String),
}

impl Filled {
    pub(crate) async fn read(visit: &Visit, task: &TaskAnswer) -> Answer<Self> {
        let id = subject::<FormSubmission>(task);
        let id = id.ok_or_else(|| Failure::new(FailureKind::NotFound))?;
        let sent: SubmissionAnswer = visit.get(&submission(id)).await?;
        same_patient(visit.t, task, Some(sent.patient_id))?;
        let asked = visit.get(&definition(sent.form_definition_id)).await?;
        Ok(Self { asked, sent })
    }

    /// Whose answers they are, and when they came.
    pub(crate) fn about(&self, visit: &Visit, patient: &str) -> String {
        let t = visit.t;
        match self.sent.completed_at {
            Some(at) => {
                let when = format::recent_moment(t, *at, visit.now);
                say!(t, "inbox.answers.sent", patient = patient, when = when)
            }
            None => say!(t, "inbox.answers.begun", patient = patient),
        }
    }

    pub(crate) fn draw(&self, t: Language) -> Html {
        let lines = self.lines(t);
        let are_answers =
            |line: &Line, next: &Line| matches!((line, next), (Line::Answer(..), Line::Answer(..)));
        html! {
            div class="or-filled" {
                @if self.sent.status == FormSubmissionStatus::EnteredInError {
                    p class="or-body" { strong { (say!(t, "inbox.answers.withdrawn")) } }
                }
                @for lines in lines.chunk_by(are_answers) {
                    @match lines {
                        [Line::Heading(heading)] => { h3 class="or-overline" { (heading) } }
                        [Line::Text(text)] => { p class="or-small or-muted or-written" { (text) } }
                        answers => { (list(answers)) }
                    }
                }
            }
        }
    }

    /// The questions as they stood on the page, each with its answer. One that somebody has passed over is there as well,
    /// because that is something to know.
    ///
    /// A question that was not on the page is not here either: its answer is only kept in case the question comes back, and
    /// nobody stands by it. An answer to something that the form does not ask is at the end, under the name that it came
    /// with, so that nothing is sent in that nobody reads. So is every answer when nobody can make a form of the definition.
    fn lines(&self, t: Language) -> Vec<Line> {
        let answers = &self.sent.values;
        let form = self.asked.form();
        let mut lines = Vec::new();
        if let Some(form) = &form {
            let states = form.states(answers);
            let fields = form.definition().fields.iter();
            for field in fields.filter(|field| states.shows(&field.key, 0)) {
                let repetitions = field.repetitions(answers);
                if repetitions == 0 {
                    lines.push(line(t, field, answers.get(&field.key)));
                }
                for repetition in 0..repetitions {
                    let number = t.number(repetition + 1);
                    lines.push(Line::Heading(format!("{} {number}", field.label)));
                    for child in field.children() {
                        if states.shows(&child.key, repetition) {
                            let all = answers.get(&child.key);
                            lines.push(line(t, child, all.and_then(|all| all.get(repetition))));
                        }
                    }
                }
            }
        }
        let is_asked = |key: &str| form.as_ref().is_some_and(|form| form.field(key).is_some());
        let others = answers.iter().filter(|(key, _)| !is_asked(key));
        lines.extend(others.map(|(key, answer)| Line::Answer(key.clone(), as_it_is(answer))));
        lines
    }
}

/// What stands on the page for one field.
fn line(t: Language, field: &Field, answer: Option<&Value>) -> Line {
    let label = field.label.clone();
    match &field.kind {
        Kind::SectionHeader { .. } => Line::Heading(label),
        Kind::StaticText { text } => Line::Text(text.clone()),
        kind => {
            let nothing = || say!(t, "inbox.answers.none").to_owned();
            let answer = answer.filter(|answer| !is_blank(answer));
            let words = answer.map_or_else(nothing, |answer| in_words(t, kind, answer));
            Line::Answer(label, words)
        }
    }
}

/// An answer as the page of the form has it. What is kept of a choice is its value, which can be a code.
fn in_words(t: Language, kind: &Kind, answer: &Value) -> String {
    let chosen = |options: &[Choice], value: &str| {
        let choice = options.iter().find(|choice| choice.value == value);
        choice.map_or(value, |choice| &choice.label).to_owned()
    };
    match (kind.read(answer), kind) {
        (Ok(engine::Answer::Text(value)), Kind::SingleSelect { options }) => chosen(options, value),
        (Ok(engine::Answer::Choices(values)), Kind::MultiSelect { options, .. }) => {
            let values: Vec<_> = values.iter().map(|value| chosen(options, value)).collect();
            values.join(", ")
        }
        (Ok(engine::Answer::Number(number)), kind) => {
            let number = Number::try_from(number);
            let number = number.map_or_else(|_| as_it_is(answer), |number| t.exact_number(number));
            match kind {
                Kind::Number {
                    unit: Some(unit), ..
                } => format!("{number} {}", format::unit(unit)),
                _ => number,
            }
        }
        (Ok(engine::Answer::Flag(true)), _) => say!(t, "inbox.answers.yes").to_owned(),
        (Ok(engine::Answer::Flag(false)), _) => say!(t, "inbox.answers.no").to_owned(),
        (Ok(engine::Answer::Day(day)), _) => format::date(t, day),
        (Ok(engine::Answer::Moment(at)), _) => format::moment(t, *at),
        (Ok(engine::Answer::Code { code, display, .. }), _) => {
            let words = |words| format!("{words} ({code})");
            display.map_or_else(|| code.to_owned(), words)
        }
        _ => as_it_is(answer),
    }
}

/// An answer in the characters in which it is kept.
fn as_it_is(answer: &Value) -> String {
    let text = answer.as_str().map(str::to_owned);
    text.unwrap_or_else(|| answer.to_string())
}

fn list(answers: &[Line]) -> Html {
    let answers = answers.iter().filter_map(|line| match line {
        Line::Answer(question, answer) => Some(Description {
            term: question,
            value: html! { span class="or-written" { (answer) } },
            ..Description::default()
        }),
        Line::Heading(_) | Line::Text(_) => None,
    });
    let answers: Vec<_> = answers.collect();
    html! { (DescriptionList { items: &answers, ..DescriptionList::default() }) }
}
