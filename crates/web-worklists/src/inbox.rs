//! The inbox: everything that waits for somebody, of every kind, in the order in which it was promised.

use maud::{Html, html};
use openrunic_api_clinical::notes::NoteAnswer;
use openrunic_api_clinical::path::cosign_note;
use openrunic_api_core::Flag;
use openrunic_api_inbox::messages::{MessageAnswer, NewMessage};
use openrunic_api_inbox::path;
use openrunic_api_inbox::tasks::{
    Completion, Seen, TaskAnswer, TaskChange, TaskDetails, TaskQuery, TaskSort,
};
use openrunic_app_core::{
    Answer, Asked, Change, Command, Failure, FailureKind, Form, Message, Mistakes, Page, PostForm,
    Reply, Tone, Visit, address, field, format, name,
};
use openrunic_database::tables::Table;
use openrunic_database::tables::clinical::ClinicalNote;
use openrunic_database::tables::inbox::{MessageThread, TaskAssigneeType, TaskStatus};
use openrunic_i18n::{Language, counted, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Button, ButtonVariant, Card, CardTone, Control, EmptyState, Icon, Modal, Press, Size, Symbol,
    Tag, Textarea,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::people::{self, Patients};
use crate::queue::report_of;
use crate::results::{self, Assignment};
use crate::stream::{Due, Stream};

/// The address of the inbox.
pub(crate) const INBOX: &str = "/inbox";

/// The appointments of today. They belong to another area.
const SCHEDULE: &str = "/schedule";

/// As many items as somebody looks through.
const ROWS: usize = 100;

/// The id of the form around the list, and the beginning of the ids in it.
const ITEMS: &str = "items";

/// The id of the form that gives an item back. Only its address says which team had the item.
const BACK: &str = "back";

/// The id of the form with the answer to a message.
const REPLY: &str = "answer";

/// The id of the form with the streams.
const STREAMS: &str = "streams";

/// The id of the form that says whose items are shown.
const WHOSE: &str = "whose";

/// Whose items are shown, when it is not all of them.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Assignee {
    /// Those that wait for whoever is asking.
    Mine,
    /// Those that wait for a team of theirs, whoever of it takes them.
    Team,
}

/// What the address says.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    /// The one stream that is shown. Without it all of them are.
    stream: Option<Stream>,
    assignment: Option<Assignee>,
    /// The item whose message somebody is answering.
    reply: Option<Uuid>,
    /// The item of which everything is done but closing it.
    halfway: Option<Uuid>,
    /// The item that somebody has just taken, and the team that can have it back.
    taken: Option<Uuid>,
    team: Option<String>,
}

impl Shown {
    fn address(&self) -> String {
        address(INBOX, self)
    }

    /// The same list, without what was said about one item of it.
    fn list(&self) -> Self {
        Self {
            stream: self.stream,
            assignment: self.assignment,
            ..Self::default()
        }
    }
}

/// What somebody does with an item. One of them is there: a button sends its own name and the item.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Act {
    /// It is done.
    finish: Option<Uuid>,
    /// They take it from the team.
    take: Option<Uuid>,
    /// They give it back.
    release: Option<Uuid>,
    /// They answer the message.
    reply: Option<Uuid>,
    /// What the answer says.
    body: String,
}

/// The next page after something was done: what it shows and what it says.
struct Done {
    shown: Shown,
    message: Message,
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    page(&visit, &shown, None).await
}

pub(crate) async fn act(Asked(shown): Asked<Shown>, change: Change<Act>) -> Answer<Reply> {
    let act = &change.values;
    let done = match (act.finish, act.take, act.release, act.reply) {
        (Some(task), None, None, None) => finish(&change, &shown, task).await,
        (None, Some(task), None, None) => take(&change, &shown, task).await,
        (None, None, Some(task), None) => release(&change, &shown, task).await,
        (None, None, None, Some(task)) => reply(&change, &shown, task).await,
        _ => Err(Failure::new(FailureKind::Refused).into()),
    };
    match done {
        Ok(done) => change.done(done.shown.address(), done.message),
        Err(mistakes) => {
            let form = change.form(&mistakes);
            let form = form.named(if act.reply.is_some() { REPLY } else { ITEMS });
            change.again(&mistakes, page(&change, &shown, Some(&form)).await?)
        }
    }
}

/// Something went well.
fn went_well(shown: &Shown, title: &str, text: String) -> Done {
    Done {
        shown: shown.list(),
        message: Message::done(title, text),
    }
}

/// The work is done and only the item is still open. The page says so and offers to close it, because whoever does the
/// work again does it twice.
fn went_halfway(shown: &Shown, task: &TaskAnswer, title: &str, text: &str) -> Done {
    Done {
        shown: Shown {
            halfway: Some(task.id),
            ..shown.list()
        },
        message: Message {
            tone: Tone::Danger,
            ..Message::done(title, text)
        },
    }
}

/// What a task is about, when that is of this kind.
fn subject<T: Table>(task: &TaskAnswer) -> Option<Uuid> {
    let is_one = task.subject_type.as_deref() == Some(T::NAME);
    task.subject_id.filter(|_| is_one)
}

/// Whether there is still something to do with an item.
fn is_open(task: &TaskAnswer) -> bool {
    matches!(
        task.status,
        TaskStatus::Open | TaskStatus::InProgress | TaskStatus::OnHold
    )
}

/// Whoever is asking, and the item that they want to do something with, as it is now.
///
/// A page can be old. Somebody may have closed the item since, or a colleague has taken it and is working on it. Then
/// nothing is done with it here.
async fn waiting(change: &Change<Act>, id: Uuid) -> Result<(Uuid, TaskAnswer), Mistakes> {
    let t = change.t;
    let me = people::me(change).await?;
    let me = me.ok_or_else(|| Failure::new(FailureKind::Forbidden))?;
    let task: TaskAnswer = change.get(&path::task(id)).await?;
    let is_a_reply = change.values.reply.is_some();
    let why = if !is_open(&task) {
        if is_a_reply {
            // A second answer can say something else than the first, and the patient has both.
            say!(t, "inbox.reply.answered")
        } else {
            say!(t, "inbox.list.over")
        }
    } else if task.assignee_user_id.is_some_and(|theirs| theirs != me) {
        say!(t, "inbox.list.takenAlready")
    } else {
        return Ok((me, task));
    };
    let mut mistakes = Mistakes::default();
    let name = if is_a_reply {
        name!(change.values.body)
    } else {
        name!(change.values.finish)
    };
    mistakes.at(name, why);
    Err(mistakes)
}

/// Gives an item to somebody else, if it is still the one that was looked at.
async fn hand_over(
    change: &Change<Act>,
    task: &TaskAnswer,
    to: &TaskChange,
) -> Result<TaskAnswer, Mistakes> {
    let seen = Seen {
        unchanged_since: Some(task.updated_at),
    };
    change
        .patch(&address(&path::task(task.id), &seen), to)
        .await
}

async fn close(
    change: &Change<Act>,
    task: &TaskAnswer,
    outcome: Option<String>,
) -> Result<TaskAnswer, Mistakes> {
    let step = path::complete_task(task.id);
    change.post(&step, &Completion { outcome }).await
}

/// Finishes an item from the list.
async fn finish(change: &Change<Act>, shown: &Shown, id: Uuid) -> Result<Done, Mistakes> {
    let t = change.t;
    let (_, task) = waiting(change, id).await?;
    let is_halfway = shown.halfway == Some(id);
    match Stream::of(task.kind) {
        // Whoever finishes one has read it, and here nobody can. It is signed where its values are.
        Some(Stream::Results) | None => Err(Failure::new(FailureKind::Refused).into()),
        Some(Stream::Cosign) if !is_halfway => {
            let note = subject::<ClinicalNote>(&task);
            let note = note.ok_or_else(|| Failure::new(FailureKind::NotFound))?;
            change.post::<NoteAnswer>(&cosign_note(note), &()).await?;
            Ok(match close(change, &task, None).await {
                Ok(task) => went_well(shown, say!(t, "inbox.stream.done.cosign"), task.title),
                Err(_) => went_halfway(
                    shown,
                    &task,
                    say!(t, "inbox.halfway.cosignTitle"),
                    say!(t, "inbox.halfway.cosignMessage"),
                ),
            })
        }
        Some(Stream::Refills) => {
            // The decision is on record with the item, for whoever asks later. The prescription is another matter.
            let outcome = say!(Language::En, "inbox.stream.done.refills").to_owned();
            let task = close(change, &task, Some(outcome)).await?;
            let text = say!(t, "inbox.stream.done.refillsMessage", summary = task.title);
            Ok(went_well(shown, say!(t, "inbox.stream.done.refills"), text))
        }
        Some(Stream::Cosign | Stream::Messages | Stream::Tasks) => {
            let task = close(change, &task, None).await?;
            Ok(went_well(
                shown,
                say!(t, "inbox.stream.done.tasks"),
                task.title,
            ))
        }
    }
}

/// Takes an item from the team.
async fn take(change: &Change<Act>, shown: &Shown, id: Uuid) -> Result<Done, Mistakes> {
    let (me, task) = waiting(change, id).await?;
    let mine = TaskChange {
        assignee_type: Some(TaskAssigneeType::User),
        details: TaskDetails {
            assignee_user_id: Some(me),
            ..TaskDetails::default()
        },
        ..TaskChange::default()
    };
    let taken = hand_over(change, &task, &mine).await?;
    Ok(Done {
        shown: Shown {
            taken: Some(id),
            team: task.assignee_team_key,
            ..shown.list()
        },
        message: Message::done(say!(change.t, "inbox.list.assigned"), taken.title),
    })
}

/// Gives an item back to the team that it was taken from.
async fn release(change: &Change<Act>, shown: &Shown, id: Uuid) -> Result<Done, Mistakes> {
    let (_, task) = waiting(change, id).await?;
    let team = TaskChange {
        assignee_type: Some(TaskAssigneeType::Team),
        details: TaskDetails {
            assignee_team_key: shown.team.clone(),
            ..TaskDetails::default()
        },
        ..TaskChange::default()
    };
    let task = hand_over(change, &task, &team).await?;
    let title = say!(change.t, "inbox.list.released");
    Ok(went_well(shown, title, task.title))
}

/// Answers a message, and closes the item that asked for it.
async fn reply(change: &Change<Act>, shown: &Shown, id: Uuid) -> Result<Done, Mistakes> {
    let t = change.t;
    let body = change.values.body.trim();
    if body.is_empty() {
        let mut mistakes = Mistakes::default();
        mistakes.at(name!(change.values.body), say!(t, "inbox.reply.missing"));
        return Err(mistakes);
    }
    let (_, task) = waiting(change, id).await?;
    let thread = subject::<MessageThread>(&task);
    let thread = thread.ok_or_else(|| Failure::new(FailureKind::NotFound))?;
    let answer = NewMessage {
        body: body.to_owned(),
    };
    change
        .post::<MessageAnswer>(&path::messages(thread), &answer)
        .await?;
    Ok(match close(change, &task, None).await {
        Ok(task) => went_well(shown, say!(t, "inbox.stream.done.messages"), task.title),
        Err(_) => went_halfway(
            shown,
            &task,
            say!(t, "inbox.halfway.replyTitle"),
            say!(t, "inbox.halfway.replyMessage"),
        ),
    })
}

/// What waits, and how much of it has another place than this one.
#[derive(Default)]
struct Items {
    /// Every item of the five streams, in the order in which they were promised.
    all: Vec<(Stream, TaskAnswer)>,
    /// How many items of the office there are.
    office: u64,
    /// What somebody has just taken from the team, when these are the items of the team.
    taken: Option<(Stream, TaskAnswer)>,
}

async fn items(visit: &Visit, shown: &Shown) -> Answer<Items> {
    let Some(me) = people::me(visit).await? else {
        return Ok(Items::default());
    };
    let asked = TaskQuery {
        assignee_type: shown.assignment.map(|assignee| match assignee {
            Assignee::Mine => TaskAssigneeType::User,
            Assignee::Team => TaskAssigneeType::Team,
        }),
        inbox_for: Some(me),
        open: Some(Flag::True),
        sort: TaskSort::DueAt,
        ..TaskQuery::default()
    };
    // All of them, because the numbers above the list are about all of them.
    let tasks: Vec<TaskAnswer> = visit.all(path::TASKS, &asked).await?;
    let count = tasks.len();
    let mut all: Vec<_> = tasks
        .into_iter()
        .filter_map(|task| Some((Stream::of(task.kind)?, task)))
        .collect();
    all.sort_by_key(|(_, task)| promised(task));
    let office = (count - all.len()) as u64;
    let is_there = |id: &Uuid| all.iter().any(|(_, task)| task.id == *id);
    let taken = match shown.taken.filter(|id| !is_there(id)) {
        Some(id) => visit.get::<TaskAnswer>(&path::task(id)).await.ok(),
        None => None,
    };
    // An address can be old, or be made up. What is over or has gone to somebody else is not theirs to act on.
    let taken = taken.filter(|task| is_open(task) && task.assignee_user_id == Some(me));
    let taken = taken.and_then(|task| Some((Stream::of(task.kind)?, task)));
    Ok(Items { all, office, taken })
}

/// The one that is longest overdue first. What was not promised for any time comes last.
fn promised(task: &TaskAnswer) -> (bool, Option<Instant>) {
    (task.due_at.is_none(), task.due_at)
}

impl Items {
    fn everything(&self) -> impl Iterator<Item = &(Stream, TaskAnswer)> {
        self.all.iter().chain(&self.taken)
    }

    /// Those of the stream that is picked, in their order.
    ///
    /// What somebody has just taken from the team stays in its place until they go on. They can still give it back
    /// there, although it is no item of the team any more and is not counted as one.
    fn listed(&self, shown: &Shown) -> Vec<&(Stream, TaskAnswer)> {
        let is_picked = |stream: Stream| shown.stream.is_none_or(|shown| shown == stream);
        let mut listed: Vec<_> = self.everything().collect();
        listed.retain(|(stream, _)| is_picked(*stream));
        listed.sort_by_key(|(_, task)| promised(task));
        listed
    }
}

/// The page. `sent` is what somebody has sent and what could not be done with it.
async fn page(visit: &Visit, shown: &Shown, sent: Option<&Form<'_, Act>>) -> Answer {
    let t = visit.t;
    let items = items(visit, shown).await;
    let mut about = Vec::new();
    for (_, task) in items.iter().flat_map(Items::everything) {
        about.extend(task.patient_id);
    }
    let patients = Patients::of(visit, about).await;

    let nothing = Act::default();
    let is_reply = sent.is_some_and(|sent| sent.values.reply.is_some());
    let fresh = Form::new(&nothing).named(ITEMS);
    let list = sent.filter(|_| !is_reply).unwrap_or(&fresh);
    let back = Form::new(&nothing).named(BACK);
    let blank = Form::new(&nothing).named(REPLY);
    let answer = sent.filter(|_| is_reply).unwrap_or(&blank);

    let replied = shown.reply.and_then(|id| {
        let all = items.iter().flat_map(|items| &items.all);
        let mut tasks = all.map(|(_, task)| task);
        tasks.find(|task| task.id == id && subject::<MessageThread>(task).is_some())
    });
    // What somebody has typed comes back, also when the item is not in the list any more.
    let dialog = shown
        .reply
        .filter(|_| replied.is_some() || is_reply)
        .map(|id| question(t, shown, answer, id, replied, &patients));

    let rail = items.as_ref().ok().map(|items| rail(visit, shown, items));
    let body = visit.part(say!(t, "inbox.subject"), items, |items| {
        html! {
            (streams(t, shown, &items))
            // Its address stays the same whatever is done with an item. With another one it would be another form to the
            // browser, and whoever works without a mouse would lose their place in the list.
            (PostForm::new(t, list, &shown.list().address(), rows(visit, shown, &items, &patients)))
            @if shown.taken.is_some() {
                (PostForm::new(t, &back, &shown.address(), Html::default()))
            }
        }
    })?;
    Ok(Page {
        description: say!(t, "inbox.description").to_owned(),
        controls: Some(whose(t, shown)),
        rail,
        commands: Some(commands(t, shown)),
        ..Page::new(
            say!(t, "inbox.title"),
            html! { (body) @if let Some(dialog) = dialog { (dialog) } },
        )
    })
}

/// Whose items are shown, for the top bar.
fn whose(t: Language, shown: &Shown) -> Html {
    let form = Form::new(shown).named(WHOSE);
    let options = [
        (None, say!(t, "inbox.filter.everything")),
        (Some(Assignee::Mine), say!(t, "inbox.filter.mine")),
        (Some(Assignee::Team), say!(t, "inbox.filter.teamPool")),
    ];
    html! {
        form id=(WHOSE) class="or-worklist__whose" method="get" action=(INBOX) data-live {
            @if shown.stream.is_some() { (field!(form.stream).hidden()) }
            (field!(form.assignment).select(say!(t, "inbox.filter.assignment"), options))
            (Button { label: say!(t, "common.show"), alone: true, ..Button::default() })
        }
    }
}

/// The streams with the number of items in each, to see one of them alone.
fn streams(t: Language, shown: &Shown, items: &Items) -> Html {
    let form = Form::new(shown).named(STREAMS);
    let all = items.all.len();
    let everything = say!(t, "inbox.filter.everything");
    let chips = Stream::ALL.map(|stream| {
        let count = items.all.iter().filter(|(of, _)| *of == stream).count();
        let words = stream.words();
        let label = t.text(words.label);
        (Some(stream), words.id, words.icon, label, count)
    });
    let chips = [(None, "", Icon::Inbox, everything, all)]
        .into_iter()
        .chain(chips);
    html! {
        form id=(STREAMS) method="get" action=(INBOX) {
            @if shown.assignment.is_some() { (field!(form.assignment).hidden()) }
            fieldset class="or-filters" aria-label=(say!(t, "inbox.filter.label")) {
                @for (stream, id, icon, label, count) in chips {
                    button class="or-filter" type="submit" name="stream" value=(id)
                        aria-pressed=(shown.stream == stream) {
                        (Symbol { size: 16, ..Symbol::new(icon) })
                        span { (label) }
                        " "
                        span class="or-filter__count" { (t.number(count as u64)) }
                    }
                }
            }
        }
    }
}

/// The list, or why there is nothing in it.
fn rows(visit: &Visit, shown: &Shown, items: &Items, patients: &Patients) -> Html {
    let t = visit.t;
    let words = shown.stream.map(Stream::words);
    let title = match &words {
        Some(words) => say!(t, "inbox.streamTitle", stream = t.text(words.label)),
        None => say!(t, "inbox.filter.everything").to_owned(),
    };
    let listed = items.listed(shown);
    if listed.is_empty() {
        let (title, message) = match &words {
            Some(words) => (
                say!(t, "inbox.empty.streamTitle", stream = t.text(words.inline)),
                say!(t, "inbox.empty.streamMessage"),
            ),
            None => (
                say!(t, "inbox.empty.allTitle").to_owned(),
                say!(t, "inbox.empty.allMessage"),
            ),
        };
        return html! {
            (EmptyState {
                title: &title,
                message,
                icon: Some(Icon::Inbox),
                action: Some(html! {
                    (Button {
                        label: say!(t, "inbox.empty.goToSchedule"),
                        icon: Some(Icon::CalendarDays),
                        press: Press::Open(SCHEDULE),
                        ..Button::default()
                    })
                }),
            })
        };
    }
    html! {
        (Card {
            title: &title,
            tone: CardTone::Cream,
            body: html! {
                ul class="or-inbox__list" aria-label=(say!(t, "inbox.list.label")) {
                    @for (stream, task) in listed.into_iter().take(ROWS) { (row(visit, shown, *stream, task, patients)) }
                }
            },
            ..Card::default()
        })
    }
}

fn row(
    visit: &Visit,
    shown: &Shown,
    stream: Stream,
    task: &TaskAnswer,
    patients: &Patients,
) -> Html {
    let t = visit.t;
    let now = Instant::from(visit.now);
    let words = stream.words();
    let received = format::recent_moment(t, *task.created_at, visit.now);
    let is_mine = task.assignee_type == TaskAssigneeType::User;
    html! {
        li class="or-inbox__row" id={ "item-" (task.id) } {
            span class="or-inbox__stream" {
                (Symbol { size: 18, ..Symbol::new(words.icon) })
                span class="or-caption" { (t.text(words.label)) }
            }
            " "
            span class="or-inbox__body" {
                span class="or-small" id={ "whose-" (task.id) } {
                    @match (task.patient_id, task.patient_id.and_then(|id| patients.find(id))) {
                        (_, Some(patient)) => {
                            strong { (patient.name.listing()) } " "
                            span class="or-mono or-muted" { (format::mrn(&patient.mrn)) }
                        }
                        // Nobody may take an item for one of the whole practice because a name is missing.
                        (Some(_), None) => { strong { (say!(t, "inbox.list.unnamedPatient")) } }
                        (None, None) => { strong { (say!(t, "inbox.list.practiceWide")) } }
                    }
                }
                " "
                span class="or-inbox__summary" id={ "what-" (task.id) } { (task.title) } " "
                @if let Some(more) = &task.description {
                    span class="or-small or-muted" { (more) } " "
                }
                span class="or-caption or-muted" { (say!(t, "inbox.list.received", when = received)) }
            }
            " "
            span class="or-inbox__state" {
                @if let Some(due) = Due::of(task, now) { (due.badge(t, now)) " " }
                (Tag {
                    label: if is_mine {
                        say!(t, "inbox.filter.mine")
                    } else {
                        say!(t, "inbox.filter.teamPool")
                    },
                    ..Tag::default()
                })
            }
            " "
            span class="or-inbox__actions" { (actions(t, shown, stream, task)) }
        }
    }
}

/// What can be done with an item. An item that does not say what it is about cannot be finished from here: nobody would
/// have seen it.
fn actions(t: Language, shown: &Shown, stream: Stream, task: &TaskAnswer) -> Html {
    let id = task.id.to_string();
    // The buttons have the same names in every row. Whoever has them read out hears whose item it is, and which.
    let about = format!("whose-{id} what-{id}");
    let label = t.text(stream.words().action);
    let finish = |label| Button {
        label,
        variant: ButtonVariant::Secondary,
        size: Size::Small,
        described_by: &about,
        press: Press::SubmitAs {
            name: "finish",
            value: &id,
        },
        ..Button::default()
    };
    let open = |label, address: &str| {
        html! {
            (Button {
                label,
                variant: ButtonVariant::Secondary,
                size: Size::Small,
                described_by: &about,
                press: Press::Open(address),
                ..Button::default()
            })
        }
    };
    let is_mine = task.assignee_type == TaskAssigneeType::User;
    let step = match stream {
        _ if shown.halfway == Some(task.id) => {
            html! { (finish(say!(t, "inbox.stream.action.tasks"))) }
        }
        Stream::Results => report_of(task).map_or_else(Html::default, |report| {
            let queue = if is_mine {
                Assignment::Mine
            } else {
                Assignment::Team
            };
            open(label, &results::opened(queue, report))
        }),
        Stream::Messages if subject::<MessageThread>(task).is_some() => {
            let reply = Shown {
                reply: Some(task.id),
                ..shown.list()
            };
            open(label, &reply.address())
        }
        Stream::Cosign if subject::<ClinicalNote>(task).is_some() => html! { (finish(label)) },
        Stream::Messages | Stream::Cosign => Html::default(),
        Stream::Refills | Stream::Tasks => html! { (finish(label)) },
    };
    let ghost = |label, icon, name| Button {
        label,
        variant: ButtonVariant::Ghost,
        size: Size::Small,
        icon: Some(icon),
        described_by: &about,
        press: Press::SubmitAs { name, value: &id },
        ..Button::default()
    };
    let can_be_released = is_mine && shown.taken == Some(task.id) && shown.team.is_some();
    html! {
        (step) " "
        @if !is_mine {
            (ghost(say!(t, "inbox.list.assignToMe"), Icon::UserRound, "take"))
        }
        @if can_be_released {
            (Button { form: BACK, ..ghost(say!(t, "inbox.list.undo"), Icon::RotateCcw, "release") })
        }
    }
}

/// How the day looks: how much there is, what is late, and what is not in the list.
fn rail(visit: &Visit, shown: &Shown, items: &Items) -> Html {
    let t = visit.t;
    let now = Instant::from(visit.now);
    let open = items.all.len() as u64;
    let late = items
        .all
        .iter()
        .filter_map(|(_, task)| match Due::of(task, now) {
            Some(Due::Overdue(at)) => Some(at),
            _ => None,
        });
    let late: Vec<Instant> = late.collect();
    let listed = items.listed(shown).len();
    html! {
        (Card {
            overline: say!(t, "inbox.rail.overline"),
            title: &counted!(t, "inbox.rail.openItemsOne", "inbox.rail.openItemsOther", open),
            tone: CardTone::Cream,
            body: html! {
                p class="or-small" {
                    @match late.first() {
                        Some(first) => {
                            @let elapsed = format::elapsed(t, **first, *now);
                            (counted!(
                                t,
                                "inbox.rail.overdueSummaryOne",
                                "inbox.rail.overdueSummaryOther",
                                late.len() as u64,
                                oldest = say!(t, "inbox.sla.inline.overdue", elapsed = elapsed),
                            ))
                        }
                        None => { (say!(t, "inbox.rail.nothingOverdue")) }
                    }
                }
                @if listed > ROWS {
                    p class="or-caption" {
                        (counted!(
                            t,
                            "inbox.rail.windowOne",
                            "inbox.rail.windowOther",
                            ROWS as u64,
                            total = t.number(listed as u64),
                        ))
                    }
                }
                @if items.office > 0 {
                    p class="or-caption" {
                        strong {
                            (counted!(
                                t,
                                "inbox.rail.notShownOne",
                                "inbox.rail.notShownOther",
                                items.office,
                            ))
                        }
                    }
                }
                p class="or-small or-muted" { (say!(t, "inbox.rail.auditNote")) }
            },
            ..Card::default()
        })
    }
}

/// The answer to a message. It names the patient who will read it.
fn question(
    t: Language,
    shown: &Shown,
    form: &Form<'_, Act>,
    id: Uuid,
    task: Option<&TaskAnswer>,
    patients: &Patients,
) -> Html {
    let patient = task.and_then(|task| patients.find(task.patient_id?));
    let nobody = || say!(t, "inbox.list.unnamedPatient").to_owned();
    let patient = patient.map_or_else(nobody, |patient| patient.name.full());
    let id = id.to_string();
    let back = shown.list().address();
    let press = Press::Open(&back);
    let body = field!(form.body);
    let dialog = html! {
        (Modal {
            title: &say!(t, "inbox.reply.title", patient = patient),
            description: say!(t, "inbox.reply.description"),
            body: Some(html! {
                (form.summary(t))
                (Textarea {
                    placeholder: say!(t, "inbox.reply.placeholder"),
                    rows: 4,
                    autofocus: true,
                    ..body.textarea(say!(t, "inbox.reply.label"))
                })
            }),
            close: Some(Control { label: say!(t, "common.close"), press }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "inbox.reply.cancel"),
                    variant: ButtonVariant::Ghost,
                    press,
                    closes: true,
                    ..Button::default()
                })
                (Button {
                    label: say!(t, "inbox.reply.send"),
                    press: Press::SubmitAs { name: "reply", value: &id },
                    needs: &body.id,
                    ..Button::default()
                })
            }),
            ..Modal::default()
        })
    };
    html! { (PostForm { kept: true, ..PostForm::new(t, form, &shown.address(), dialog) }) }
}

/// What the palette can do here.
fn commands(t: Language, shown: &Shown) -> Html {
    let of = |assignment| Shown {
        assignment: Some(assignment),
        ..shown.list()
    };
    html! {
        @for stream in Stream::ALL {
            @let words = stream.words();
            @let only = Shown { stream: Some(stream), ..shown.list() };
            (Command {
                words: &format!("{}, {}", say!(t, "inbox.command.showStream.keywords"), words.id),
                ..Command::new(
                    &format!("stream-{}", words.id),
                    Icon::ListFilter,
                    &say!(t, "inbox.command.showStream", stream = t.text(words.inline)),
                    Press::Open(&only.address()),
                )
            })
        }
        (Command {
            words: say!(t, "inbox.command.showAll.keywords"),
            ..Command::new(
                "stream-all",
                Icon::Inbox,
                say!(t, "inbox.command.showAll"),
                Press::Open(&Shown { stream: None, ..shown.list() }.address()),
            )
        })
        (Command {
            words: say!(t, "inbox.command.mine.keywords"),
            ..Command::new(
                "mine",
                Icon::UserRound,
                say!(t, "inbox.command.mine"),
                Press::Open(&of(Assignee::Mine).address()),
            )
        })
        (Command {
            words: say!(t, "inbox.command.team.keywords"),
            ..Command::new(
                "team",
                Icon::Users,
                say!(t, "inbox.command.team"),
                Press::Open(&of(Assignee::Team).address()),
            )
        })
    }
}
