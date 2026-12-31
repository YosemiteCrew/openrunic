//! The flow board: who is in the building, where they are, and how long they have been there.
//!
//! Everybody in the building works with the same board. So each step says what it was taken from, and when the visit is
//! not there any more, nothing is changed and the board is shown as it is now.

use std::collections::BTreeSet;

use maud::{Html, html};
use openrunic_api_patients::appointments::{AppointmentAnswer, AppointmentChange};
use openrunic_api_patients::path;
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_app_core::{
    Answer, Asked, Change, Command, Form, Message, Mistakes, Page, PostForm, Reply, Undo, Visit,
    address, field, format,
};
use openrunic_database::tables::scheduling::AppointmentStatus;
use openrunic_i18n::{self as i18n, Language, counted, message, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, Choice, EmptyState, Icon, Input, Press, Select,
    Size, Switch, Tag,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::clock;
use crate::day::{ClinicDay, Shown};
use crate::refused;
use crate::schedule::{SCHEDULE, clinicians, sites};
use crate::states::{self, Wait};

/// The address of the board.
pub(crate) const BOARD: &str = "/schedule/flow-board";

/// The id of the form with the filters, and the beginning of the ids in it.
const FILTERS: &str = "filters";

/// The id of the list of rooms that are in use, for the fields to suggest.
const ROOMS: &str = "rooms";

/// What the address of the board says.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Board {
    facility: Option<Uuid>,
    provider: Option<Uuid>,
    room: Option<String>,
    /// Whether only those are shown who have waited for too long.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    delayed: bool,
}

/// One step of a visit, another room for it, or both at once.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Step {
    visit: Option<Uuid>,
    /// Where the visit was, and in which room, on the page that somebody saw.
    was: Option<AppointmentStatus>,
    had: Option<String>,
    /// Where it goes. Without that only the room changes.
    to: Option<AppointmentStatus>,
    /// What stands in the field for the room, which goes along with every button of the card.
    room: String,
    /// Whether it takes a room back that was assigned a moment ago.
    back: bool,
}

impl Step {
    /// The room that somebody has typed, when it is another one than the visit had.
    fn new_room(&self) -> Option<&str> {
        let (typed, had) = (self.room.trim(), self.had.as_deref().map(str::trim));
        (!typed.is_empty() && had != Some(typed)).then_some(typed)
    }
}

/// A column of the board.
struct Column {
    title: i18n::Message,
    statuses: &'static [AppointmentStatus],
}

const COLUMNS: [Column; 5] = [
    Column {
        title: message!("schedule.status.arrived"),
        statuses: &[AppointmentStatus::Arrived],
    },
    Column {
        title: message!("schedule.status.checkedIn"),
        statuses: &[AppointmentStatus::CheckedIn],
    },
    Column {
        title: message!("schedule.status.roomed"),
        statuses: &[AppointmentStatus::Roomed],
    },
    Column {
        title: message!("schedule.status.inProgress"),
        statuses: &[AppointmentStatus::InProgress],
    },
    Column {
        title: message!("schedule.status.checkedOut"),
        statuses: &[AppointmentStatus::CheckedOut, AppointmentStatus::Fulfilled],
    },
];

/// The address of the board of this site, with everybody on it.
pub(crate) fn of(facility: Option<Uuid>) -> String {
    let everybody = Board {
        facility,
        ..Board::default()
    };
    address(BOARD, &everybody)
}

/// The address of the day at the site that the board shows.
fn schedule(board: &Board) -> String {
    let there = Shown {
        facility: board.facility,
        ..Shown::default()
    };
    address(SCHEDULE, &there)
}

pub(crate) async fn show(visit: Visit, Asked(board): Asked<Board>) -> Answer {
    let day = read(&visit, &board).await;
    page(&visit, &board, day, None)
}

/// The board is about today.
async fn read(visit: &Visit, board: &Board) -> Answer<ClinicDay> {
    let shown = Shown {
        facility: board.facility,
        provider: board.provider,
        ..Shown::default()
    };
    ClinicDay::read(visit, &shown).await
}

pub(crate) async fn step(Asked(board): Asked<Board>, change: Change<Step>) -> Answer<Reply> {
    let t = change.t;
    let day = read(&change, &board).await?;
    let step = &change.values;
    let is_as_seen =
        |visit: &AppointmentAnswer| Some(visit.status) == step.was && visit.room == step.had;
    let done = match (day.visit(step.visit), planned(step)) {
        // The button was pressed twice, or the answer to the first press got lost. What was asked for is there.
        (Some(visit), Some(planned)) if is_done(visit, &planned) => Ok(visit.clone()),
        (Some(visit), Some(planned)) if is_as_seen(visit) => {
            let path = path::appointment(visit.id);
            change.patch::<AppointmentAnswer>(&path, &planned).await
        }
        // Without a new room there is nothing to change.
        (Some(visit), None) if is_as_seen(visit) => {
            return change.ask(page(&change, &board, Ok(day), None)?);
        }
        _ => Err(refused(say!(t, "schedule.visit.changed"))),
    };
    match done {
        Ok(visit) => change.done(address(BOARD, &board), says(t, &board, &day, step, &visit)),
        Err(mistakes) => {
            let page = page(&change, &board, Ok(day), Some((step, &mistakes)))?;
            change.again(&mistakes, page)
        }
    }
}

/// What a step changes: the state, the room, or both when somebody has typed a room and pressed the button of the next
/// column. A visit goes one column on or one column back, and nowhere else from here.
fn planned(step: &Step) -> Option<AppointmentChange> {
    let is_next = |from, to| states::next(from) == Some(to);
    let is_possible = match (step.was, step.to) {
        (Some(was), Some(to)) => is_next(was, to) || is_next(to, was),
        (_, to) => to.is_none() && step.new_room().is_some(),
    };
    is_possible.then(|| AppointmentChange {
        status: step.to,
        room: step.new_room().map(str::to_owned),
        ..AppointmentChange::default()
    })
}

/// Whether a visit is already what this would make of it.
fn is_done(visit: &AppointmentAnswer, planned: &AppointmentChange) -> bool {
    planned.status.is_none_or(|status| status == visit.status)
        && (planned.room.is_none() || planned.room == visit.room)
}

/// What the next page says about what was done, and how it is taken back.
fn says(
    t: Language,
    board: &Board,
    day: &ClinicDay,
    step: &Step,
    visit: &AppointmentAnswer,
) -> Message {
    let patient = day.patient(visit);
    let room = visit.room.as_deref().unwrap_or_default();
    let mut title = say!(t, "schedule.flowBoard.roomAssigned");
    let mut text = Vec::new();
    // What the visit was before, and whether this has just taken it back to that.
    let mut before = Vec::new();
    let mut is_undone = step.back;
    if let (Some(from), Some(to)) = (step.was, step.to) {
        title = t.text(states::label(to));
        text.push(moved(t, patient, from, to));
        before.push(("to", states::word(from)));
        is_undone = states::next(from) != Some(to);
    }
    if step.new_room().is_some() {
        text.push(roomed(t, patient, room, step.back));
        // Whoever had no room before cannot be put back into none: the board has no such step.
        if let Some(had) = &step.had {
            before.extend([("room", had.clone()), ("back", "true".to_owned())]);
        }
    }
    let can_be_undone = !is_undone && !before.is_empty();
    let now = [
        ("visit", visit.id.to_string()),
        ("was", states::word(visit.status)),
        ("had", room.to_owned()),
    ];
    let fields = now.into_iter().chain(before);
    Message {
        undo: can_be_undone.then(|| Undo {
            label: say!(t, "schedule.flowBoard.undo").to_owned(),
            address: address(BOARD, board),
            fields: fields
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
        }),
        ..Message::done(title, text.join(" "))
    }
}

fn moved(
    t: Language,
    patient: Option<&PatientAnswer>,
    from: AppointmentStatus,
    to: AppointmentStatus,
) -> String {
    let (left, entered) = (t.text(states::inline(from)), t.text(states::inline(to)));
    if states::next(from) != Some(to) {
        return say!(t, "schedule.flowBoard.movedBack", status = entered);
    }
    match patient {
        Some(patient) => say!(
            t,
            "schedule.flowBoard.moved",
            name = patient.name.full(),
            from = left,
            to = entered
        ),
        None => say!(
            t,
            "schedule.flowBoard.movedUnassigned",
            from = left,
            to = entered
        ),
    }
}

fn roomed(t: Language, patient: Option<&PatientAnswer>, room: &str, is_back: bool) -> String {
    let name = patient.map(|patient| patient.name.called());
    match (name, is_back) {
        (Some(name), false) => say!(
            t,
            "schedule.flowBoard.roomMessage",
            name = name,
            room = room
        ),
        (Some(name), true) => say!(
            t,
            "schedule.flowBoard.roomUndoMessage",
            name = name,
            room = room
        ),
        (None, false) => say!(t, "schedule.flowBoard.roomMessageUnassigned", room = room),
        (None, true) => say!(
            t,
            "schedule.flowBoard.roomUndoMessageUnassigned",
            room = room
        ),
    }
}

/// The rooms that are in use.
fn rooms(day: &ClinicDay) -> BTreeSet<&str> {
    let rooms = day.live().filter_map(|visit| visit.room.as_deref());
    rooms.collect()
}

/// `refused` is a step that could not be done, and why.
fn page(
    visit: &Visit,
    board: &Board,
    day: Answer<ClinicDay>,
    refused: Option<(&Step, &Mistakes)>,
) -> Answer {
    let t = visit.t;
    let read = day.as_ref().ok();
    // Nobody is in a room any more that is not in use. Its filter would show an empty board, and nothing to choose that
    // says why. It is not kept for later either, where it would hide everybody else from whoever puts somebody there.
    let is_in_use = |room: &String| read.is_none_or(|day| rooms(day).contains(room.as_str()));
    let board = &Board {
        room: board.room.clone().filter(is_in_use),
        ..board.clone()
    };
    let read_at = read.map(|_| clock::written(t, visit.now));
    let body = visit.part(say!(t, "schedule.flowBoard.subject"), day, |day| {
        let drawn = Drawn {
            t,
            board,
            day: &day,
            refused,
        };
        drawn.all()
    })?;
    // What is wrong with the room stands at its field. Anything else is about the whole board.
    let whole = refused.filter(|(_, mistakes)| !mistakes.are_in_fields());
    let whole = whole.map(|(step, mistakes)| Form::sent(step, mistakes).summary(t));
    Ok(Page {
        tab: say!(t, "schedule.flowBoard.page.title").to_owned(),
        description: say!(t, "schedule.flowBoard.description").to_owned(),
        // How old the board is. It does not read itself again while somebody looks at it.
        controls: read_at.map(|time| {
            html! {
                p class="or-small or-flow-sync" {
                    (say!(t, "schedule.flowBoard.lastRead")) " "
                    span class="or-mono" { (time) }
                }
            }
        }),
        actions: Some(html! {
            (Button {
                label: say!(t, "schedule.flowBoard.backToSchedule"),
                icon: Some(Icon::CalendarDays),
                variant: ButtonVariant::Secondary,
                press: Press::Open(&schedule(board)),
                ..Button::default()
            })
        }),
        commands: Some(commands(t, board)),
        ..Page::new(
            say!(t, "schedule.flowBoard.title"),
            html! { @if let Some(whole) = whole { (whole) } (body) },
        )
    })
}

fn commands(t: Language, board: &Board) -> Html {
    let delayed = Board {
        delayed: !board.delayed,
        ..board.clone()
    };
    let label = if board.delayed {
        say!(t, "schedule.flowBoard.command.showAll")
    } else {
        say!(t, "schedule.flowBoard.command.showDelayed")
    };
    html! {
        (Command {
            words: say!(t, "schedule.flowBoard.command.delayed.keywords"),
            ..Command::new("delayed-only", Icon::Timer, label, Press::Open(&address(BOARD, &delayed)))
        })
        (Command {
            words: say!(t, "schedule.flowBoard.command.clearFilters.keywords"),
            ..Command::new(
                "clear-filters",
                Icon::FilterX,
                say!(t, "schedule.flowBoard.command.clearFilters"),
                Press::Open(&of(board.facility)),
            )
        })
        (Command {
            words: say!(t, "schedule.flowBoard.command.refresh.keywords"),
            ..Command::new(
                "refresh",
                Icon::RotateCcw,
                say!(t, "schedule.flowBoard.command.refresh"),
                Press::Open(&address(BOARD, board)),
            )
        })
    }
}

/// What the board is drawn from.
struct Drawn<'a> {
    t: Language,
    board: &'a Board,
    day: &'a ClinicDay,
    refused: Option<(&'a Step, &'a Mistakes)>,
}

/// Somebody on the board, and whether they have waited for long.
struct Place<'a> {
    visit: &'a AppointmentAnswer,
    wait: Wait,
}

impl Drawn<'_> {
    fn all(&self) -> Html {
        let rooms = rooms(self.day);
        let room = self.board.room.as_deref();
        let places: Vec<Place<'_>> = self
            .day
            .live()
            .filter(|visit| room.is_none_or(|room| visit.room.as_deref() == Some(room)))
            .map(|visit| Place {
                visit,
                wait: Wait::of(
                    visit.status,
                    visit.status_since.map(|since| self.day.now - *since),
                ),
            })
            .filter(|place| !self.board.delayed || place.wait != Wait::Fine)
            .collect();
        let columns = COLUMNS.map(|column| {
            let theirs = |place: &&Place<'_>| column.statuses.contains(&place.visit.status);
            let theirs: Vec<_> = places.iter().filter(theirs).collect();
            (column, theirs)
        });
        let is_empty = columns.iter().all(|(_, places)| places.is_empty());
        html! {
            (self.filters(&rooms))
            datalist id=(ROOMS) { @for room in &rooms { option value=(room) {} } }
            @if is_empty {
                (self.nobody())
            } @else {
                div class="or-flow-board" {
                    @for (column, places) in &columns { (self.column(column, places)) }
                }
            }
        }
    }

    /// An empty board says whether nobody is here, or nobody whom the filters let through.
    fn nobody(&self) -> Html {
        let (t, board) = (self.t, self.board);
        let is_filtered = self.day.provider.is_some() || board.room.is_some() || board.delayed;
        let (title, message, label, icon, leads) = if is_filtered {
            (
                say!(t, "schedule.flowBoard.empty.filteredTitle"),
                say!(t, "schedule.flowBoard.empty.filteredMessage"),
                say!(t, "schedule.flowBoard.command.clearFilters"),
                Icon::FilterX,
                of(board.facility),
            )
        } else {
            (
                say!(t, "schedule.flowBoard.empty.title"),
                say!(t, "schedule.flowBoard.empty.message"),
                say!(t, "schedule.flowBoard.goToSchedule"),
                Icon::CalendarDays,
                schedule(board),
            )
        };
        let press = Press::Open(&leads);
        html! {
            (EmptyState {
                title,
                message,
                icon: Some(Icon::Users),
                action: Some(html! { (Button { label, icon: Some(icon), press, ..Button::default() }) }),
            })
        }
    }

    fn filters(&self, rooms: &BTreeSet<&str>) -> Html {
        let t = self.t;
        let form = Form::new(self.board).named(FILTERS);
        let any = Choice::new("", say!(t, "schedule.filter.allRooms"));
        let rooms = rooms.iter().map(|room| Choice::new(*room, *room));
        html! {
            (Card {
                overline: say!(t, "schedule.flowBoard.filtersOverline"),
                title: say!(t, "schedule.flowBoard.filtersTitle"),
                body: html! {
                    form class="or-flow-filters" id=(FILTERS) method="get" action=(BOARD) data-live {
                        (sites(t, self.day, Select::default()))
                        (clinicians(t, self.day, Select::default()))
                        (Select {
                            label: say!(t, "schedule.filter.room"),
                            name: "room",
                            value: self.board.room.as_deref().unwrap_or_default(),
                            options: [any].into_iter().chain(rooms).collect(),
                            ..Select::default()
                        })
                        (Switch {
                            hint: say!(t, "schedule.flowBoard.delayedOnlyHint"),
                            ..field!(form.delayed).switch(say!(t, "schedule.flowBoard.delayedOnly"))
                        })
                        (Button {
                            label: say!(t, "schedule.filter.show"),
                            variant: ButtonVariant::Secondary,
                            alone: true,
                            ..Button::default()
                        })
                    }
                },
                ..Card::default()
            })
        }
    }

    fn column(&self, column: &Column, places: &[&Place<'_>]) -> Html {
        let t = self.t;
        let title = t.text(column.title);
        let count = places.len() as u64;
        let label = counted!(
            t,
            "schedule.flowBoard.columnLabelOne",
            "schedule.flowBoard.columnLabelOther",
            count,
            column = title,
        );
        let is_done = column
            .statuses
            .iter()
            .all(|status| states::is_over(*status));
        html! {
            section class="or-flow-column" aria-label=(label) data-done[is_done] {
                header class="or-flow-column__head" {
                    h3 class="or-flow-column__title" { (title) }
                    span class="or-mono or-flow-column__count" { (t.number(count)) }
                }
                @if places.is_empty() {
                    p class="or-caption or-flow-column__empty" {
                        (say!(t, "schedule.flowBoard.columnEmpty"))
                    }
                } @else {
                    ul class="or-flow-column__list" {
                        @for place in places {
                            li id={ "visit-" (place.visit.id) } { (self.card(place)) }
                        }
                    }
                }
            }
        }
    }

    fn card(&self, place: &Place<'_>) -> Html {
        let (t, visit) = (self.t, place.visit);
        let who = self
            .day
            .who(t, visit, say!(t, "schedule.flowCard.unassignedVisit"));
        // The clock of the API may be a little ahead of this one, and what was recorded a moment ago is not unknown.
        let since = |at: Option<Instant>| {
            let at = at.map(|at| (*at).min(self.day.now));
            format::elapsed(t, at, self.day.now)
        };
        let in_status = since(visit.status_since);
        let (tier, wait) = match place.wait {
            Wait::Fine => (None, None),
            Wait::Caution => {
                let words = say!(t, "schedule.flowCard.waiting", elapsed = in_status);
                (Some("caution"), Some((words, BadgeTone::Neutral)))
            }
            Wait::Delayed => {
                let words = say!(t, "schedule.flowCard.delayed", elapsed = in_status);
                (Some("delayed"), Some((words, BadgeTone::Danger)))
            }
        };
        let status = t.text(states::label(visit.status));
        html! {
            article class="or-flow-card" data-tier=[tier] data-done[states::is_over(visit.status)] {
                header class="or-flow-card__head" {
                    h4 class="or-flow-card__name" { (who) }
                    span class="or-mono or-flow-card__time" { (clock::written(t, *visit.start)) }
                }
                p class="or-caption or-flow-card__meta" {
                    @if let Some(patient) = self.day.patient(visit) {
                        span class="or-mono" { (format::mrn(&patient.mrn)) }
                        " · "
                    }
                    (visit.kind.display)
                }
                div class="or-flow-card__chips" {
                    (Badge { label: status, tone: states::tone(visit.status), ..Badge::default() })
                    @if let Some((words, tone)) = &wait {
                        (Badge { label: words, tone: *tone, ..Badge::default() })
                    }
                    (Tag {
                        label: visit.room.as_deref().unwrap_or(say!(t, "schedule.flowCard.noRoom")),
                        ..Tag::default()
                    })
                }
                dl class="or-flow-card__timers" {
                    div {
                        dt class="or-caption" { (say!(t, "schedule.flowCard.inThisStatus")) }
                        dd class="or-mono" { (in_status) }
                    }
                    div {
                        dt class="or-caption" { (say!(t, "schedule.flowCard.inTheBuilding")) }
                        dd class="or-mono" { (since(visit.checked_in_at)) }
                    }
                }
                (self.steps(visit, &who))
            }
        }
    }

    /// What can be done with a visit here: another room, and one column further.
    fn steps(&self, visit: &AppointmentAnswer, who: &str) -> Html {
        let t = self.t;
        let refused = self
            .refused
            .filter(|(sent, _)| sent.visit == Some(visit.id));
        // What was typed and refused stands in the field again. A room that was only sent along does not: somebody else
        // may have changed it since, and the next press would change it back.
        let typed = refused.and_then(|(sent, _)| sent.new_room());
        let step = Step {
            visit: Some(visit.id),
            was: Some(visit.status),
            had: visit.room.clone(),
            room: typed
                .or(visit.room.as_deref())
                .unwrap_or_default()
                .to_owned(),
            ..Step::default()
        };
        let id = format!("steps-{}", visit.id);
        let form = match refused {
            Some((_, mistakes)) if mistakes.are_in_fields() => Form::sent(&step, mistakes),
            _ => Form::new(&step),
        };
        let form = form.named(&id);
        let body = html! {
            (field!(form.visit).hidden())
            (field!(form.was).hidden())
            (field!(form.had).hidden())
            div class="or-flow-card__room" {
                // The API has no list of rooms. Those that are in use today are suggested, and any other can be typed.
                (Input {
                    label_hidden: true,
                    placeholder: say!(t, "schedule.filter.room"),
                    list: ROOMS,
                    ..field!(form.room).input(&say!(t, "schedule.flowCard.roomFor", name = who))
                })
                (Button {
                    label: say!(t, "schedule.flowCard.assign"),
                    name: &say!(t, "schedule.flowCard.assignFor", name = who),
                    size: Size::Small,
                    variant: ButtonVariant::Secondary,
                    ..Button::default()
                })
            }
            @if let Some(next) = states::next(visit.status) {
                (self.onwards(visit, next))
            } @else {
                span class="or-caption or-flow-card__done" { (say!(t, "schedule.flowCard.complete")) }
            }
        };
        html! {
            (PostForm {
                class: "or-flow-card__actions",
                ..PostForm::new(t, &form, &address(BOARD, self.board), body)
            })
        }
    }

    /// The button that takes a visit one column further.
    fn onwards(&self, visit: &AppointmentAnswer, next: AppointmentStatus) -> Html {
        let t = self.t;
        let status = t.text(states::inline(next));
        let name = match self.day.patient(visit) {
            Some(patient) => {
                let name = patient.name.called();
                say!(t, "schedule.flowCard.advance", name = name, status = status)
            }
            None => say!(t, "schedule.flowCard.advanceUnassigned", status = status),
        };
        html! {
            (Button {
                label: t.text(states::label(next)),
                name: &name,
                icon: Some(Icon::ArrowRight),
                size: Size::Small,
                press: Press::SubmitAs { name: "to", value: &states::word(next) },
                ..Button::default()
            })
        }
    }
}
