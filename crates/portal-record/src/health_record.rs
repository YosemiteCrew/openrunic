//! What the practice has written down about a patient, so that they can understand it.
//!
//! A term has the words beside it in which somebody has explained it. A value that was measured never stands alone: it has
//! its unit, what is usual, whether it is within that, and a way to ask about it. Nobody should be left with a number that
//! is out of its range and no way to find out what it means.

use maud::{Html, ToHtml, html};
use openrunic_api_portal::health_record::{
    AllergyAnswer, AllergySeverity, DocumentAnswer, HealthRecordAnswer, ImmunisationAnswer,
    MedicationAnswer, MedicationStatus, ProblemAnswer, ProblemStatus, RangeState, ResultAnswer,
};
use openrunic_api_portal::path;
use openrunic_app_core::{Answer, Asked, Page, Visit, format};
use openrunic_i18n::{Language, Number, say};
use openrunic_schema::Instant;
use openrunic_ui::{Badge, BadgeTone, Button, ButtonVariant, Card, EmptyState, Icon, Press};
use serde::Deserialize;
use uuid::Uuid;

use crate::MESSAGES;

pub(crate) const HEALTH_RECORD: &str = "/health-record";

/// Which of the results have what to do about them open.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Shown {
    ask: Vec<Uuid>,
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let t = visit.t;
    let record: HealthRecordAnswer = visit.get(path::HEALTH_RECORD).await?;
    let is_empty = record.results.is_empty()
        && record.problems.is_empty()
        && record.medications.is_empty()
        && record.allergies.is_empty()
        && record.immunisations.is_empty()
        && record.documents.is_empty();
    let body = if is_empty {
        html! {
            (EmptyState {
                title: say!(t, "portal.healthRecord.empty.title"),
                message: say!(t, "portal.healthRecord.empty.message"),
                icon: Some(Icon::HeartPulse),
                action: None,
            })
        }
    } else {
        html! {
            div class="portal-stack" { (parts(t, &record, &shown.ask)) }
        }
    };
    Ok(Page {
        description: say!(t, "portal.healthRecord.lede").into(),
        ..Page::new(say!(t, "portal.healthRecord.title"), body)
    })
}

fn parts(t: Language, record: &HealthRecordAnswer, open: &[Uuid]) -> Html {
    html! {
        (part(
            say!(t, "portal.healthRecord.results.overline"),
            say!(t, "portal.healthRecord.results.title"),
            say!(t, "portal.healthRecord.results.none"),
            &record.results,
            |result| measured(t, result, open),
        ))
        (part(
            say!(t, "portal.healthRecord.problems.overline"),
            say!(t, "portal.healthRecord.problems.title"),
            say!(t, "portal.healthRecord.problems.none"),
            &record.problems,
            |problem| condition(t, problem),
        ))
        (part(
            say!(t, "portal.healthRecord.medications.overline"),
            say!(t, "portal.healthRecord.medications.title"),
            say!(t, "portal.healthRecord.medications.none"),
            &record.medications,
            |medication| medicine(t, medication),
        ))
        (part(
            say!(t, "portal.healthRecord.allergies.overline"),
            say!(t, "portal.healthRecord.allergies.title"),
            say!(t, "portal.healthRecord.allergies.none"),
            &record.allergies,
            |allergy| to_avoid(t, allergy),
        ))
        (part(
            say!(t, "portal.healthRecord.immunisations.overline"),
            say!(t, "portal.healthRecord.immunisations.title"),
            say!(t, "portal.healthRecord.immunisations.none"),
            &record.immunisations,
            |immunisation| vaccine(t, immunisation),
        ))
        (part(
            say!(t, "portal.healthRecord.documents.overline"),
            say!(t, "portal.healthRecord.documents.title"),
            say!(t, "portal.healthRecord.documents.none"),
            &record.documents,
            |document| file(t, document),
        ))
    }
}

/// A part of the record. Where nothing is recorded it says that, because a part that is missing would look as if it had not
/// come.
fn part<T>(overline: &str, title: &str, none: &str, rows: &[T], row: impl Fn(&T) -> Html) -> Html {
    html! {
        (Card {
            overline,
            title,
            body: html! {
                @if rows.is_empty() {
                    p class="or-body" { (none) }
                } @else {
                    ul class="portal-inline-list" {
                        @for one in rows { li class="portal-record" { (row(one)) } }
                    }
                }
            },
            ..Card::default()
        })
    }
}

/// A value that was measured. What to do about it opens below it, and the address says for which results it is open.
fn measured(t: Language, result: &ResultAnswer, open: &[Uuid]) -> Html {
    let (tone, range) = match result.range {
        RangeState::InRange => (
            BadgeTone::Success,
            say!(t, "portal.healthRecord.results.range.inRange"),
        ),
        RangeState::OutOfRange => (
            BadgeTone::Danger,
            say!(t, "portal.healthRecord.results.range.outOfRange"),
        ),
        RangeState::Unknown => (
            BadgeTone::Neutral,
            say!(t, "portal.healthRecord.results.range.unknown"),
        ),
    };
    let usual = if result.reference_range.is_empty() {
        say!(t, "portal.healthRecord.results.noRange").to_owned()
    } else {
        let range = &result.reference_range;
        say!(t, "portal.healthRecord.results.usualRange", range = range)
    };
    html! {
        (head(
            term(&result.name, None, result.plain.as_deref()),
            Some(Badge { label: range, tone, ..Badge::default() }.to_html()),
        ))
        p class="portal-record__reading" {
            (reading(t, result.value, result.written.as_deref(), &result.unit))
            " "
            span class="portal-record__meta" { (usual) }
        }
        p class="portal-record__meta" {
            (say!(t, "portal.healthRecord.results.takenOn", date = day(t, result.taken_on)))
        }
        (asking(t, result.id, open))
    }
}

/// The way to ask about a result. What to do comes before the box to write in, because that is what somebody wants to know
/// first who has read a number they did not expect.
fn asking(t: Language, result: Uuid, open: &[Uuid]) -> Html {
    let is_open = open.contains(&result);
    let id = result.to_string();
    let button = format!("result-{result}");
    // It names what it has opened, and nothing before that.
    let panel = if is_open {
        format!("{button}-ask")
    } else {
        String::new()
    };
    // A closed one opens with its own number. An open one leaves it out, and that closes it.
    let press = if is_open {
        Press::Submit
    } else {
        Press::SubmitAs {
            name: "ask",
            value: &id,
        }
    };
    html! {
        form class="portal-actions" method="get" action={ (HEALTH_RECORD) "#" (button) } {
            @for other in open.iter().filter(|other| **other != result) {
                input type="hidden" name="ask" value=(other);
            }
            (Button {
                label: say!(t, "portal.healthRecord.results.ask"),
                variant: ButtonVariant::Secondary,
                icon: Some(Icon::CircleHelp),
                id: &button,
                press,
                expanded: Some(is_open),
                controls: &panel,
                ..Button::default()
            })
        }
        @if is_open {
            div class="portal-explainer" id=(panel) {
                p class="portal-explainer__title" {
                    (say!(t, "portal.healthRecord.results.explainer.title"))
                }
                p class="or-small" { (say!(t, "portal.healthRecord.results.explainer.body")) }
                div class="portal-actions" {
                    (Button {
                        label: say!(t, "portal.healthRecord.results.explainer.action"),
                        icon: Some(Icon::MessageSquare),
                        press: Press::Open(MESSAGES),
                        ..Button::default()
                    })
                }
            }
        }
    }
}

fn condition(t: Language, problem: &ProblemAnswer) -> Html {
    let status = match problem.status {
        ProblemStatus::Active => say!(t, "portal.healthRecord.problems.status.active"),
        ProblemStatus::Recurrence => say!(t, "portal.healthRecord.problems.status.recurrence"),
        ProblemStatus::Relapse => say!(t, "portal.healthRecord.problems.status.relapse"),
        ProblemStatus::Inactive => say!(t, "portal.healthRecord.problems.status.inactive"),
        ProblemStatus::Remission => say!(t, "portal.healthRecord.problems.status.remission"),
        ProblemStatus::Resolved => say!(t, "portal.healthRecord.problems.status.resolved"),
    };
    html! {
        (head(
            term(&problem.term, Some(&problem.code), problem.plain.as_deref()),
            Some(html! {
                (Badge { label: status, ..Badge::default() })
                @if !problem.is_confirmed {
                    " "
                    (Badge {
                        label: say!(t, "portal.healthRecord.problems.notConfirmed"),
                        ..Badge::default()
                    })
                }
            }),
        ))
        p class="portal-record__meta" {
            (say!(t, "portal.healthRecord.problems.recordedOn", date = day(t, problem.recorded_on)))
        }
    }
}

/// A medicine, and whether it is still to be taken. How to take it is only said of one that is, because somebody will do
/// what stands there. A strength without its unit, or a unit without a strength, is no dose, so neither is shown.
fn medicine(t: Language, medication: &MedicationAnswer) -> Html {
    let strength = medication.strength.zip(medication.unit.as_deref());
    let started = day(t, medication.started_on);
    let since = match &medication.prescribed_by {
        Some(clinician) => say!(
            t,
            "portal.healthRecord.medications.prescribedBy",
            clinician = clinician,
            date = started
        ),
        None => say!(
            t,
            "portal.healthRecord.medications.startedOn",
            date = started
        ),
    };
    let (status, tone) = match medication.status {
        MedicationStatus::Active => (
            say!(t, "portal.healthRecord.medications.status.active"),
            BadgeTone::Success,
        ),
        MedicationStatus::Finished => (
            say!(t, "portal.healthRecord.medications.status.finished"),
            BadgeTone::Neutral,
        ),
        MedicationStatus::Stopped => (
            say!(t, "portal.healthRecord.medications.status.stopped"),
            BadgeTone::Danger,
        ),
        MedicationStatus::OnHold => (
            say!(t, "portal.healthRecord.medications.status.onHold"),
            BadgeTone::Neutral,
        ),
        MedicationStatus::Unknown => (
            say!(t, "portal.healthRecord.medications.status.unknown"),
            BadgeTone::Danger,
        ),
    };
    let is_over = matches!(
        medication.status,
        MedicationStatus::Finished | MedicationStatus::Stopped | MedicationStatus::OnHold
    );
    html! {
        (head(
            term(&medication.name, None, medication.plain.as_deref()),
            Some(html! {
                @if let Some((strength, unit)) = strength { (reading(t, strength, None, unit)) " " }
                (Badge { label: status, tone, ..Badge::default() })
            }),
        ))
        @if let (Some(instruction), false) = (&medication.instruction, is_over) {
            p class="or-body" { (instruction) }
        }
        p class="portal-record__meta" { (since) }
        @if let Some(last) = medication.ends_on {
            p class="portal-record__meta" {
                (say!(t, "portal.healthRecord.medications.endsOn", date = day(t, last.begins())))
            }
        }
    }
}

/// An allergy, and that it is over when it is. This stands under "What to avoid", so one without that would still be avoided.
fn to_avoid(t: Language, allergy: &AllergyAnswer) -> Html {
    let severity = allergy.severity.map(|severity| match severity {
        AllergySeverity::Mild => (
            BadgeTone::Neutral,
            say!(t, "portal.healthRecord.allergies.severity.mild"),
        ),
        AllergySeverity::Moderate => (
            BadgeTone::Neutral,
            say!(t, "portal.healthRecord.allergies.severity.moderate"),
        ),
        AllergySeverity::Severe => (
            BadgeTone::Danger,
            say!(t, "portal.healthRecord.allergies.severity.severe"),
        ),
    });
    html! {
        (head(
            term(&allergy.substance, None, allergy.plain.as_deref()),
            Some(html! {
                @if !allergy.is_current {
                    (Badge { label: say!(t, "portal.healthRecord.allergies.over"), ..Badge::default() })
                    " "
                }
                @if let Some((tone, label)) = severity { (Badge { label, tone, ..Badge::default() }) }
            }),
        ))
        @if let Some(reaction) = &allergy.reaction {
            p class="or-body" {
                (say!(t, "portal.healthRecord.allergies.reaction", reaction = reaction))
            }
        }
        p class="portal-record__meta" {
            (say!(t, "portal.healthRecord.allergies.recordedOn", date = day(t, allergy.recorded_on)))
        }
    }
}

/// A vaccine that was given. Its dose is a line of text and no badge: the unit is whatever somebody has typed, and a badge
/// does not break into two lines.
fn vaccine(t: Language, immunisation: &ImmunisationAnswer) -> Html {
    let dose = immunisation
        .dose_quantity
        .zip(immunisation.dose_unit.as_deref());
    let dose =
        dose.map(|(quantity, unit)| format!("{} {}", exact(t, quantity), format::unit(unit)));
    html! {
        (head(term(&immunisation.vaccine, None, immunisation.plain.as_deref()), None))
        @if let Some(dose) = dose {
            p class="portal-record__meta" {
                (say!(t, "portal.healthRecord.immunisations.dose", dose = dose))
            }
        }
        p class="portal-record__meta" {
            (say!(t, "portal.healthRecord.immunisations.givenOn", date = day(t, immunisation.given_on)))
        }
    }
}

fn file(t: Language, document: &DocumentAnswer) -> Html {
    let size = t.file_size(u64::try_from(document.byte_size).unwrap_or_default());
    let added = day(t, document.added_on);
    let kind = Badge {
        label: kind(t, &document.content_type),
        tone: BadgeTone::Ink,
        icon: Some(Icon::FileText),
        ..Badge::default()
    };
    html! {
        (head(term(&document.title, None, document.plain.as_deref()), Some(kind.to_html())))
        p class="portal-record__meta" {
            (say!(t, "portal.healthRecord.documents.addedOn", date = added, size = size))
        }
    }
}

/// What kind of file it is. One of a type that is not known here is a file: the name of a type says nothing to a patient.
fn kind(t: Language, content_type: &str) -> &'static str {
    let media_type = content_type.split(';').next().unwrap_or_default();
    let media_type = media_type.trim().to_ascii_lowercase();
    match media_type.as_str() {
        "application/pdf" => say!(t, "portal.healthRecord.documents.kind.pdf"),
        "application/msword"
        | "application/rtf"
        | "application/vnd.oasis.opendocument.text"
        | "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => {
            say!(t, "portal.healthRecord.documents.kind.document")
        }
        "application/vnd.ms-excel"
        | "application/vnd.oasis.opendocument.spreadsheet"
        | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => {
            say!(t, "portal.healthRecord.documents.kind.spreadsheet")
        }
        media_type if media_type.starts_with("image/") => {
            say!(t, "portal.healthRecord.documents.kind.image")
        }
        media_type if media_type.starts_with("text/") => {
            say!(t, "portal.healthRecord.documents.kind.text")
        }
        _ => say!(t, "portal.healthRecord.documents.kind.other"),
    }
}

/// The first line of a row: what it is, and beside it what somebody has to see at a glance. The space between the two is
/// for whoever reads the page without its look.
fn head(term: Html, beside: Option<Html>) -> Html {
    html! {
        div class="portal-record__head" {
            (term)
            @if let Some(beside) = beside { " " span class="portal-record__beside" { (beside) } }
        }
    }
}

/// What it is called on the record, and what that means. Without an explanation nothing takes its place: a guess about a
/// diagnosis is worse than the word alone.
fn term(clinical: &str, code: Option<&str>, plain: Option<&str>) -> Html {
    html! {
        span class="portal-term" {
            span class="portal-term__clinical" {
                (clinical)
                @if let Some(code) = code { ", " (code) }
            }
            @if let Some(plain) = plain {
                " " span class="portal-term__plain" { (plain) }
            }
        }
    }
}

/// A value with its unit. A line may break between the two and within the unit, which is as long as somebody has typed it,
/// but never within the number: half of it on the next line is another one. What was written beside the number stands there
/// as well, because "<20" is not 20.
fn reading(t: Language, value: f64, written: Option<&str>, unit: &str) -> Html {
    html! {
        span class="portal-record__value" {
            span class="portal-record__number" { (exact(t, value)) } " "
            @if let Some(written) = written { "(" (written) ") " }
            (format::unit(unit))
        }
    }
}

/// A value with every digit it has. A strength of 0.0625 is not one of 0.063.
fn exact(t: Language, value: f64) -> String {
    let number = Number::try_from(value);
    number.map_or_else(|_| value.to_string(), |number| t.exact_number(number))
}

fn day(t: Language, at: Instant) -> String {
    t.long_date(*at.day())
}
