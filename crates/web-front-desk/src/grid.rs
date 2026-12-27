//! The grid of a day: a column for each clinician, a row for every ten minutes, and each visit in its place.

use std::ops::Range;

use jiff::{SignedDuration, Timestamp};
use maud::{Html, html};
use openrunic_api_patients::appointments::AppointmentAnswer;
use openrunic_i18n::{Language, say};
use openrunic_ui::{Badge, BadgeTone};
use uuid::Uuid;

use crate::clock::{self, later};
use crate::day::{ClinicDay, Column, name};
use crate::places;
use crate::states;

/// How many minutes a row is, and how many rows an hour is.
const MINUTES: i64 = 10;
const ROWS: i64 = 6;

/// A visit in its place.
struct Block<'a> {
    visit: &'a AppointmentAnswer,
    /// The rows that it covers.
    rows: Range<i64>,
    /// Which one it is of those that stand beside each other.
    lane: usize,
    lanes: usize,
    /// Whether the clinician has another visit at the same time.
    is_double_booked: bool,
}

/// `form` is the form that a visit sends when somebody chooses it.
pub(crate) fn grid(t: Language, day: &ClinicDay, selected: Option<Uuid>, form: &str) -> Html {
    let open = day.open();
    let hours = row(&open, open.end) / ROWS;
    html! {
        div class="or-sched" {
            // It can be scrolled, and a keyboard can only scroll what it can get to.
            section class="or-sched__scroll" id="day-grid" tabindex="0" aria-label=(say!(t, "schedule.grid.label")) {
                div class="or-sched__grid" {
                    div class="or-sched__corner" {
                        span class="or-overline" { (say!(t, "schedule.grid.timeColumn")) }
                    }
                    div class="or-sched__hours" {
                        @for hour in 0..hours {
                            @let at = later(open.start, SignedDuration::from_hours(hour));
                            div class={ "or-sched__hour " (places::rows(hour * ROWS, ROWS)) } {
                                span class="or-mono or-sched__hour-label" { (clock::written(t, at)) }
                            }
                        }
                        (now(t, day, &open, true))
                    }
                    @for column in day.columns() {
                        (head(t, &column))
                        div class="or-sched__column" {
                            @for hour in 0..hours {
                                div class={ "or-sched__rule " (places::rows(hour * ROWS, ROWS)) } aria-hidden="true" {}
                            }
                            @for block in blocks(&open, &column.visits) {
                                (draw(t, day, &column, &block, selected, form))
                            }
                            (now(t, day, &open, false))
                        }
                    }
                }
            }
        }
    }
}

/// The row in which this moment is. What is after the end belongs to the last one.
fn row(open: &Range<Timestamp>, at: Timestamp) -> i64 {
    (at.min(open.end) - open.start).as_mins() / MINUTES
}

fn head(t: Language, column: &Column<'_>) -> Html {
    let credential = column
        .clinician
        .and_then(|known| known.credential.as_deref());
    html! {
        div class="or-sched__column-head" {
            h2 class="or-sched__provider" { (name(t, column.clinician)) }
            p class="or-caption or-sched__provider-role" { (credential.unwrap_or_default()) }
        }
    }
}

/// The line that says how late it is. It goes through every column, and is read out once.
fn now(t: Language, day: &ClinicDay, open: &Range<Timestamp>, is_first: bool) -> Html {
    if !open.contains(&day.now) {
        return Html::default();
    }
    let minutes = (day.now - open.start).as_mins() % MINUTES;
    let place = format!(
        "{} {}",
        places::rows(row(open, day.now), 1),
        places::past(minutes)
    );
    html! {
        div class={ "or-sched__now " (place) } aria-hidden=[(!is_first).then_some("true")] {
            @if is_first {
                span class="or-mono or-sched__now-label" {
                    (say!(t, "schedule.grid.now", time = clock::written(t, day.now)))
                }
            }
        }
    }
}

/// When a lane is free again: from which time, and from which row.
type Free = (Timestamp, i64);

/// Visits that share time or a row with each other, and when each of their lanes is free again.
type Group<'a> = (Vec<Free>, Vec<Block<'a>>);

/// Puts the visits of a clinician into their places. Those at the same time stand beside each other. So do those that
/// share a row, because one would cover the other.
fn blocks<'a>(open: &Range<Timestamp>, visits: &[&'a AppointmentAnswer]) -> Vec<Block<'a>> {
    let overlap = |one: &AppointmentAnswer, other: &AppointmentAnswer| {
        one.id != other.id && one.start < other.end && other.start < one.end
    };
    let mut blocks: Vec<Block<'_>> = visits
        .iter()
        .map(|visit| {
            let from = row(open, *visit.start);
            Block {
                visit,
                // The shortest visit still has to be seen.
                rows: from..row(open, *visit.end).max(from + 1),
                lane: 0,
                lanes: 1,
                is_double_booked: visits.iter().any(|other| overlap(visit, other)),
            }
        })
        .collect();
    blocks.sort_by_key(|block| block.visit.start);

    // Visits that hang together, with the moment and the row at which each of their lanes is free again.
    let mut groups: Vec<Group<'_>> = Vec::new();
    for mut block in blocks {
        let is_free = |(end, row): &Free| *end <= *block.visit.start && *row <= block.rows.start;
        if !groups
            .last()
            .is_some_and(|(free, _)| !free.iter().all(is_free))
        {
            groups.push((Vec::new(), Vec::new()));
        }
        let Some((free, group)) = groups.last_mut() else {
            continue;
        };
        block.lane = free.iter().position(is_free).unwrap_or(free.len());
        let ends = (*block.visit.end, block.rows.end);
        match free.get_mut(block.lane) {
            Some(before) => *before = ends,
            None => free.push(ends),
        }
        group.push(block);
    }
    let settled = groups.into_iter().flat_map(|(free, group)| {
        let lanes = free.len();
        group.into_iter().map(move |block| Block { lanes, ..block })
    });
    settled.collect()
}

fn draw(
    t: Language,
    day: &ClinicDay,
    column: &Column<'_>,
    block: &Block<'_>,
    selected: Option<Uuid>,
    form: &str,
) -> Html {
    let visit = block.visit;
    let is_selected = selected == Some(visit.id);
    let who = day.who(t, visit, say!(t, "schedule.visit.unassignedSlot"));
    let start = clock::written(t, *visit.start);
    let end = clock::written(t, *visit.end);
    let status = t.text(states::label(visit.status));
    let double_booked = say!(t, "schedule.grid.doubleBooked");
    // All of it in one sentence. A short visit has only room for some of it.
    let mut says = vec![
        say!(t, "schedule.grid.timeRange", start = start, end = end),
        who.clone(),
        visit.kind.display.clone(),
        name(t, column.clinician),
        status.to_owned(),
    ];
    says.extend(block.is_double_booked.then(|| double_booked.to_owned()));
    let place = format!(
        "{} {} {}",
        places::rows(block.rows.start, block.rows.end - block.rows.start),
        places::lane(block.lane, block.lanes),
        places::hue(&visit.kind.code),
    );
    html! {
        button class={ "or-sched__block " (place) } id={ "visit-" (visit.id) }
            type="submit" form=(form) name="visit" value=(visit.id)
            aria-pressed=(is_selected) aria-label=(says.join(", "))
            data-selected[is_selected] data-done[states::is_over(visit.status)]
            data-double-booked[block.is_double_booked] {
            span class="or-sched__block-edge" aria-hidden="true" {}
            span class="or-sched__block-body" {
                span class="or-mono or-sched__block-time" { (start) }
                span class="or-sched__block-name" { (who) }
                span class="or-caption or-sched__block-type" { (visit.kind.display) }
                span class="or-sched__block-status" {
                    (Badge { label: status, tone: states::tone(visit.status), ..Badge::default() })
                    @if block.is_double_booked {
                        (Badge { label: double_booked, tone: BadgeTone::Danger, ..Badge::default() })
                    }
                }
            }
        }
    }
}
