//! The results: what waits to be looked at, the report that is open, and signing one or several off.

use std::collections::BTreeMap;

use maud::{Html, html};
use openrunic_api_inbox::path::complete_task;
use openrunic_api_inbox::tasks::{Completion, TaskAnswer};
use openrunic_api_orders::path;
use openrunic_api_orders::results::{LONGEST_WITH_A_NOTE, ReportAnswer, Review, Seen};
use openrunic_app_core::{
    Answer, Asked, Change, Command, Failure, FailureKind, Form, Message, Mistakes, Page, PostForm,
    Reply, Tone, Visit, address, field, name,
};
use openrunic_i18n::{Language, counted, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Button, ButtonVariant, Card, CardTone, Control, Icon, Modal, ModalWidth, Press, Textarea,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::inbox::what;
use crate::people::Patients;
use crate::queue::{self, Queue, is_for_a_batch, report_of};
use crate::reading::{self, Reading};

/// The address of the results.
pub(crate) const RESULTS: &str = "/results";

/// The id of the form that signs something off, and the beginning of the ids in it.
const SIGNATURE: &str = "signature";

/// The id of the form that says that a report was looked at again.
const SEEN: &str = "looked-at";

/// The id of the form that says whose results are shown.
const WHOSE: &str = "whose";

/// As long as a note can be. The API has room for one below the longest text that a new report can have.
const LONGEST_NOTE: usize = 5000;

/// Whose results are shown.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Assignment {
    /// Those that wait for whoever is asking.
    #[default]
    Mine,
    /// Those that wait for a team of theirs, whoever of it takes them.
    Team,
    /// All of the practice.
    Everyone,
}

/// What somebody is asked before anything is signed.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Ask {
    /// Whether the open report is to be signed.
    Sign,
    /// What there is to say about it.
    Note,
    /// Whether everything that is in range is to be signed.
    Batch,
    /// Nothing: the open report is signed, and whoever was asked to look at it has done so.
    Seen,
}

/// What the address says.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    assignment: Assignment,
    /// The report that is open. Without one it is the first of the queue.
    report: Option<Uuid>,
    ask: Option<Ask>,
}

impl Shown {
    pub(crate) fn address(self) -> String {
        address(RESULTS, &self)
    }

    /// The queue of the whole practice.
    pub(crate) fn of_everyone() -> Self {
        Self {
            assignment: Assignment::Everyone,
            ..Self::default()
        }
    }

    /// Whether it is the queue of the whole practice. The others hold only what a task asks somebody to look at.
    pub(crate) fn is_of_everyone(self) -> bool {
        self.assignment == Assignment::Everyone
    }

    /// The same queue with this report beside it.
    pub(crate) fn open(self, report: Uuid) -> Self {
        Self {
            report: Some(report),
            ask: None,
            ..self
        }
    }

    /// The same, with a question about it.
    pub(crate) fn asking(self, report: Uuid, ask: Ask) -> Self {
        Self {
            ask: Some(ask),
            ..self.open(report)
        }
    }

    /// Without the question.
    fn closed(self) -> Self {
        Self { ask: None, ..self }
    }
}

/// What is sent to sign something off.
#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Signature {
    /// The reports of a batch, as they stood in the question.
    reports: Vec<Uuid>,
    /// When each of them was changed last, as far as whoever signs has seen it.
    states: Vec<Instant>,
    /// The same of the open report.
    seen: Option<Instant>,
    /// The tasks on the page that ask whoever is signed in to look at it.
    tasks: Vec<Uuid>,
    /// What there is to say about it.
    note: String,
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    page(&visit, shown, None).await
}

pub(crate) async fn sign(Asked(shown): Asked<Shown>, change: Change<Signature>) -> Answer<Reply> {
    match (shown.ask, shown.report) {
        (Some(Ask::Batch), _) => sign_batch(shown, &change).await,
        (Some(Ask::Seen), Some(report)) => end_tasks(shown, report, change).await,
        (_, Some(report)) => sign_one(shown, report, change).await,
        (_, None) => {
            let subject = say!(change.t, "results.list.subject");
            Err(Failure::new(FailureKind::NotFound).about(subject))
        }
    }
}

/// Signs the open report, if it is still the one that was read.
async fn sign_one(shown: Shown, id: Uuid, change: Change<Signature>) -> Answer<Reply> {
    let t = change.t;
    let report: ReportAnswer = match change.get(&path::result(id)).await {
        Ok(report) => report,
        Err(failure) => return again(shown, &change, &failure.into()).await,
    };
    if report.reviewed_at.is_some() {
        return already_signed(shown, &change, &report).await;
    }
    if change.values.seen != Some(report.updated_at) {
        return has_changed(shown, change, &report).await;
    }
    let typed = change.values.note.trim();
    let review = Review {
        note: note(&report, typed),
    };
    // A text that was corrected can be longer than that of a new report, and leaves less room.
    let length = typed.chars().count();
    let whole = review.note.as_deref().unwrap_or_default().chars().count();
    let room = (LONGEST_WITH_A_NOTE + length).saturating_sub(whole);
    let room = room.min(LONGEST_NOTE);
    if length > room {
        let mut mistakes = Mistakes::default();
        let room = t.number(room as u64);
        let text = say!(t, "results.note.tooLong", count = room);
        mistakes.at(name!(change.values.note), text);
        return again(shown, &change, &mistakes).await;
    }
    match change.post(&signature_under(&report), &review).await {
        Ok(signed) => {
            let signed: ReportAnswer = signed;
            let title = say!(t, "results.signed.title", panel = signed.display);
            let has_note = review.note.is_some() && signed.narrative == review.note;
            let text = if has_note {
                say!(t, "results.signed.messageWithNote")
            } else {
                say!(t, "results.signed.message")
            };
            change.done(shown.closed().address(), Message::done(title, text))
        }
        Err(mistakes) => match change.get::<ReportAnswer>(&path::result(id)).await {
            // Somebody was faster, or this signature has arrived and only the answer was lost.
            Ok(report) if report.reviewed_at.is_some() => {
                already_signed(shown, &change, &report).await
            }
            // The laboratory was faster.
            Ok(report) if change.values.seen != Some(report.updated_at) => {
                has_changed(shown, change, &report).await
            }
            _ => again(shown, &change, &mistakes).await,
        },
    }
}

/// Ends the tasks that ask whoever is signed in to look at a report that is signed already, such as one that the
/// laboratory has corrected since. A signature would end them, and there is only one.
///
/// Only those that were on the page. One that has come since asks for something that nobody has seen yet.
async fn end_tasks(shown: Shown, id: Uuid, change: Change<Signature>) -> Answer<Reply> {
    let t = change.t;
    let report: ReportAnswer = match change.get(&path::result(id)).await {
        Ok(report) => report,
        Err(failure) => return again(shown, &change, &failure.into()).await,
    };
    if report.reviewed_at.is_none() {
        return Err(Failure::new(FailureKind::Refused).about(say!(t, "results.list.subject")));
    }
    if change.values.seen != Some(report.updated_at) {
        return has_changed(shown, change, &report).await;
    }
    let (tasks, _) = queue::tasks(&change, shown.assignment).await?;
    let done = Completion {
        outcome: Some(say!(Language::En, "results.seen.outcome").to_owned()),
    };
    let was_there = |task: &&TaskAnswer| change.values.tasks.contains(&task.id);
    let about = tasks.iter().filter(|task| report_of(task) == Some(id));
    for task in about.filter(was_there) {
        let step = complete_task(task.id);
        if let Err(mistakes) = change.post::<TaskAnswer>(&step, &done).await {
            return again(shown, &change, &mistakes).await;
        }
    }
    let message = Message::done(say!(t, "inbox.stream.done.tasks"), report.display);
    change.done(shown.closed().address(), message)
}

/// What these tasks about a report that is signed already ask for, and the button that ends them. A task can ask for
/// more than another look, such as a call to the patient, and nobody ends one that they have not seen.
pub(crate) fn look_done(
    t: Language,
    report: &ReportAnswer,
    tasks: &[&TaskAnswer],
    shown: Shown,
) -> Html {
    let seen = Signature {
        seen: Some(report.updated_at),
        tasks: tasks.iter().map(|task| task.id).collect(),
        ..Signature::default()
    };
    let form = Form::new(&seen).named(SEEN);
    let about: Vec<String> = tasks
        .iter()
        .map(|task| format!("what-{}", task.id))
        .collect();
    let button = html! {
        (field!(form.seen).hidden())
        (field!(form.tasks).hidden())
        @for task in tasks { p { (what(task)) } }
        (Button {
            label: say!(t, "inbox.stream.action.tasks"),
            variant: ButtonVariant::Secondary,
            icon: Some(Icon::Check),
            described_by: &about.join(" "),
            ..Button::default()
        })
    };
    let address = shown.asking(report.id, Ask::Seen).address();
    html! { (PostForm::new(t, &form, &address, button)) }
}

/// Where the signature under a report is sent. The API refuses it when the report is not any more what was read here.
fn signature_under(report: &ReportAnswer) -> String {
    let seen = Seen {
        unchanged_since: Some(report.updated_at),
    };
    address(&path::review_result(report.id), &seen)
}

/// What is recorded as the note.
///
/// The API keeps the note where the report has its text, and in its place. What the laboratory wrote is part of the
/// record, so it is sent back with the note below it. The note says that it is one: whoever reads the chart later would
/// take it for the words of the laboratory.
fn note(report: &ReportAnswer, typed: &str) -> Option<String> {
    if typed.is_empty() {
        return None;
    }
    let wrote = report.narrative.as_deref();
    let before = wrote.map(|text| format!("{text}\n\n")).unwrap_or_default();
    let label = say!(Language::En, "results.note.label");
    Some(format!("{before}{label}: {typed}"))
}

/// The report is not any more the one that was read. Whoever signs it now signs what is on the page then.
async fn has_changed(
    shown: Shown,
    mut change: Change<Signature>,
    report: &ReportAnswer,
) -> Answer<Reply> {
    let t = change.t;
    change.values.seen = Some(report.updated_at);
    let title = say!(t, "results.changed.title", panel = report.display);
    not_signed(shown, &change, title, say!(t, "results.changed.message")).await
}

/// Somebody has signed it already.
async fn already_signed(
    shown: Shown,
    change: &Change<Signature>,
    report: &ReportAnswer,
) -> Answer<Reply> {
    let t = change.t;
    let title = say!(t, "results.signConflict.title", panel = report.display);
    not_signed(
        shown,
        change,
        title,
        say!(t, "results.signConflict.message"),
    )
    .await
}

/// Nothing was signed, because the report is not any more what it was. The queue is read again. A note that somebody
/// typed stays on the page, because it is nowhere else.
async fn not_signed(
    shown: Shown,
    change: &Change<Signature>,
    title: String,
    text: &str,
) -> Answer<Reply> {
    if change.values.note.trim().is_empty() {
        let message = Message {
            tone: Tone::Danger,
            ..Message::done(title, text)
        };
        return change.done(shown.closed().address(), message);
    }
    let mut mistakes = Mistakes::default();
    mistakes.at(name!(change.values.note), format!("{title}. {text}"));
    again(shown, change, &mistakes).await
}

async fn again(shown: Shown, change: &Change<Signature>, mistakes: &Mistakes) -> Answer<Reply> {
    let form = change.form(mistakes).named(SIGNATURE);
    change.again(mistakes, page(change, shown, Some(&form)).await?)
}

/// Signs what was in the question and is still the same, each report by itself. One that is refused does not keep the
/// others back, and is counted.
async fn sign_batch(shown: Shown, change: &Change<Signature>) -> Answer<Reply> {
    let t = change.t;
    let asked = &change.values.reports;
    let seen: BTreeMap<_, _> = asked.iter().zip(&change.values.states).collect();
    let is_the_same = |report: &ReportAnswer| seen.get(&report.id) == Some(&&report.updated_at);
    // Those that do not come are counted below with those that are refused.
    let mut reports = queue::reports(change, asked).await.unwrap_or_default();
    reports.retain(|report| is_for_a_batch(report) && is_the_same(report));
    let mut signed = 0;
    for report in &reports {
        let step = signature_under(report);
        let answer = change.post::<ReportAnswer>(&step, &Review::default()).await;
        signed += u64::from(answer.is_ok());
    }
    let title = counted!(
        t,
        "results.bulk.signedOne",
        "results.bulk.signedOther",
        signed
    );
    let unsigned = (asked.len() as u64).saturating_sub(signed);
    let message = if unsigned == 0 {
        Message::done(title, say!(t, "results.bulk.message"))
    } else {
        let text = counted!(
            t,
            "results.bulk.unsignedOne",
            "results.bulk.unsignedOther",
            unsigned
        );
        Message {
            tone: Tone::Danger,
            ..Message::done(title, text)
        }
    };
    change.done(shown.closed().address(), message)
}

/// The page. `sent` is what somebody has sent and what could not be done with it.
async fn page(visit: &Visit, shown: Shown, sent: Option<&Form<'_, Signature>>) -> Answer {
    let t = visit.t;
    let queue = queue::read(visit, shown.assignment).await;
    let first = queue.as_ref().ok().and_then(|queue| queue.rows.first());
    let open = shown.report.or(first.map(|report| report.id));
    let reading = match open {
        Some(id) => Some(reading::read(visit, id).await),
        None => None,
    };
    let rows = queue.iter().flat_map(|queue| &queue.rows);
    let read = reading.iter().flatten().map(|reading| &reading.report);
    let patients = rows.chain(read).map(|report| report.patient_id);
    let patients = Patients::of(visit, patients).await;

    let subject = say!(t, "results.list.subject");
    let (queue, list) = match queue {
        Ok(queue) => {
            let list = queue::draw(visit, &queue, &patients, shown.closed(), open);
            (Some(queue), list)
        }
        Err(failure) => {
            let failed = Err::<(), _>(failure);
            (None, visit.part(subject, failed, |()| Html::default())?)
        }
    };
    let (reading, pane) = match reading {
        Some(Ok(reading)) => {
            let tasks = queue
                .iter()
                .flat_map(|queue| queue.about(reading.report.id));
            let tasks: Vec<&TaskAnswer> = tasks.collect();
            let pane = reading::draw(visit, &reading, &patients, shown.closed(), &tasks);
            (Some(reading), pane)
        }
        Some(Err(failure)) => {
            let subject = say!(t, "results.reading.subject");
            let failed = Err::<(), _>(failure);
            (None, visit.part(subject, failed, |()| Html::default())?)
        }
        None => (None, Html::default()),
    };
    let batch: Vec<&ReportAnswer> = queue.iter().flat_map(Queue::batch).collect();
    let fresh = Signature {
        reports: batch.iter().map(|report| report.id).collect(),
        states: batch.iter().map(|report| report.updated_at).collect(),
        seen: reading.as_ref().map(|reading| reading.report.updated_at),
        ..Signature::default()
    };
    let fresh = Form::new(&fresh).named(SIGNATURE);
    let form = sent.unwrap_or(&fresh);
    let question = match shown.ask {
        Some(Ask::Batch) if !batch.is_empty() => batch_question(t, shown, form, &batch, &patients),
        // What somebody has typed comes back, also when the report does not.
        Some(ask @ (Ask::Sign | Ask::Note))
            if sent.is_some() || reading.as_ref().is_some_and(can_be_signed) =>
        {
            question(t, shown, form, ask, reading.as_ref(), &patients)
        }
        // Nothing was asked here, so why it was refused stands on the page itself.
        Some(Ask::Seen) => sent.map_or_else(Html::default, |form| form.summary(t)),
        _ => Html::default(),
    };

    // Without a report beside it, an empty queue or a failure has the whole width.
    let body = html! {
        @if open.is_some() {
            div class="or-results" { (list) (pane) }
        } @else {
            (list)
        }
        (question)
    };
    let can_be_signed = reading.as_ref().filter(|reading| can_be_signed(reading));
    Ok(Page {
        description: say!(t, "results.list.description").to_owned(),
        controls: Some(whose(t, shown)),
        actions: queue
            .as_ref()
            .map(|_| batch_button(t, shown, batch.len() as u64)),
        rail: queue.as_ref().map(|queue| rail(t, shown, queue)),
        commands: Some(commands(t, shown, can_be_signed, !batch.is_empty())),
        ..Page::new(say!(t, "results.list.title"), body)
    })
}

/// Whether the open report waits for a signature and all of it is on the page.
fn can_be_signed(reading: &Reading) -> bool {
    reading.report.reviewed_at.is_none() && reading.is_complete()
}

/// Whose results are shown, for the top bar.
fn whose(t: Language, shown: Shown) -> Html {
    let form = Form::new(&shown).named(WHOSE);
    let options = [
        (Assignment::Mine, say!(t, "results.list.assignment.mine")),
        (Assignment::Team, say!(t, "results.list.assignment.team")),
        (
            Assignment::Everyone,
            say!(t, "results.list.assignment.everyone"),
        ),
    ];
    html! {
        form id=(WHOSE) class="or-worklist__whose" method="get" action=(RESULTS) data-live {
            (field!(form.assignment).select(say!(t, "results.list.assignment"), options))
            (Button { label: say!(t, "common.show"), alone: true, ..Button::default() })
        }
    }
}

fn batch_button(t: Language, shown: Shown, count: u64) -> Html {
    let label = match count {
        0 => say!(t, "results.bulk.actionNone").to_owned(),
        count => counted!(
            t,
            "results.bulk.actionOne",
            "results.bulk.actionOther",
            count
        ),
    };
    let ask = Shown {
        ask: Some(Ask::Batch),
        ..shown
    };
    html! {
        (Button {
            label: &label,
            variant: ButtonVariant::Secondary,
            icon: Some(Icon::CheckCheck),
            press: Press::Open(&ask.address()),
            disabled: count == 0,
            ..Button::default()
        })
    }
}

fn rail(t: Language, shown: Shown, queue: &Queue) -> Html {
    let waiting = t.number(queue.waiting);
    html! {
        (Card {
            overline: say!(t, "results.queue.overline"),
            title: &say!(t, "results.queue.waiting", count = waiting),
            tone: CardTone::Cream,
            body: html! {
                @if !shown.is_of_everyone() {
                    p class="or-small" { strong { (say!(t, "results.queue.unasked")) } }
                }
                p class="or-small" { (say!(t, "results.queue.note")) }
                p class="or-small or-muted" { (say!(t, "results.queue.release")) }
            },
            ..Card::default()
        })
    }
}

/// The question before the open report is signed, with or without a note. There is no report when the API has not
/// answered. What was typed is still there then, and can be sent again.
fn question(
    t: Language,
    shown: Shown,
    form: &Form<'_, Signature>,
    ask: Ask,
    reading: Option<&Reading>,
    patients: &Patients,
) -> Html {
    let has_note = ask == Ask::Note;
    let description = reading.map(|reading| {
        let patient = patients.find(reading.report.patient_id);
        let nobody = || say!(t, "results.thisPatient").to_owned();
        let patient = patient.map_or_else(nobody, |patient| patient.name.full());
        let panel = &reading.report.display;
        if has_note {
            say!(
                t,
                "results.note.description",
                panel = panel,
                patient = patient
            )
        } else {
            say!(
                t,
                "results.sign.description",
                panel = panel,
                patient = patient
            )
        }
    });
    let back = shown.closed().address();
    let press = Press::Open(&back);
    let (title, cancel, confirm) = if has_note {
        (
            say!(t, "results.note.title"),
            say!(t, "results.note.cancel"),
            say!(t, "results.note.confirm"),
        )
    } else {
        (
            say!(t, "results.sign.title"),
            say!(t, "results.sign.cancel"),
            say!(t, "results.sign.confirm"),
        )
    };
    let body = html! {
        (form.summary(t))
        (field!(form.seen).hidden())
        @if has_note {
            (Textarea {
                placeholder: say!(t, "results.note.placeholder"),
                hint: say!(t, "results.note.hint"),
                rows: 4,
                autofocus: true,
                ..field!(form.note).textarea(say!(t, "results.note.label"))
            })
        }
    };
    let dialog = html! {
        (Modal {
            title,
            description: &description.unwrap_or_default(),
            width: if has_note { ModalWidth::Form } else { ModalWidth::Question },
            body: Some(body),
            close: Some(Control { label: say!(t, "common.close"), press }),
            footer: Some(html! {
                (Button {
                    label: cancel,
                    variant: ButtonVariant::Ghost,
                    press,
                    closes: true,
                    ..Button::default()
                })
                (Button {
                    label: confirm,
                    icon: Some(Icon::PenLine),
                    // Somebody has signed it by now, or its values have not come this time.
                    disabled: reading.is_some_and(|reading| !can_be_signed(reading)),
                    ..Button::default()
                })
            }),
            ..Modal::default()
        })
    };
    html! { (PostForm { kept: has_note, ..PostForm::new(t, form, &shown.address(), dialog) }) }
}

/// The question before several are signed, with what it is about. What stands here is sent, and nothing else is signed.
fn batch_question(
    t: Language,
    shown: Shown,
    form: &Form<'_, Signature>,
    batch: &[&ReportAnswer],
    patients: &Patients,
) -> Html {
    let back = shown.closed().address();
    let press = Press::Open(&back);
    let count = batch.len() as u64;
    let description = counted!(
        t,
        "results.bulk.descriptionOne",
        "results.bulk.descriptionOther",
        count
    );
    let confirm = counted!(
        t,
        "results.bulk.confirmOne",
        "results.bulk.confirmOther",
        count
    );
    let (reports, states) = (field!(form.reports), field!(form.states));
    let body = html! {
        (form.summary(t))
        ul class="or-plainlist or-small" {
            @for report in batch {
                // Many of them have the same name, so it says whose each is.
                @let patient = patients.find(report.patient_id);
                @let nobody = || say!(t, "inbox.list.unnamedPatient").to_owned();
                li {
                    strong { (patient.map_or_else(nobody, |patient| patient.name.listing())) } " "
                    (report.display)
                }
            }
        }
        @for report in batch {
            input type="hidden" name=(reports.name) value=(report.id);
            input type="hidden" name=(states.name) value=(report.updated_at);
        }
    };
    let dialog = html! {
        (Modal {
            title: say!(t, "results.bulk.title"),
            description: &description,
            body: Some(body),
            close: Some(Control { label: say!(t, "common.close"), press }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "results.sign.cancel"),
                    variant: ButtonVariant::Ghost,
                    press,
                    closes: true,
                    ..Button::default()
                })
                (Button { label: &confirm, icon: Some(Icon::CheckCheck), ..Button::default() })
            }),
            ..Modal::default()
        })
    };
    html! { (PostForm::new(t, form, &shown.address(), dialog)) }
}

/// What the palette can do here. Signing is only offered when the page offers it.
fn commands(t: Language, shown: Shown, open: Option<&Reading>, has_batch: bool) -> Html {
    let whose = |assignment| Shown {
        assignment,
        ..Shown::default()
    };
    let batch = Shown {
        ask: Some(Ask::Batch),
        ..shown
    };
    html! {
        @if let Some(reading) = open {
            (Command {
                words: say!(t, "results.command.signKeywords"),
                ..Command::new(
                    "sign",
                    Icon::PenLine,
                    say!(t, "results.command.sign"),
                    Press::Open(&shown.asking(reading.report.id, Ask::Sign).address()),
                )
            })
            (Command {
                words: say!(t, "results.command.signNoteKeywords"),
                ..Command::new(
                    "sign-with-note",
                    Icon::MessageSquare,
                    say!(t, "results.command.signNote"),
                    Press::Open(&shown.asking(reading.report.id, Ask::Note).address()),
                )
            })
        }
        @if has_batch {
            (Command {
                words: say!(t, "results.command.bulkSignKeywords"),
                ..Command::new(
                    "sign-batch",
                    Icon::CheckCheck,
                    say!(t, "results.command.bulkSign"),
                    Press::Open(&batch.address()),
                )
            })
        }
        (Command {
            words: say!(t, "results.command.mineKeywords"),
            ..Command::new(
                "mine",
                Icon::UserRound,
                say!(t, "results.command.mine"),
                Press::Open(&whose(Assignment::Mine).address()),
            )
        })
        (Command {
            words: say!(t, "results.command.teamKeywords"),
            ..Command::new(
                "team",
                Icon::Users,
                say!(t, "results.command.team"),
                Press::Open(&whose(Assignment::Team).address()),
            )
        })
    }
}

/// The address of a report, for whoever has a task about it.
pub(crate) fn opened(assignment: Assignment, report: Uuid) -> String {
    let shown = Shown {
        assignment,
        ..Shown::default()
    };
    shown.open(report).address()
}
