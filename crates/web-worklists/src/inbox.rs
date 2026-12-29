//! The inbox: everything that waits for somebody, of every kind, in the order in which it was promised.

use maud::{Html, html};
use openrunic_api_clinical::notes::NoteAnswer;
use openrunic_api_clinical::path::{cosign_note, note as path_of_note};
use openrunic_api_core::{Flag, Permission};
use openrunic_api_inbox::messages::{self, MessageAnswer, NewMessage, ThreadAnswer};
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
use openrunic_database::tables::forms::FormSubmission;
use openrunic_database::tables::inbox::{MessageThread, TaskAssigneeType, TaskStatus};
use openrunic_i18n::{Language, counted, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Button, ButtonVariant, Card, CardTone, Control, EmptyState, Icon, Modal, ModalWidth, Press,
    Size, Symbol, Tag, Textarea,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::people::{self, Patients};
use crate::queue::report_of;
use crate::results::{self, Assignment};
use crate::stream::{Due, Stream};
use crate::written::{self, Filled, Said};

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

/// The id of the form in the dialog, from which somebody answers a message or closes what they have read.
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
    /// The item whose conversation somebody is reading, to answer it.
    reply: Option<Uuid>,
    /// The item with a form whose answers somebody is reading.
    answers: Option<Uuid>,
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

    /// The same list, with the item in it that somebody has just taken from the team. Without the address nobody would
    /// know which one that is, and it is no item of the team any more.
    fn list_with_taken(&self) -> Self {
        Self {
            taken: self.taken,
            team: self.team.clone(),
            ..self.list()
        }
    }

    /// The item whose words somebody is reading.
    fn open(&self) -> Option<Uuid> {
        self.reply.or(self.answers)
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
    /// When the conversation was changed last, as far as somebody has read it.
    read: Option<Instant>,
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
            let form = form.named(shown.open().map_or(ITEMS, |_| REPLY));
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

/// The work is done and only the item is still open. The page says so, and offers to close it and nothing else.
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
pub(crate) fn subject<T: Table>(task: &TaskAnswer) -> Option<Uuid> {
    let is_one = task.subject_type.as_deref() == Some(T::NAME);
    task.subject_id.filter(|_| is_one)
}

/// Why nothing was done with an item. It stands where somebody has typed an answer, and otherwise above the list.
fn stays(change: &Change<Act>, why: &str) -> Mistakes {
    let name = if change.values.reply.is_some() {
        name!(change.values.body)
    } else {
        name!(change.values.finish)
    };
    let mut mistakes = Mistakes::default();
    mistakes.at(name, why);
    mistakes
}

/// Makes sure that what a task is about belongs to the patient whom the task names, if both name one.
///
/// Nothing compares the two when a program makes a task. The page has the name from the task, and whoever reads, writes or
/// signs goes by that name.
pub(crate) fn same_patient(
    t: Language,
    task: &TaskAnswer,
    patient: Option<Uuid>,
) -> Result<(), Failure> {
    match (task.patient_id, patient) {
        (Some(named), Some(other)) if named != other => {
            let mut why = Failure::new(FailureKind::Refused);
            say!(t, "inbox.list.otherPatient").clone_into(&mut why.detail);
            Err(why)
        }
        _ => Ok(()),
    }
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
    let why = if !is_open(&task) {
        if change.values.reply.is_none() {
            say!(t, "inbox.list.over")
        } else if task.completed_by_id == Some(me) {
            // Their message has arrived before, and only the answer to it was lost. Or they have pressed twice.
            say!(t, "inbox.reply.sentAlready")
        } else {
            // A second answer can say something else than the first, and the patient has both.
            say!(t, "inbox.reply.answered")
        }
    } else if task.assignee_user_id.is_some_and(|theirs| theirs != me) {
        say!(t, "inbox.list.takenAlready")
    } else {
        return Ok((me, task));
    };
    Err(stays(change, why))
}

/// Something that stands at the box for the answer.
fn at_the_answer(change: &Change<Act>, why: &str) -> Mistakes {
    let mut mistakes = Mistakes::default();
    mistakes.at(name!(change.values.body), why);
    mistakes
}

/// The conversation that an item is about, if whoever sends this has read all of it.
///
/// A patient can write while somebody answers them. That there is something new to read is said by the item alone, and the
/// item is over with the answer.
async fn read_to_the_end(
    change: &Change<Act>,
    task: &TaskAnswer,
) -> Result<ThreadAnswer, Mistakes> {
    let conversation = written::conversation(change, task).await?;
    let is_theirs = same_patient(change.t, task, conversation.patient_id);
    is_theirs.map_err(|why| at_the_answer(change, &why.detail))?;
    if change.values.read == Some(conversation.updated_at) {
        Ok(conversation)
    } else {
        Err(at_the_answer(change, say!(change.t, "inbox.reply.changed")))
    }
}

/// Where something about an item is sent, as long as the item is still the one that was looked at.
fn unless_changed(there: &str, task: &TaskAnswer) -> String {
    let seen = Seen {
        unchanged_since: Some(task.updated_at),
    };
    address(there, &seen)
}

/// Gives an item to somebody else.
async fn hand_over(
    change: &Change<Act>,
    task: &TaskAnswer,
    to: &TaskChange,
) -> Result<TaskAnswer, Mistakes> {
    let there = unless_changed(&path::task(task.id), task);
    change.patch(&there, to).await
}

async fn close(
    change: &Change<Act>,
    task: &TaskAnswer,
    outcome: Option<String>,
) -> Result<TaskAnswer, Mistakes> {
    let step = unless_changed(&path::complete_task(task.id), task);
    change.post(&step, &Completion { outcome }).await
}

/// Why nothing could be done with an item about a conversation that was open a moment ago.
///
/// Somebody was faster since the look at it, or what was sent has arrived and only the answer was lost. The item knows
/// which, and what the API says is about the states of a task. Or it was the patient who was faster. When neither the item
/// nor the conversation comes now, what went wrong first is all that is known.
async fn overtaken(change: &Change<Act>, task: &TaskAnswer, refusal: Mistakes) -> Mistakes {
    let is_known = Mistakes::are_in_fields;
    if let Some(why) = waiting(change, task.id).await.err().filter(is_known) {
        return why;
    }
    let read = read_to_the_end(change, task).await;
    read.err().filter(is_known).unwrap_or(refusal)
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
            let text: NoteAnswer = change.get(&path_of_note(note)).await?;
            let is_theirs = same_patient(t, &task, Some(text.patient_id));
            is_theirs.map_err(|why| stays(change, &why.detail))?;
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
        Some(stream @ (Stream::Cosign | Stream::Messages | Stream::Tasks)) => {
            let closed = if stream == Stream::Messages {
                if !change.values.body.trim().is_empty() {
                    return Err(at_the_answer(change, say!(t, "inbox.reply.unsent")));
                }
                read_to_the_end(change, &task).await?;
                match close(change, &task, None).await {
                    Err(refusal) => Err(overtaken(change, &task, refusal).await),
                    closed => closed,
                }
            } else {
                close(change, &task, None).await
            };
            let title = say!(t, "inbox.stream.done.tasks");
            Ok(went_well(shown, title, closed?.title))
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
        return Err(at_the_answer(change, say!(t, "inbox.reply.missing")));
    }
    let (_, task) = waiting(change, id).await?;
    let conversation = read_to_the_end(change, &task).await?;
    // An item that stayed open after its answer was sent would be answered once more, so both are one request.
    let answer = NewMessage {
        body: body.to_owned(),
        task_id: Some(task.id),
    };
    let seen = messages::Seen {
        unchanged_since: Some(conversation.updated_at),
    };
    let there = address(&path::messages(conversation.id), &seen);
    if let Err(refusal) = change.post::<MessageAnswer>(&there, &answer).await {
        return Err(overtaken(change, &task, refusal).await);
    }
    let title = say!(t, "inbox.stream.done.messages");
    Ok(went_well(shown, title, task.title))
}

/// What waits, and how much of it has another place than this one.
#[derive(Default)]
struct Items {
    /// Every item of the five streams, in the order in which they were promised.
    all: Vec<(Stream, TaskAnswer)>,
    /// How many items of the office there are.
    office: u64,
    /// How many more items are in charts that are closed to whoever is asking.
    closed: u64,
    /// What somebody has just taken from the team, when these are the items of the team.
    taken: Option<(Stream, TaskAnswer)>,
    /// What whoever is asking may do.
    may: Vec<Permission>,
}

async fn items(visit: &Visit, shown: &Shown) -> Answer<Items> {
    let me = people::whoami(visit).await?;
    let may = me.permissions;
    let Some(me) = me.user_id else {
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
    // All of them, because the numbers above the list are about all of them. What patients send in is for everybody here, and
    // nobody looks after every patient.
    let (tasks, closed) = visit.all_open::<TaskAnswer>(path::TASKS, &asked).await?;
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
    Ok(Items {
        all,
        office,
        closed,
        taken,
        may,
    })
}

/// The one that is longest overdue first. What was not promised for any time comes last.
fn promised(task: &TaskAnswer) -> (bool, Option<Instant>) {
    (task.due_at.is_none(), task.due_at)
}

impl Items {
    fn everything(&self) -> impl Iterator<Item = &(Stream, TaskAnswer)> {
        self.all.iter().chain(&self.taken)
    }

    /// Whether whoever is asking may finish an item. Once they have taken one it is in no other inbox, so nobody is offered
    /// what they could not finish.
    fn is_for_them(&self, stream: Stream, task: &TaskAnswer) -> bool {
        // Whoever closes a form has read it.
        let form = subject::<FormSubmission>(task).map(|_| Permission::FormRead);
        let mut needed = [Permission::TaskWrite, stream.needs()]
            .into_iter()
            .chain(form);
        needed.all(|permission| self.may.contains(&permission))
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
    let is_open = shown.open().is_some();
    let from_the_dialog = sent.filter(|_| is_open);
    let opened = opened(visit, shown, &items, from_the_dialog.is_some()).await;
    let listed = items.iter().flat_map(Items::everything);
    let listed = listed.map(|(_, task)| task);
    let named = listed.chain(opened.iter().flatten());
    let patients = Patients::of(visit, named.filter_map(|task| task.patient_id)).await;

    let nothing = Act::default();
    let fresh = Form::new(&nothing).named(ITEMS);
    let list = sent.filter(|_| !is_open).unwrap_or(&fresh);
    let back = Form::new(&nothing).named(BACK);
    let blank = Form::new(&nothing).named(REPLY);
    let answer = from_the_dialog.unwrap_or(&blank);
    let dialog = match &opened {
        Some(task) => {
            let whose = name_of(t, task, &patients);
            Some(if shown.reply.is_some() {
                question(visit, shown, answer, task, &whose, &patients).await?
            } else {
                reading(visit, shown, answer, task, &whose).await?
            })
        }
        None => None,
    };

    let rail = items.as_ref().ok().map(|items| rail(visit, shown, items));
    let body = visit.part(say!(t, "inbox.subject"), items, |items| {
        html! {
            (streams(t, shown, &items))
            // Its address stays the same whatever is done with an item. With another one it would be another form to the
            // browser, and whoever works without a mouse would lose their place in the list.
            (PostForm::new(t, list, &shown.list().address(), rows(visit, shown, &items, &patients)))
            @if items.closed > 0 {
                p class="or-caption" {
                    strong { (counted!(t, "inbox.list.closedOne", "inbox.list.closedOther", items.closed)) }
                    " "
                    (say!(t, "common.closed.charts.who"))
                }
            }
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

/// The item whose words are open in the dialog.
///
/// An old address opens nothing: the item has to be in the inbox, and there has to be something to read. What somebody has
/// sent from the dialog comes back in it whatever has become of the item. They have typed something, and when a colleague
/// was faster, what that colleague has answered is there to be read.
async fn opened(
    visit: &Visit,
    shown: &Shown,
    items: &Answer<Items>,
    was_sent: bool,
) -> Option<Answer<TaskAnswer>> {
    let id = shown.open()?;
    let has_words = |task: &TaskAnswer| match shown.reply {
        Some(_) => subject::<MessageThread>(task).is_some(),
        None => subject::<FormSubmission>(task).is_some(),
    };
    let mut listed = items.iter().flat_map(Items::everything);
    match listed.find(|(_, task)| task.id == id && has_words(task)) {
        Some((_, task)) => Some(Ok(task.clone())),
        None if was_sent => Some(visit.get(&path::task(id)).await),
        None => None,
    }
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
    if listed.is_empty() && items.closed > 0 {
        // The line below says that something waits, and of which kind it is nobody here can know.
        return Html::default();
    }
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
                    @for item in listed.into_iter().take(ROWS) { (row(visit, shown, items, item, patients)) }
                }
            },
            ..Card::default()
        })
    }
}

fn row(
    visit: &Visit,
    shown: &Shown,
    items: &Items,
    (stream, task): &(Stream, TaskAnswer),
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
                (what(task))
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
            span class="or-inbox__actions" {
                @if items.is_for_them(*stream, task) {
                    (actions(t, shown, *stream, task))
                } @else {
                    span class="or-caption" { (say!(t, "inbox.list.notForThisRole")) }
                }
            }
        }
    }
}

/// What an item asks for, in one line, and what else there is to know.
pub(crate) fn what(task: &TaskAnswer) -> Html {
    html! {
        span class="or-inbox__summary" id={ "what-" (task.id) } { (task.title) } " "
        @if let Some(more) = &task.description {
            span class="or-small or-muted" { (more) } " "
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
                ..shown.list_with_taken()
            };
            open(label, &reply.address())
        }
        Stream::Cosign if subject::<ClinicalNote>(task).is_some() => html! { (finish(label)) },
        // Whoever closes this has read it. So it is closed where the answers are.
        Stream::Tasks if subject::<FormSubmission>(task).is_some() => {
            let answers = Shown {
                answers: Some(task.id),
                ..shown.list_with_taken()
            };
            open(say!(t, "inbox.answers.action"), &answers.address())
        }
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
///
/// It counts the items of every stream, whichever is picked: "Nothing is overdue" beside the messages would hide a refill
/// that is. Only the list is about the one stream, so what is said about its length names that.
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
                    @let total = t.number(listed as u64);
                    p class="or-caption" {
                        @match shown.stream {
                            Some(stream) => {
                                (counted!(
                                    t,
                                    "inbox.rail.streamWindowOne",
                                    "inbox.rail.streamWindowOther",
                                    ROWS as u64,
                                    total = total,
                                    stream = t.text(stream.words().inline),
                                ))
                            }
                            None => {
                                (counted!(
                                    t,
                                    "inbox.rail.windowOne",
                                    "inbox.rail.windowOther",
                                    ROWS as u64,
                                    total = total,
                                ))
                            }
                        }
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

/// The patient whom the item is about that is open.
fn name_of(t: Language, task: &Answer<TaskAnswer>, patients: &Patients) -> String {
    let task = task.as_ref().ok();
    let patient = task.and_then(|task| patients.find(task.patient_id?));
    let nobody = || say!(t, "inbox.list.unnamedPatient").to_owned();
    patient.map_or_else(nobody, |patient| patient.name.full())
}

/// The button in a dialog that closes the item and does nothing else.
fn mark_done(t: Language, id: &str, variant: ButtonVariant) -> Html {
    html! {
        (Button {
            label: say!(t, "inbox.stream.action.tasks"),
            variant,
            press: Press::SubmitAs { name: "finish", value: id },
            ..Button::default()
        })
    }
}

/// Everything that was said in a conversation, and the answer to it. It names the patient, and says whether they will read
/// that.
async fn question(
    visit: &Visit,
    shown: &Shown,
    form: &Form<'_, Act>,
    task: &Answer<TaskAnswer>,
    patient: &str,
    patients: &Patients,
) -> Answer<Html> {
    let t = visit.t;
    let id = shown.open().unwrap_or_default().to_string();
    let back = shown.list().address();
    let press = Press::Open(&back);
    let body = field!(form.body);
    let said = match task {
        Ok(task) => Said::read(visit, task, patients).await,
        Err(failure) => Err(failure.clone()),
    };
    // It is what stands above the box, and not what somebody had read when they sent this the last time.
    let so_far = Act {
        read: said.as_ref().ok().map(|said| said.until),
        ..Act::default()
    };
    let so_far = Form::new(&so_far);
    let is_among_the_staff = said.as_ref().is_ok_and(|said| !said.is_with_the_patient);
    let (title, description) = if is_among_the_staff {
        (
            say!(t, "inbox.reply.staffTitle", patient = patient),
            say!(t, "inbox.reply.staffDescription"),
        )
    } else {
        (
            say!(t, "inbox.reply.title", patient = patient),
            say!(t, "inbox.reply.description"),
        )
    };
    let said = visit.part(say!(t, "inbox.said.subject"), said, |said| said.draw(visit))?;
    let dialog = html! {
        (Modal {
            title: &title,
            description,
            body: Some(html! {
                (field!(so_far.read).version())
                div class="or-filled" { (form.summary(t)) (said) }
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
                (mark_done(t, &id, ButtonVariant::Secondary))
                (Button {
                    label: say!(t, "inbox.reply.send"),
                    press: Press::SubmitAs { name: "reply", value: &id },
                    needs: &body.id,
                    ..Button::default()
                })
            }),
            width: ModalWidth::Form,
            ..Modal::default()
        })
    };
    Ok(html! { (PostForm { kept: true, ..PostForm::new(t, form, &shown.address(), dialog) }) })
}

/// What somebody has filled in. Without it there is no button that closes the item: nobody would have read it.
async fn reading(
    visit: &Visit,
    shown: &Shown,
    form: &Form<'_, Act>,
    task: &Answer<TaskAnswer>,
    patient: &str,
) -> Answer<Html> {
    let t = visit.t;
    let id = shown.open().unwrap_or_default().to_string();
    let back = shown.list().address();
    let press = Press::Open(&back);
    let (title, filled) = match task {
        Ok(task) => (task.title.as_str(), Filled::read(visit, task).await),
        Err(failure) => (say!(t, "inbox.answers.action"), Err(failure.clone())),
    };
    let filled_in = filled.as_ref().ok();
    let about = filled_in.map(|filled| filled.about(visit, patient));
    let filled = visit.part(say!(t, "inbox.answers.subject"), filled, |filled| {
        filled.draw(t)
    })?;
    let dialog = html! {
        (Modal {
            title,
            description: about.as_deref().unwrap_or_default(),
            body: Some(html! { div class="or-filled" { (form.summary(t)) (filled) } }),
            close: Some(Control { label: say!(t, "common.close"), press }),
            footer: Some(html! {
                (Button {
                    label: say!(t, "common.close"),
                    variant: ButtonVariant::Ghost,
                    press,
                    closes: true,
                    ..Button::default()
                })
                @if about.is_some() { (mark_done(t, &id, ButtonVariant::default())) }
            }),
            width: ModalWidth::Reading,
            ..Modal::default()
        })
    };
    Ok(html! { (PostForm::new(t, form, &shown.address(), dialog)) })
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
