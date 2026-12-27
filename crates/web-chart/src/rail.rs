//! The rail beside everything that is about one patient: who they are, and the facts that nobody may overlook.

use maud::{Html, html};
use openrunic_api_clinical::allergies::AllergyAnswer;
use openrunic_api_clinical::problems::ProblemAnswer;
use openrunic_api_medications::statements::MedicationStatementAnswer;
use openrunic_api_patients::appointments::AppointmentAnswer;
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_api_payments::statements::StatementAnswer;
use openrunic_app_core::format::{self, Money};
use openrunic_app_core::{Answer, Visit};
use openrunic_database::tables::financial::StatementStatus;
use openrunic_database::tables::registration::SensitivityClass;
use openrunic_database::tables::scheduling::AppointmentStatus;
use openrunic_i18n::{Language, counted, say};
use openrunic_schema::Day;
use openrunic_ui::{Badge, BadgeTone, Card, Tag};
use uuid::Uuid;

use crate::allergies;
use crate::chart::{Tab, at};
use crate::medicines;
use crate::problems;
use crate::record::{Record, inline, missing, today};
use crate::visits;
use crate::words;

/// How many names of a list stand in the rail before it says how many more there are.
const NAMES: usize = 3;

/// The rail beside every page that is about one patient: a note, an order, the chart itself. It asks for everything on it
/// by itself, so that no page stands beside other facts than the chart.
///
/// The rules for it are in [`STYLES`](crate::STYLES).
///
/// # Errors
///
/// When there is no such patient, or not for whoever asks. A list that does not come says so in its place.
pub async fn rail(visit: &Visit, patient: Uuid) -> Answer<Html> {
    let record = Record::read(visit, patient).await?;
    Ok(beside(visit, &record))
}

/// The rail, for a page that has read the record already.
pub(crate) fn beside(visit: &Visit, record: &Record) -> Html {
    let t = visit.t;
    let today = today(visit);
    let patient = &record.patient;
    let section = |tab, title: &str, body: Html| {
        html! {
            section class="or-rail__section" aria-label=(title) {
                a class="or-rail__heading" href=(at(patient.id, tab)) {
                    span class="or-overline" { (title) }
                }
                (body)
            }
        }
    };
    let body = html! {
        (identity(t, patient, today))
        (flags(t, patient))
        (section(Tab::Allergies, say!(t, "chart.section.allergies"), match &record.allergies {
            Ok(known) => allergy_list(t, known),
            Err(failure) => missing(t, failure, say!(t, "chart.subject.allergies")),
        }))
        (section(Tab::Problems, say!(t, "chart.section.problems"), match &record.problems {
            Ok(known) => problem_list(t, known),
            Err(failure) => missing(t, failure, say!(t, "chart.subject.problems")),
        }))
        (section(Tab::Medications, say!(t, "chart.section.medications"), match &record.medicines {
            Ok(known) => medicine_list(t, known),
            Err(failure) => missing(t, failure, say!(t, "chart.subject.medications")),
        }))
        (documentation(visit, record).map_or_else(Html::default, |body| {
            section(Tab::Visits, say!(t, "chart.section.documentation"), body)
        }))
        (section(Tab::Visits, say!(t, "chart.section.appointments"), appointments(visit, record)))
        @if let Some(statements) = &record.statements {
            (section(Tab::Summary, say!(t, "chart.section.balance"), match statements {
                Ok(statements) => balance(t, statements),
                Err(failure) => missing(t, failure, say!(t, "chart.subject.balance")),
            }))
        }
    };
    html! {
        (Card {
            class: "or-rail",
            label: &say!(t, "chart.rail.label", name = patient.name.full()),
            body,
            ..Card::default()
        })
    }
}

fn identity(t: Language, patient: &PatientAnswer, today: Day) -> Html {
    let name = &patient.name;
    let died = patient.deceased_at.map(|at| at.day());
    let legal = (name.called() != name.given).then(|| {
        say!(
            t,
            "chart.rail.identity.legalName",
            name = name.given.as_str()
        )
    });
    let also = legal.into_iter().chain(patient.pronouns.clone());
    let also: Vec<_> = also.filter(|words| !words.is_empty()).collect();
    html! {
        div class={ "or-rail__identity" @if died.is_some() { " or-rail__identity--deceased" } } {
            span class="or-rail__avatar" aria-hidden="true" { (name.initials()) }
            div class="or-rail__identity-text" {
                p class="or-rail__name" { (name.full()) }
                @if !also.is_empty() { p class="or-caption or-rail__meta" { (also.join(", ")) } }
                p class="or-caption or-rail__meta" {
                    (say!(
                        t,
                        "chart.rail.identity.demographics",
                        // Nobody grows older after they have died.
                        age = format::age(t, patient.birth_date, died.unwrap_or(today)),
                        birthDate = format::date(t, patient.birth_date),
                        sex = t.text(words::sex(patient.sex_at_birth)),
                    ))
                }
                p class="or-caption or-rail__meta" {
                    (say!(t, "chart.rail.identity.mrn")) " "
                    span class="or-mono" { (format::mrn(&patient.mrn)) }
                }
                @if let Some(died) = died {
                    p class="or-small or-rail__deceased" {
                        (say!(t, "chart.rail.identity.deceased", date = format::date(t, died)))
                    }
                }
            }
        }
    }
}

/// What to know before talking to them. Only what applies is there.
fn flags(t: Language, patient: &PatientAnswer) -> Html {
    let language = patient.language_code.as_str();
    let speaks_english = language.split(['-', '_']).next() == Some("en");
    let interpreter =
        (!speaks_english).then(|| say!(t, "chart.rail.flags.interpreter", language = language));
    let privacy = (patient.sensitivity_class != SensitivityClass::Normal).then(|| {
        let level = t.text(words::sensitivity(patient.sensitivity_class));
        say!(t, "chart.rail.flags.privacy", level = level)
    });
    let portal = patient
        .portal_enabled
        .then(|| say!(t, "chart.rail.flags.portal").to_owned());
    let flags: Vec<_> = interpreter
        .into_iter()
        .chain(privacy)
        .chain(portal)
        .collect();
    html! {
        @if !flags.is_empty() {
            ul class="or-rail__flags" {
                @for flag in &flags { li { (Tag { label: flag, ..Tag::default() }) } }
            }
        }
    }
}

/// All of them: the one that is left out is the one that matters.
fn allergy_list(t: Language, known: &[AllergyAnswer]) -> Html {
    let active = allergies::active(known);
    html! {
        @if known.is_empty() {
            div class="or-rail__prompt" {
                (Badge { label: say!(t, "chart.rail.allergies.notRecorded"), tone: BadgeTone::Danger, ..Badge::default() })
                p class="or-caption or-rail__prompt-text" { (say!(t, "chart.rail.allergies.prompt")) }
            }
        } @else if active.is_empty() {
            p class="or-small or-rail__line" { (say!(t, "chart.rail.allergies.noneActive")) }
        } @else {
            ul class="or-rail__allergy-list" {
                @for allergy in active {
                    li class="or-rail__allergy" {
                        (allergies::badge(t, allergy))
                        p class="or-caption or-rail__reaction" {
                            (t.text(words::allergy_category(allergy.category))) ", " (allergies::reaction(t, allergy))
                        }
                    }
                }
            }
        }
    }
}

fn problem_list(t: Language, known: &[ProblemAnswer]) -> Html {
    let active: Vec<_> = known
        .iter()
        .filter(|problem| problems::is_active(problem))
        .collect();
    let more = active.len().saturating_sub(NAMES);
    html! {
        @if active.is_empty() {
            p class="or-small or-rail__line" {
                @if known.is_empty() {
                    (say!(t, "chart.rail.problems.none"))
                } @else {
                    (say!(t, "chart.rail.problems.noneActive"))
                }
            }
        } @else {
            ul class="or-rail__list" {
                @for problem in active.iter().take(NAMES) {
                    li class="or-small or-rail__line" { (problems::name(t, problem)) }
                }
                @if more > 0 {
                    li class="or-caption or-rail__meta" {
                        (say!(t, "chart.rail.problems.more", count = t.number(more as u64)))
                    }
                }
            }
        }
    }
}

fn medicine_list(t: Language, known: &[MedicationStatementAnswer]) -> Html {
    let active: Vec<_> = known
        .iter()
        .filter(|medicine| medicines::is_active(medicine))
        .collect();
    html! {
        p class="or-small or-rail__line" {
            @if active.is_empty() {
                (say!(t, "chart.rail.medications.none"))
            } @else {
                (counted!(
                    t,
                    "chart.rail.medications.count.one",
                    "chart.rail.medications.count.other",
                    active.len() as u64,
                ))
            }
        }
        @if !active.is_empty() {
            ul class="or-rail__list" {
                @for medicine in active.iter().take(NAMES) {
                    li class="or-caption or-rail__meta" { (medicine.display) }
                }
            }
        }
    }
}

/// The notes that wait for a signature, or nothing when none does.
fn documentation(visit: &Visit, record: &Record) -> Option<Html> {
    let t = visit.t;
    let unsigned: Vec<_> = visits::unsigned(record.visits.as_ref().ok()?).collect();
    let newest = unsigned.first()?;
    let day = format::recent_date(t, newest.created_at.day(), visit.now);
    Some(html! {
        p class="or-small or-rail__line" {
            (counted!(
                t,
                "chart.rail.documentation.unsigned.one",
                "chart.rail.documentation.unsigned.other",
                unsigned.len() as u64,
            ))
        }
        a class="or-rail__link" href=(visits::note(newest.id)) {
            (say!(t, "chart.rail.documentation.openNote", date = day))
        }
    })
}

/// The next appointment, and when they were here last.
fn appointments(visit: &Visit, record: &Record) -> Html {
    let t = visit.t;
    let next = |booked: &[AppointmentAnswer]| {
        let is_to_come = |appointment: &&AppointmentAnswer| {
            *appointment.start >= visit.now
                && matches!(
                    appointment.status,
                    AppointmentStatus::Booked
                        | AppointmentStatus::Pending
                        | AppointmentStatus::Proposed
                )
        };
        booked.iter().find(is_to_come).map_or_else(
            || say!(t, "chart.rail.appointments.none").to_owned(),
            |next| {
                say!(
                    t,
                    "chart.rail.appointments.next",
                    when = format::moment(t, *next.start),
                    type = inline(&next.kind.display)
                )
            },
        )
    };
    html! {
        @match &record.appointments {
            Ok(booked) => p class="or-small or-rail__line" { (next(booked)) },
            Err(failure) => (missing(t, failure, say!(t, "chart.subject.appointments"))),
        }
        @match &record.visits {
            Ok(visits) => p class="or-caption or-rail__meta" {
                (say!(
                    t,
                    "chart.rail.appointments.lastVisit",
                    date = format::date(t, visits::last(visits, today(visit))),
                ))
            },
            Err(failure) => (missing(t, failure, say!(t, "chart.subject.visits"))),
        }
    }
}

/// What they owe, one amount for each currency.
fn balance(t: Language, statements: &[StatementAnswer]) -> Html {
    let owed = owed(statements);
    html! {
        @if owed.is_empty() {
            p class="or-small or-rail__line" { (say!(t, "chart.rail.balance.none")) }
        }
        @for (currency, cents) in owed {
            @let amount = Money::new(t, cents, currency);
            p class={ "or-rail__balance" @if cents > 0 { " or-rail__balance--due" } } {
                span class="or-mono or-rail__amount" { (amount) }
                span class="or-caption or-rail__meta" {
                    @if cents > 0 {
                        (say!(t, "chart.rail.balance.due"))
                    } @else if cents < 0 {
                        (say!(t, "chart.rail.balance.credit"))
                    } @else {
                        (say!(t, "chart.rail.balance.settled"))
                    }
                }
            }
        }
    }
}

/// What the statements add up to that have gone out to them, by currency. It is the rule of the patient portal, so the
/// desk and the patient see the same amount: a statement that was paid keeps its amount and does not count, one that
/// nobody has sent is not owed yet, and one below zero is money that they are to get back.
fn owed(statements: &[StatementAnswer]) -> Vec<(&str, i64)> {
    let mut owed: Vec<(&str, i64)> = Vec::new();
    for statement in statements {
        let cents = i64::from(statement.balance_cents);
        let counts = match statement.status {
            StatementStatus::Sent => cents,
            StatementStatus::Paid => cents.min(0),
            _ => continue,
        };
        match owed
            .iter_mut()
            .find(|(currency, _)| *currency == statement.currency)
        {
            Some((_, sum)) => *sum += counts,
            None => owed.push((&statement.currency, counts)),
        }
    }
    owed
}
