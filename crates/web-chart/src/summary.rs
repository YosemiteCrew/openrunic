//! The first section: what somebody reads in the half minute before a visit, in an order that never changes.

use maud::{Html, html};
use openrunic_api_clinical::problems::ProblemAnswer;
use openrunic_api_medications::statements::MedicationStatementAnswer;
use openrunic_api_patients::appointments::AppointmentAnswer;
use openrunic_app_core::{Answer, Visit, format};
use openrunic_i18n::{Language, say};
use openrunic_schema::Day;
use openrunic_ui::{Badge, Card};

use crate::chart::{NO_HISTORY, nothing};
use crate::record::{Record, Staff, inline, missing, time, today};
use crate::results::{self, Found};
use crate::visits::{self, Visited};
use crate::{medicines, problems, words};

pub(crate) fn panel(
    visit: &Visit,
    record: &Record,
    staff: &Staff,
    found: &Answer<Vec<Found>>,
) -> Html {
    let t = visit.t;
    if is_blank(record, found, today(visit)) {
        return nothing(t, &NO_HISTORY);
    }
    let card = |title, body| html! { (Card { title, body, ..Card::default() }) };
    html! {
        div class="or-chart-summary" {
            (Card {
                overline: say!(t, "chart.summary.today"),
                class: "or-chart-strip",
                body: of_today(visit, record),
                ..Card::default()
            })
            div class="or-chart-grid" {
                div class="or-chart-grid__column" {
                    (card(say!(t, "chart.summary.recentVisits"), match &record.visits {
                        Ok(visited) => visits::recent(t, record, staff, visited),
                        Err(failure) => missing(t, failure, say!(t, "chart.subject.visits")),
                    }))
                    (card(say!(t, "chart.summary.recentResults"), match found {
                        Ok(found) => results::recent(t, found),
                        Err(failure) => missing(t, failure, say!(t, "chart.subject.results")),
                    }))
                }
                div class="or-chart-grid__column" {
                    (card(say!(t, "chart.summary.activeProblems"), match &record.problems {
                        Ok(known) => active_problems(t, known),
                        Err(failure) => missing(t, failure, say!(t, "chart.subject.problems")),
                    }))
                    (card(say!(t, "chart.medications.title"), match &record.medicines {
                        Ok(known) => active_medicines(t, known),
                        Err(failure) => missing(t, failure, say!(t, "chart.subject.medications")),
                    }))
                }
            }
        }
    }
}

/// Whether nothing at all is known, and nobody expects them today. It takes every list to say so: one that did not come
/// may have something in it.
fn is_blank(record: &Record, found: &Answer<Vec<Found>>, today: Day) -> bool {
    fn is_empty<T>(rows: &Answer<Vec<T>>) -> bool {
        rows.as_ref().is_ok_and(Vec::is_empty)
    }
    let booked = record.appointments.as_ref();
    booked.is_ok_and(|booked| booked.iter().all(|one| one.start.day() != today))
        && is_empty(&record.visits)
        && is_empty(&record.problems)
        && is_empty(&record.medicines)
        && is_empty(&record.allergies)
        && is_empty(found)
}

/// Everything that is planned for today, and whoever came without an appointment. When it is nothing, it says when they
/// were here last.
fn of_today(visit: &Visit, record: &Record) -> Html {
    let t = visit.t;
    let today = today(visit);
    let booked = record.appointments.as_deref().unwrap_or_default();
    let booked = booked.iter().filter(|one| one.start.day() == today);
    let booked: Vec<_> = booked.collect();
    let visited = record.visits.as_deref().unwrap_or_default().iter();
    let visited = visited.filter(|one| one.day() == today && one.took_place());
    let visited: Vec<_> = visited.collect();
    let is_booked = |one: &&&Visited| {
        booked
            .iter()
            .any(|appointment| Some(appointment.id) == one.encounter.appointment_id)
    };
    let nobody_is_expected = booked.is_empty() && visited.is_empty();
    if let (true, Ok(_), Ok(visits)) = (nobody_is_expected, &record.appointments, &record.visits) {
        let last = visits::last(visits, today);
        let last = last.map_or_else(
            || say!(t, "chart.summary.never").to_owned(),
            |day| format::date(t, day),
        );
        return html! {
            p class="or-body" { (say!(t, "chart.summary.noVisitToday", date = last)) }
        };
    }
    html! {
        @for appointment in &booked {
            @let came = visited.iter().find(|one| one.encounter.appointment_id == Some(appointment.id));
            (planned(t, appointment, came.copied()))
        }
        @for came in visited.iter().filter(|one| !is_booked(one)) {
            div class="or-chart-strip__row" {
                p class="or-body" {
                    (time(t, came.encounter.started_at)) ", "
                    (inline(came.kind(t, &record.appointments))) ", " (inline(came.reason(t)))
                }
                (note(t, came))
            }
        }
        @if let Err(failure) = &record.appointments {
            (missing(t, failure, say!(t, "chart.subject.appointments")))
        }
        @if let Err(failure) = &record.visits { (missing(t, failure, say!(t, "chart.subject.visits"))) }
    }
}

fn planned(t: Language, appointment: &AppointmentAnswer, came: Option<&Visited>) -> Html {
    let reason = visits::reason(t, appointment.reason_text.as_deref());
    html! {
        div class="or-chart-strip__row" {
            (Badge {
                label: t.text(words::appointment(appointment.status)),
                tone: words::appointment_tone(appointment.status),
                ..Badge::default()
            })
            p class="or-body" {
                (time(t, appointment.start)) ", " (inline(&appointment.kind.display)) ", " (inline(reason))
            }
            @if let Some(came) = came { (note(t, came)) }
        }
    }
}

fn note(t: Language, came: &Visited) -> Html {
    html! {
        @for note in &came.notes {
            a class="or-chart-strip__link" href=(visits::note(note.id)) { (say!(t, "chart.summary.openVisitNote")) }
        }
    }
}

fn active_problems(t: Language, known: &[ProblemAnswer]) -> Html {
    let active: Vec<_> = known
        .iter()
        .filter(|problem| problems::is_active(problem))
        .collect();
    html! {
        @if active.is_empty() {
            p class="or-body" {
                @if known.is_empty() {
                    (say!(t, "chart.summary.noProblems"))
                } @else {
                    (say!(t, "chart.summary.noActiveProblems"))
                }
            }
        } @else {
            ul class="or-chart-list" {
                @for problem in active {
                    li class="or-chart-item" {
                        p class="or-chart-item__title" { (problems::name(t, problem)) }
                        p class="or-caption or-chart-item__meta" {
                            span class="or-mono" { (problem.code) } " " (problems::about(t, problem))
                        }
                    }
                }
            }
        }
    }
}

fn active_medicines(t: Language, known: &[MedicationStatementAnswer]) -> Html {
    let active: Vec<_> = known
        .iter()
        .filter(|medicine| medicines::is_active(medicine))
        .collect();
    html! {
        @if active.is_empty() {
            p class="or-body" { (say!(t, "chart.summary.noMedications")) }
        } @else {
            ul class="or-chart-list" {
                @for medicine in active {
                    li class="or-chart-item" {
                        p class="or-chart-item__title" { (medicine.display) }
                        p class="or-caption or-chart-item__meta" { (medicines::directions(t, medicine)) }
                    }
                }
            }
        }
    }
}
