//! The visits of a patient, each with the notes that were written about it.

use std::cmp::Reverse;
use std::collections::HashSet;

use maud::{Html, html};
use openrunic_api_clinical::encounters::EncounterAnswer;
use openrunic_api_clinical::notes::NoteAnswer;
use openrunic_api_patients::appointments::AppointmentAnswer;
use openrunic_app_core::{Answer, format};
use openrunic_database::tables::clinical::{EncounterStatus, NoteState};
use openrunic_i18n::{Language, Message, counted, message, say};
use openrunic_schema::Day;
use openrunic_ui::{Badge, BadgeTone, Card, Column, Table};
use uuid::Uuid;

use crate::record::{Record, Staff, inline};
use crate::words;

/// A visit, and what was written about it.
pub(crate) struct Visited {
    pub encounter: EncounterAnswer,
    /// The newest first. One that was written in error is not among them, because nobody should be sent to read it.
    pub notes: Vec<NoteAnswer>,
}

/// Puts the notes to their visits, the newest visit first, and says at how many visits the others were written. The API
/// only answers with visits at the sites of whoever is asking, and with every note. So those were somewhere else, and
/// nobody should read that there were none.
pub(crate) fn joined(
    mut encounters: Vec<EncounterAnswer>,
    mut notes: Vec<NoteAnswer>,
) -> (Vec<Visited>, usize) {
    encounters.sort_by_key(|encounter| Reverse(encounter.started_at));
    notes.sort_by_key(|note| Reverse(note.created_at));
    notes.retain(|note| note.state != NoteState::EnteredInError);
    let known: HashSet<Uuid> = encounters.iter().map(|encounter| encounter.id).collect();
    let elsewhere: HashSet<Uuid> = notes.iter().map(|note| note.encounter_id).collect();
    let elsewhere = elsewhere.difference(&known).count();
    let with_notes = |encounter: EncounterAnswer| {
        let notes = notes
            .iter()
            .filter(|note| note.encounter_id == encounter.id);
        let notes = notes.cloned().collect();
        Visited { encounter, notes }
    };
    (encounters.into_iter().map(with_notes).collect(), elsewhere)
}

/// That there were visits which whoever is looking cannot see, when there were any.
pub(crate) fn elsewhere(t: Language, record: &Record) -> Html {
    let count = record.visits_elsewhere;
    html! {
        @if count > 0 {
            p class="or-caption" {
                (counted!(t, "chart.visits.elsewhere.one", "chart.visits.elsewhere.other", count))
            }
        }
    }
}

impl Visited {
    pub fn day(&self) -> Day {
        self.encounter.started_at.day()
    }

    /// Whether somebody was seen. A visit that was called off, or written down by mistake, was none.
    pub fn took_place(&self) -> bool {
        !matches!(
            self.encounter.status,
            EncounterStatus::Cancelled | EncounterStatus::EnteredInError
        )
    }

    /// What kind of visit it was: what the appointment was for, or how they met when there was none.
    pub fn kind<'a>(
        &self,
        t: Language,
        appointments: &'a Answer<Vec<AppointmentAnswer>>,
    ) -> &'a str {
        let booked = appointments.iter().flatten();
        let booked = booked
            .filter(|appointment| Some(appointment.id) == self.encounter.appointment_id)
            .map(|appointment| appointment.kind.display.as_str());
        booked
            .into_iter()
            .next()
            .unwrap_or_else(|| t.text(words::met(self.encounter.class)))
    }

    /// Why they came, in the words of whoever booked it.
    pub fn reason(&self, t: Language) -> &str {
        reason(t, self.encounter.reason_text.as_deref())
    }
}

/// It stands in sentences as well, where "Not recorded" alone would be read as if it were said of the visit.
pub(crate) fn reason(t: Language, words: Option<&str>) -> &str {
    words.unwrap_or(say!(t, "chart.visits.noReason"))
}

/// How far a note is, as the chart tells it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Progress {
    Draft,
    Unsigned,
    /// Signed by its author, and still to be signed by a second person.
    CosignPending,
    Signed,
}

impl Progress {
    pub fn of(note: &NoteAnswer) -> Self {
        match note.state {
            NoteState::Signed | NoteState::Amended => {
                match note.cosigner_id.is_some() && note.cosigned_at.is_none() {
                    true => Self::CosignPending,
                    false => Self::Signed,
                }
            }
            NoteState::Unsigned => Self::Unsigned,
            NoteState::Draft | NoteState::AiDraftReview | NoteState::EnteredInError => Self::Draft,
        }
    }

    pub fn label(self) -> Message {
        match self {
            Self::Draft => message!("chart.noteState.draft"),
            Self::Unsigned => message!("chart.noteState.unsigned"),
            Self::CosignPending => message!("chart.noteState.cosignPending"),
            Self::Signed => message!("chart.noteState.signed"),
        }
    }

    /// Red for what still waits for a signature.
    fn tone(self) -> BadgeTone {
        match self {
            Self::Signed => BadgeTone::Success,
            Self::Unsigned | Self::CosignPending => BadgeTone::Danger,
            Self::Draft => BadgeTone::Neutral,
        }
    }
}

/// The page of a note. It belongs to another area, so this knows its address and nothing else about it.
pub(crate) fn note(id: Uuid) -> String {
    format!("/encounters/{id}")
}

/// The note that somebody most likely came for: that of today, or the newest that nobody has signed.
pub(crate) fn to_open(visits: &[Visited], today: Day) -> Option<&NoteAnswer> {
    let of_today = visits.iter().filter(|visited| visited.day() == today);
    let mut of_today = of_today.flat_map(|visited| &visited.notes);
    of_today
        .next()
        .or_else(|| unsigned(visits).next().map(|(_, note)| note))
}

/// The notes that nobody has signed, each with its visit, the newest visit first.
pub(crate) fn unsigned(visits: &[Visited]) -> impl Iterator<Item = (&Visited, &NoteAnswer)> {
    let notes = visits
        .iter()
        .flat_map(|visited| visited.notes.iter().map(move |note| (visited, note)));
    notes.filter(|(_, note)| Progress::of(note) == Progress::Unsigned)
}

/// The day of the last visit before today.
pub(crate) fn last(visits: &[Visited], today: Day) -> Option<Day> {
    let been = visits.iter().filter(|visited| visited.took_place());
    been.map(Visited::day).find(|day| *day < today)
}

pub(crate) fn panel(t: Language, record: &Record, staff: &Staff, visits: &[Visited]) -> Html {
    let columns = [
        Column {
            header: say!(t, "chart.visits.column.date"),
            cell: &|visited: &Visited| html! { (format::date(t, visited.day())) },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.visits.column.type"),
            cell: &|visited| {
                html! {
                    (visited.kind(t, &record.appointments))
                    @if let Some(status) = words::visit(visited.encounter.status) {
                        span class="or-caption or-chart-cell__sub" { (t.text(status)) }
                    }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.visits.column.provider"),
            cell: &|visited| html! { (staff.name(t, visited.encounter.provider_id)) },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.visits.column.reason"),
            cell: &|visited| html! { span class="or-chart-cell__text" { (visited.reason(t)) } },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.visits.column.note"),
            cell: &|visited| {
                html! {
                    @for note in &visited.notes {
                        @let progress = Progress::of(note);
                        (Badge { label: t.text(progress.label()), tone: progress.tone(), ..Badge::default() })
                    }
                    @if visited.notes.is_empty() {
                        (Badge { label: say!(t, "chart.visits.noNote"), ..Badge::default() })
                    }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.visits.column.open"),
            cell: &|visited| {
                html! {
                    @for written in &visited.notes {
                        // The links look the same in every row, so each says for a screen reader which visit it is about.
                        a href=(note(written.id))
                            aria-label=(say!(t, "chart.visits.openNoteFrom", date = format::date(t, visited.day()))) {
                            (say!(t, "chart.visits.openNote"))
                        }
                    }
                    @if visited.notes.is_empty() {
                        span class="or-caption" { (say!(t, "chart.visits.nothingToOpen")) }
                    }
                }
            },
            ..Column::default()
        },
    ];
    html! {
        (Card {
            title: say!(t, "chart.visits.title"),
            body: html! {
                @if !visits.is_empty() {
                    (Table {
                        caption: say!(t, "chart.visits.caption"),
                        id: "visits",
                        rows: visits,
                        row_id: &|visited| format!("visit-{}", visited.encounter.id),
                        columns: &columns,
                    })
                }
                (elsewhere(t, record))
            },
            ..Card::default()
        })
    }
}

/// Up to three visits on the summary.
pub(crate) fn recent(t: Language, record: &Record, staff: &Staff, visits: &[Visited]) -> Html {
    let been = visits.iter().filter(|visited| visited.took_place());
    let recent: Vec<_> = been.take(3).collect();
    html! {
        @if recent.is_empty() {
            @if record.visits_elsewhere == 0 {
                p class="or-body" { (say!(t, "chart.summary.noVisits")) }
            } @else {
                (elsewhere(t, record))
            }
        } @else {
            ul class="or-chart-list" {
                @for visited in recent {
                    li class="or-chart-item" {
                        p class="or-chart-item__title" {
                            (format::date(t, visited.day())) ", "
                            (inline(visited.kind(t, &record.appointments)))
                        }
                        p class="or-caption or-chart-item__meta" {
                            (staff.name(t, visited.encounter.provider_id)) ", " (inline(visited.reason(t)))
                        }
                        div class="or-chart-item__row" { (written(t, visited)) }
                    }
                }
            }
        }
    }
}

/// How far the notes of a visit are, with a link to each.
fn written(t: Language, visited: &Visited) -> Html {
    html! {
        @for written in &visited.notes {
            @let progress = Progress::of(written);
            @let tone = if progress == Progress::Signed { BadgeTone::Success } else { BadgeTone::Neutral };
            (Badge { label: t.text(progress.label()), tone, ..Badge::default() })
            a href=(note(written.id)) { (say!(t, "chart.visits.openNote")) }
        }
        @if visited.notes.is_empty() {
            (Badge { label: say!(t, "chart.visits.noNote"), ..Badge::default() })
        }
    }
}
