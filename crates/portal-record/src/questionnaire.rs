//! One form of a patient, and what they answer in it.
//!
//! What it asks, which questions belong to which answers and what counts as an answer is said by the form itself, which
//! `openrunic-forms-engine` reads. Saving never insists on an answer: half a form is of more use to a clinician than one
//! that somebody has given up on.

use std::collections::BTreeMap;

use maud::{Html, html};
use openrunic_api_forms::definitions::DefinitionAnswer;
use openrunic_api_forms::path::{complete_submission, definition, submission};
use openrunic_api_forms::submissions::{Completion, SubmissionAnswer, SubmissionChange};
use openrunic_api_portal::forms::{FormAnswer, FormProgress};
use openrunic_api_portal::path::FORMS;
use openrunic_app_core::{
    Answer, Change, Failure, FailureKind, Form, Id, Message, Mistakes, Page, PostForm, Reply, Visit,
};
use openrunic_database::tables::forms::FormCompletedByType;
use openrunic_forms_engine::{
    self as engine, Answers, Binding, Definition, Fault, Field, Kind, is_blank,
};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Button, ButtonVariant, Card, Icon, Press};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::MESSAGES;
use crate::forms::{self, address, page};

/// The id of the form, and the beginning of the ids in it.
const FORM: &str = "answers";

/// What somebody has answered, as the browser sends it.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Draft {
    /// By the key of the question. Yes is `true`, and a choice is the value that the practice keeps for it, so an answer
    /// does not depend on the language it was given in.
    answers: BTreeMap<String, String>,
    /// What was saved for each question when the page was drawn, and an empty text for no answer. It tells what somebody has
    /// changed here from what was changed since then. The browser sends it for the questions that they have seen.
    was: BTreeMap<String, String>,
    /// The questions at which the page says that something else was saved. The next button they press decides what counts,
    /// and nothing before that: the browser has the form looked over whenever it wants to.
    told: Vec<String>,
    /// The questions that were not on the page when they pressed the last button, or not with the answer that is saved. It
    /// says so at them for as long.
    unseen: Vec<String>,
    step: Step,
}

impl Draft {
    fn was(&self, key: &str) -> &str {
        self.was.get(key).map_or("", String::as_str)
    }

    /// What somebody has typed at a question, unless it stood there already when the page was drawn.
    fn typed_here(&self, key: &str) -> Option<&String> {
        self.answers
            .get(key)
            .filter(|typed| *typed != self.was(key))
    }
}

/// Which button was pressed.
#[derive(Clone, Copy, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Step {
    /// The first one on the page, which Enter presses as well.
    #[default]
    Save,
    /// The practice gets it.
    Send,
}

/// Whether the practice has the form already.
///
/// The portal is asked before the form itself, because it refuses somebody whose portal the practice has turned off. It
/// gives a patient their own forms and no others, so one that is not among them does not exist here, whoever has it.
async fn is_sent(visit: &Visit, id: Uuid) -> Answer<bool> {
    let forms: Vec<FormAnswer> = visit.get(FORMS).await?;
    match forms.iter().find(|form| form.id == id) {
        Some(form) if form.status == FormProgress::Submitted => Ok(true),
        Some(form) if form.editable => Ok(false),
        _ => Err(Failure::new(FailureKind::NotFound)),
    }
}

/// A form that a patient has begun, with what is kept of it.
struct Sheet {
    form: engine::Form,
    kept: SubmissionAnswer,
}

impl Sheet {
    async fn read(visit: &Visit, id: Uuid) -> Answer<Self> {
        let kept: SubmissionAnswer = visit.get(&submission(id)).await?;
        let asked: DefinitionAnswer = visit.get(&definition(kept.form_definition_id)).await?;
        let form = compiled(asked).ok_or_else(|| Failure::new(FailureKind::Unreadable))?;
        Ok(Self { form, kept })
    }

    /// Every question of the form, whether it belongs to the answers or not.
    fn all(&self) -> impl Iterator<Item = &Field> {
        let fields = self.form.fields().map(|placed| placed.field);
        fields.filter(|field| field.kind.takes_answer())
    }

    /// The questions that belong to these answers. They are the ones on the page.
    fn questions(&self, answers: &Answers) -> impl Iterator<Item = &Field> {
        let states = self.form.states(answers);
        self.all()
            .filter(move |question| states.shows(&question.key, 0))
    }

    /// The answer that is saved for a question, and an empty text for none.
    fn saved(&self, key: &str) -> String {
        let answer = self.kept.values.get(key);
        answer.and_then(typed).unwrap_or_default()
    }

    /// What stands on the page for somebody who opens the form.
    fn draft(&self) -> Draft {
        let saved = |question: &Field| (question.key.clone(), self.saved(&question.key));
        let saved: BTreeMap<_, _> = self.all().map(saved).collect();
        Draft {
            answers: saved.clone(),
            was: saved,
            ..Draft::default()
        }
    }

    /// What stands there when the page comes back: what they have changed on it, and everything else as it is saved now.
    fn anew(&self, page: &Draft) -> Draft {
        let mut draft = Draft {
            step: page.step,
            ..self.draft()
        };
        for (key, answer) in &mut draft.answers {
            if let Some(typed) = page.typed_here(key) {
                answer.clone_from(typed);
            }
        }
        draft
    }

    /// The form as somebody has it before them, whatever was saved since their page was drawn.
    fn seen_on(mut self, page: &Draft) -> Self {
        let mut answers = self.kept.values.clone();
        for question in self.all() {
            if let Some(was) = page.was.get(&question.key) {
                put(&mut answers, question, was);
            }
        }
        self.kept.values = answers;
        self
    }

    /// All that is to be saved: what there is, with what somebody has changed on this page in its place. What they have left
    /// alone stays as it is saved now, wherever that was. A question that is not on the page any more keeps its answer,
    /// because the next one may bring it back.
    fn with(&self, page: &Draft) -> Answers {
        let mut answers = self.kept.values.clone();
        for question in self.all() {
            if let Some(typed) = page.typed_here(&question.key) {
                put(&mut answers, question, typed);
            }
        }
        answers
    }

    /// What somebody has typed at a question here, unless that is saved.
    fn unsaved<'a>(&self, question: &Field, draft: &'a Draft) -> Option<&'a String> {
        let kept = self.kept.values.get(&question.key);
        let typed = draft.typed_here(&question.key)?;
        let is_saved =
            answer_in(&question.kind, typed).as_ref() == kept.filter(|kept| !is_blank(kept));
        (!is_saved).then_some(typed)
    }

    /// The questions that somebody has answered here, and for which something else was saved since the page was drawn. It
    /// would be written over now. Only what is on the page is among them, because a question that has gone from it has no
    /// place to say so.
    fn changed(&self, draft: &Draft) -> Vec<String> {
        let answers = self.with(draft);
        let changed = self.questions(&answers).filter(|question| {
            let is_older = self.saved(&question.key) != draft.was(&question.key);
            is_older && self.unsaved(question, draft).is_some()
        });
        changed.map(|question| question.key.clone()).collect()
    }

    /// What there is to say about the answers on the page, and what stands above it, or `""` for what stands there
    /// everywhere. What was saved in the meantime comes before what is wrong, because that can depend on which answer
    /// counts.
    fn look_over(&self, t: Language, draft: &Draft, step: Step) -> (Mistakes, &'static str) {
        let answers = self.with(draft);
        let mut mistakes = Mistakes::default();
        let mut heading = "";
        for question in self.questions(&answers) {
            if draft.told.contains(&question.key) && self.unsaved(question, draft).is_some() {
                let saved = in_words(t, question, &self.saved(&question.key));
                let saved = say!(t, "portal.forms.changed.answer", answer = saved);
                mistakes.at(name_of(&question.key), saved);
                heading = say!(t, "portal.forms.changed.title");
            }
        }
        if mistakes.is_empty() {
            mistakes = self.mistakes(t, &answers, step);
        }
        for question in self.questions(&answers) {
            let is_unseen = draft.unseen.contains(&question.key);
            if is_unseen && draft.typed_here(&question.key).is_none() {
                mistakes.at(name_of(&question.key), say!(t, "portal.forms.unseen.look"));
                if heading.is_empty() {
                    heading = say!(t, "portal.forms.unseen.title");
                }
            }
        }
        (mistakes, heading)
    }

    /// What is wrong with these answers. That one is missing only counts for a form that is to be sent.
    fn mistakes(&self, t: Language, answers: &Answers, step: Step) -> Mistakes {
        let mut mistakes = Mistakes::default();
        for error in self.form.check(answers).err().into_iter().flatten() {
            let Some(question) = self.form.field(&error.field_key) else {
                continue;
            };
            let question = question.field;
            let mistake = match (&error.fault, &question.kind) {
                (Fault::RequiredMissing, _) if step == Step::Send => {
                    say!(t, "portal.forms.mistake.missing").to_owned()
                }
                (
                    Fault::SchemaViolation { .. },
                    Kind::ShortText {
                        max_length: Some(most),
                        ..
                    }
                    | Kind::LongText {
                        max_length: Some(most),
                        ..
                    },
                ) => say!(t, "portal.forms.mistake.tooLong", count = t.number(*most)),
                (Fault::SchemaViolation { .. }, _) => {
                    say!(t, "portal.forms.mistake.notOffered").to_owned()
                }
                _ => continue,
            };
            mistakes.at(name_of(&question.key), mistake);
        }
        mistakes
    }
}

/// The form that a definition describes, unless it is one that nobody could fill in.
fn compiled(asked: DefinitionAnswer) -> Option<engine::Form> {
    let fields = asked.definition.get("fields").map(Vec::deserialize);
    let definition = Definition {
        key: asked.key,
        version: asked.version,
        title: asked.title,
        description: asked.description,
        bind_to: Binding::Portal,
        fields: fields.transpose().ok()?.unwrap_or_default(),
    };
    engine::Form::compile(definition).ok()
}

/// What the answer to a question is called in the form.
fn name_of(key: &str) -> String {
    format!("answers.{key}")
}

/// An answer that is kept, as the browser sends it.
fn typed(answer: &Value) -> Option<String> {
    match answer {
        Value::String(text) => Some(text.clone()),
        Value::Bool(yes) => Some(yes.to_string()),
        _ => None,
    }
}

/// What is kept of an answer, and nothing when it says nothing.
fn answer_in(kind: &Kind, typed: &str) -> Option<Value> {
    match (kind, typed) {
        (_, typed) if typed.trim().is_empty() => None,
        (Kind::Boolean, "true") => Some(true.into()),
        (Kind::Boolean, "false") => Some(false.into()),
        (_, typed) => Some(typed.into()),
    }
}

/// Puts an answer to a question among the others, or takes it away when it says nothing.
fn put(answers: &mut Answers, question: &Field, typed: &str) {
    match answer_in(&question.kind, typed) {
        Some(answer) => answers.insert(question.key.clone(), answer),
        None => answers.remove(&question.key),
    };
}

/// An answer as somebody reads it. What the practice keeps for a choice can be a code.
fn in_words(t: Language, question: &Field, typed: &str) -> String {
    let words = match &question.kind {
        _ if typed.trim().is_empty() => Some(say!(t, "portal.forms.noAnswer")),
        Kind::Boolean => choices_of_yes_or_no(t)
            .into_iter()
            .find(|(value, _)| *value == typed)
            .map(|(_, words)| words),
        Kind::SingleSelect { options } => {
            let choice = options.iter().find(|choice| choice.value == typed);
            choice.map(|choice| choice.label.as_str())
        }
        _ => None,
    };
    words.unwrap_or(typed).to_owned()
}

fn choices_of_yes_or_no(t: Language) -> [(&'static str, &'static str); 2] {
    [
        ("true", say!(t, "portal.forms.yes")),
        ("false", say!(t, "portal.forms.no")),
    ]
}

pub(crate) async fn show(Id(id): Id, visit: Visit) -> Answer {
    let t = visit.t;
    if is_sent(&visit, id).await? {
        return Ok(page(t, sent(t)));
    }
    let sheet = Sheet::read(&visit, id).await?;
    let draft = sheet.draft();
    let form = Form::new(&draft).named(FORM);
    Ok(answering(t, questionnaire(t, &sheet, &form, "")))
}

/// A page on which somebody answers a form. Its name in the browser is not that of the list, so that whoever does not see
/// the page hears that they have come to another one. Nor is it that of the form: that can say what somebody has, and it
/// stays behind in the history of a computer that others use too.
fn answering(t: Language, body: Html) -> Page {
    Page {
        tab: say!(t, "portal.forms.continue").into(),
        ..page(t, body)
    }
}

/// A form that somebody has open, and whether the practice has got it in the meantime.
async fn opened(visit: &Visit, id: Uuid) -> Answer<(bool, Sheet)> {
    Ok((is_sent(visit, id).await?, Sheet::read(visit, id).await?))
}

/// Looks over what is there while somebody answers: how many questions are left, and which of them belong to these
/// answers. Nothing is saved, and nothing changes under their eyes: what was saved somewhere else, or that the form was sent
/// there, is said when they press a button. What the page has said when they pressed the last one, it goes on saying.
pub(crate) async fn check(Id(id): Id, change: Change<Draft>) -> Answer<Reply> {
    let t = change.t;
    let (_, sheet) = opened(&change, id).await?;
    let sheet = sheet.seen_on(&change.values);
    let draft = Draft {
        told: change.values.told.clone(),
        unseen: change.values.unseen.clone(),
        ..sheet.anew(&change.values)
    };
    let (mistakes, heading) = sheet.look_over(t, &draft, Step::Send);
    let mut form = change.form_so_far(&mistakes).named(FORM);
    form.values = &draft;
    change.ask(answering(t, questionnaire(t, &sheet, &form, heading)))
}

pub(crate) async fn answer(Id(id): Id, change: Change<Draft>) -> Answer<Reply> {
    let t = change.t;
    let (is_sent, mut sheet) = match opened(&change, id).await {
        Ok(opened) => opened,
        // Only somebody who may not see the form any more loses what they have typed.
        Err(failure)
            if matches!(
                failure.kind,
                FailureKind::SignedOut | FailureKind::Forbidden | FailureKind::NotFound
            ) =>
        {
            return Err(failure);
        }
        Err(_) => {
            let none = Mistakes::default();
            let form = change.form(&none).named(FORM);
            return change.again(&none, answering(t, held(t, id, &form)));
        }
    };
    if is_sent {
        return too_late(&change, &sheet);
    }
    // Whoever reads what was saved in the meantime decides with the next press, so the page is drawn from that.
    let mut draft = Draft {
        told: sheet.changed(&change.values),
        ..sheet.anew(&change.values)
    };
    let answers = sheet.with(&draft);
    if draft.step == Step::Send {
        // Nobody can go on with a form that was sent, so nobody sends a question that they have not seen, or an answer to one
        // that was saved somewhere else.
        let questions = sheet.questions(&answers).map(|question| &question.key);
        let unseen = questions.filter(|key| {
            let is_as_seen = change.values.was.get(*key) == Some(&sheet.saved(key));
            !is_as_seen && change.values.typed_here(key).is_none()
        });
        draft.unseen = unseen.cloned().collect();
    }
    let (mut mistakes, heading) = sheet.look_over(t, &draft, draft.step);
    if mistakes.is_empty() {
        match keep(&change, &mut sheet, answers).await {
            Ok(()) => return change.done(address(id), said(t, draft.step)),
            Err(refused) => mistakes = refused,
        }
        let no = mistakes.failure().filter(|failure| failure.kind.is_a_no());
        if let Some(no) = no.cloned() {
            // Two presses, or two windows: the other one has sent it since this one has looked.
            if let Ok((true, sheet)) = opened(&change, id).await {
                return too_late(&change, &sheet);
            }
            mistakes = in_our_words(t, no, draft.step);
        }
        draft = sheet.anew(&draft);
    }
    let form = Form::sent(&draft, &mistakes).named(FORM);
    change.again(
        &mistakes,
        answering(t, questionnaire(t, &sheet, &form, heading)),
    )
}

/// Saves the answers, and hands the form in if that is what somebody has pressed. The sheet has what the API has said last,
/// so that answers which were saved are not taken for those of somebody else when only the rest did not work.
async fn keep(change: &Change<Draft>, sheet: &mut Sheet, answers: Answers) -> Result<(), Mistakes> {
    let id = sheet.kept.id;
    let answers = SubmissionChange {
        values: Some(answers),
        ..SubmissionChange::default()
    };
    sheet.kept = change.patch(&submission(id), &answers).await?;
    if change.values.step == Step::Send {
        // It would say that the staff has filled it in otherwise.
        let by_the_patient = Completion {
            completed_by_type: Some(FormCompletedByType::Patient),
            ..Completion::default()
        };
        sheet.kept = change
            .post(&complete_submission(id), &by_the_patient)
            .await?;
    }
    Ok(())
}

/// What the API has refused, in words for a patient, because its own are for the staff. It is certain then that it did not
/// work.
fn in_our_words(t: Language, mut no: Failure, step: Step) -> Mistakes {
    let detail = match step {
        Step::Save => say!(t, "portal.forms.saveFailed"),
        Step::Send => say!(t, "portal.forms.submitFailed"),
    };
    no.kind = FailureKind::Refused;
    detail.clone_into(&mut no.detail);
    no.into()
}

fn said(t: Language, step: Step) -> Message {
    let words = match step {
        Step::Save => say!(t, "portal.forms.saved"),
        Step::Send => say!(t, "portal.forms.sent.title"),
    };
    Message::done("", words)
}

/// The practice has the form already: it was sent from somewhere else, or only the answer to sending it got lost. That is
/// what somebody wanted, unless they have typed something that did not go along. They get that back, so that nobody believes
/// it was read.
fn too_late(change: &Change<Draft>, sheet: &Sheet) -> Answer<Reply> {
    let t = change.t;
    let lost = |question| Some((question, sheet.unsaved(question, &change.values)?));
    let lost: Vec<_> = sheet.all().filter_map(lost).collect();
    if lost.is_empty() {
        return change.done(address(sheet.kept.id), said(t, Step::Send));
    }
    let body = html! {
        (Card {
            overline: say!(t, "portal.forms.sent.overline"),
            title: say!(t, "portal.forms.late.title"),
            body: html! {
                p class="or-body" role="alert" { (say!(t, "portal.forms.late.body")) }
                @for (question, typed) in lost {
                    div class="portal-question" {
                        p class="portal-question__legend" { (question.label) }
                        p class="or-body" { (in_words(t, question, typed)) }
                    }
                }
                div class="portal-actions" {
                    (Button {
                        label: say!(t, "portal.healthRecord.results.explainer.action"),
                        icon: Some(Icon::MessageSquare),
                        press: Press::Open(MESSAGES),
                        ..Button::default()
                    })
                    (back(t, ButtonVariant::Secondary, None))
                }
            },
            ..Card::default()
        })
    };
    change.again(&Mistakes::default(), page(t, body))
}

fn sent(t: Language) -> Html {
    html! {
        (Card {
            overline: say!(t, "portal.forms.sent.overline"),
            title: say!(t, "portal.forms.sent.title"),
            body: html! {
                p class="or-body" { (say!(t, "portal.forms.sent.body")) }
                div class="portal-actions" {
                    (back(t, ButtonVariant::Secondary, Some(Icon::ArrowLeft)))
                }
            },
            ..Card::default()
        })
    }
}

/// What stands there when not even the questions came. Nobody has the answers yet, so the page has them and can send them
/// once more. It cannot show them, because what a choice is called comes with the question, and it says that.
fn held(t: Language, id: Uuid, form: &Form<Draft>) -> Html {
    let fields = html! {
        @for (key, answer) in &form.values.answers {
            (form.field(&name_of(key), answer).hidden())
        }
        @for (key, was) in &form.values.was { (form.field(&format!("was.{key}"), was).hidden()) }
        div class="portal-actions" { (save_and_send(t)) }
    };
    html! {
        (Card {
            title: say!(t, "portal.forms.async.error"),
            body: html! {
                p class="or-body" role="alert" { (say!(t, "portal.forms.held")) }
                (PostForm {
                    class: "portal-questionnaire",
                    kept: true,
                    ..PostForm::new(t, form, &address(id), fields)
                })
            },
            ..Card::default()
        })
    }
}

/// The form with its questions. `heading` stands above what is wrong with it, or `""` for what stands there everywhere.
fn questionnaire(t: Language, sheet: &Sheet, form: &Form<Draft>, heading: &str) -> Html {
    let draft = form.values;
    let answers = sheet.with(draft);
    let states = sheet.form.states(&answers);
    let fields = sheet.form.fields().map(|placed| placed.field);
    let fields = fields.filter(|field| states.shows(&field.key, 0));
    let questions: Vec<_> = sheet.questions(&answers).collect();
    let is_answered = |field: &&&Field| {
        let answer = answers.get(&field.key);
        answer.is_some_and(|answer| !is_blank(answer))
    };
    let done = questions.iter().filter(is_answered).count();
    let action = address(sheet.kept.id);
    let body = html! {
        (progress(t, done, questions.len()))
        @for field in fields { (ask(t, form, field, states.requires(&field.key, 0))) }
        @for question in sheet.all() { (kept_for(form, &question.key, states.shows(&question.key, 0))) }
        @for key in &draft.told { input type="hidden" name="told" value=(key); }
        @for key in &draft.unseen { input type="hidden" name="unseen" value=(key); }
        div class="portal-actions" {
            (save_and_send(t))
            (back(t, ButtonVariant::Ghost, None))
        }
    };
    let definition = sheet.form.definition();
    html! {
        (Card {
            overline: say!(t, "portal.forms.inProgress.overline"),
            title: &definition.title,
            body: html! {
                @if let Some(purpose) = &definition.description { p class="or-body" { (purpose) } }
                (PostForm {
                    class: "portal-questionnaire",
                    heading,
                    live: &format!("{action}/check"),
                    kept: true,
                    ..PostForm::new(t, form, &action, body)
                })
            },
            ..Card::default()
        })
    }
}

/// What was saved for a question when the page was drawn. What somebody has typed at one that has gone since waits here for
/// the case that it comes back.
fn kept_for(form: &Form<Draft>, key: &str, is_shown: bool) -> Html {
    let waiting = form.values.typed_here(key).filter(|_| !is_shown);
    let was = form.values.was.get(key);
    html! {
        @if let Some(typed) = waiting { (form.field(&name_of(key), typed).hidden()) }
        @if let Some(was) = was.filter(|_| is_shown || waiting.is_some()) {
            (form.field(&format!("was.{key}"), was).hidden())
        }
    }
}

/// How far somebody is. The words say it, and the bar only repeats them.
fn progress(t: Language, done: usize, all: usize) -> Html {
    let label = say!(
        t,
        "portal.progress",
        done = t.number(done),
        total = t.number(all)
    );
    html! {
        div class="portal-progress" {
            p class="or-small portal-progress__label" { (label) }
            progress class="portal-progress__track" aria-label=(label) aria-valuetext=(label)
                max=(all) value=(done) {}
        }
    }
}

/// A question with its control, or what stands between the questions. The API says of a form with anything else in it that
/// nobody can go on with it here.
fn ask(t: Language, form: &Form<Draft>, asked: &Field, is_needed: bool) -> Html {
    static NOTHING: String = String::new();
    let typed = form.values.answers.get(&asked.key).unwrap_or(&NOTHING);
    let field = form.field(&name_of(&asked.key), typed);
    let help = [
        asked.help_text.as_deref(),
        is_needed.then(|| say!(t, "portal.forms.required")),
    ];
    let help_id = format!("{}-help", field.id);
    let mistake_id = format!("{}-message", field.id);
    let has_help = help.iter().any(Option::is_some);
    let described_by = match (has_help, field.mistake) {
        (true, Some(_)) => Some(format!("{help_id} {mistake_id}")),
        (true, None) => Some(help_id.clone()),
        (false, mistake) => mistake.map(|_| mistake_id.clone()),
    };
    let is_wrong = field.mistake.map(|_| "true");
    let help = html! {
        @if has_help {
            div class="portal-question__help" id=(help_id) {
                @for help in help.into_iter().flatten() { p { (help) } }
            }
        }
    };
    let mistake = html! {
        @if let Some(mistake) = field.mistake {
            p class="or-group__mistake" id=(mistake_id) { (mistake) }
        }
    };
    let one_of = |choices: Vec<(&str, &str)>| {
        field.draw(&asked.label);
        html! {
            fieldset class="portal-question__fieldset" id=(field.id) aria-describedby=[&described_by]
                aria-invalid=[is_wrong] tabindex=[is_wrong.map(|_| "-1")] {
                legend class="portal-question__legend" { (asked.label) }
                (help)
                @for (value, words) in choices { (field.radio(words, value)) }
                (mistake)
            }
        }
    };
    let in_words = |control: Html| {
        field.draw(&asked.label);
        html! {
            label class="portal-field-label" for=(field.id) { (asked.label) }
            (help)
            (control)
            (mistake)
        }
    };
    let question = match &asked.kind {
        Kind::SectionHeader { .. } => return html! { h3 class="or-h3" { (asked.label) } },
        Kind::StaticText { text } => return html! { p class="or-body" { (text) } },
        Kind::Boolean => one_of(choices_of_yes_or_no(t).to_vec()),
        Kind::SingleSelect { options } => {
            let options = options.iter();
            one_of(options.map(|one| (&*one.value, &*one.label)).collect())
        }
        Kind::ShortText {
            max_length,
            placeholder,
        } => in_words(html! {
            input class="portal-textarea portal-textarea--line" id=(field.id) name=(field.name) type="text"
                value=(typed) maxlength=[max_length] placeholder=[placeholder]
                aria-describedby=[&described_by] aria-invalid=[is_wrong] required[is_needed];
        }),
        Kind::LongText { max_length, rows } => in_words(html! {
            textarea class="portal-textarea" id=(field.id) name=(field.name) rows=[rows]
                maxlength=[max_length] aria-describedby=[&described_by] aria-invalid=[is_wrong]
                required[is_needed] {
                // A browser throws away a line break that comes first, so this one goes.
                "\n" (typed)
            }
        }),
        _ => return Html::default(),
    };
    html! { div class="portal-question" { (question) } }
}

/// Both have an id, by which the program in the browser finds them again after they were pressed. So the focus stays where it
/// was.
fn save_and_send(t: Language) -> Html {
    let step = |value| Press::SubmitAs {
        name: "step",
        value,
    };
    html! {
        (Button {
            id: "answers-save",
            label: say!(t, "portal.forms.save"),
            icon: Some(Icon::Clock),
            variant: ButtonVariant::Secondary,
            press: step("save"),
            ..Button::default()
        })
        (Button {
            id: "answers-send",
            label: say!(t, "portal.forms.submit"),
            icon: Some(Icon::Send),
            press: step("send"),
            ..Button::default()
        })
    }
}

fn back(t: Language, variant: ButtonVariant, icon: Option<Icon>) -> Html {
    html! {
        (Button {
            label: say!(t, "portal.forms.back"),
            icon,
            variant,
            press: Press::Open(forms::FORMS),
            ..Button::default()
        })
    }
}
