//! The appointments of a patient, those to come and those that were.
//!
//! What the API cannot do has no button here: asking for an appointment, moving one and cancelling one. A button that
//! has to fail costs somebody who is ill the time in which they could have called.

use maud::{Html, html};
use openrunic_api_portal::appointments::{AppointmentAnswer, AppointmentsAnswer, VisitMode};
use openrunic_api_portal::path;
use openrunic_app_core::{Answer, Page, Visit};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Badge, Button, Card, EmptyState, HeadingLevel, Icon, Press};

use crate::words;

pub(crate) async fn show(visit: Visit) -> Answer {
    let t = visit.t;
    let all: AppointmentsAnswer = visit.get(path::APPOINTMENTS).await?;
    let body = if all.upcoming.is_empty() && all.past.is_empty() {
        html! {
            (EmptyState {
                title: say!(t, "portal.appointments.empty.title"),
                message: say!(t, "portal.home.appointment.noneMessage"),
                icon: Some(Icon::Calendar),
                action: None,
            })
        }
    } else {
        html! {
            div class="portal-stack" {
                section class="portal-section" aria-label=(say!(t, "portal.appointments.upcoming.label")) {
                    h2 class="or-h2 portal-section__heading" {
                        (say!(t, "portal.appointments.upcoming.heading"))
                    }
                    @if all.upcoming.is_empty() {
                        p class="or-body" { (say!(t, "portal.appointments.upcoming.none")) }
                    }
                    @for appointment in &all.upcoming { (to_come(t, appointment)) }
                }
                section class="portal-section" aria-label=(say!(t, "portal.appointments.past.label")) {
                    h2 class="or-h2 portal-section__heading" {
                        (say!(t, "portal.appointments.past.heading"))
                    }
                    @if all.past.is_empty() {
                        p class="or-body" { (say!(t, "portal.appointments.past.none")) }
                    }
                    @for appointment in &all.past { (gone_by(t, appointment)) }
                }
            }
        }
    };
    Ok(Page {
        description: say!(t, "portal.appointments.lede").into(),
        ..Page::new(say!(t, "portal.appointments.title"), body)
    })
}

fn to_come(t: Language, appointment: &AppointmentAnswer) -> Html {
    let mode = match appointment.mode {
        Some(VisitMode::Video) => say!(t, "portal.appointments.mode.video"),
        Some(VisitMode::InPerson) => say!(t, "portal.appointments.mode.inPerson"),
        None => say!(t, "portal.appointments.mode.unknown"),
    };
    let ways = html! {
        @if let Some(ways) = ways_there(t, appointment) { div class="portal-actions" { (ways) } }
    };
    card(t, appointment, mode, &ways)
}

fn gone_by(t: Language, appointment: &AppointmentAnswer) -> Html {
    let cancelled = appointment.cancelled || appointment.cancelled_reason.is_some();
    let became = html! {
        @if cancelled {
            p class="portal-record__meta" {
                (Badge { label: say!(t, "portal.appointments.cancelledBadge"), ..Badge::default() })
                @if let Some(why) = &appointment.cancelled_reason { " " (why) }
            }
        }
    };
    card(
        t,
        appointment,
        say!(t, "portal.appointments.mode.past"),
        &became,
    )
}

/// Somebody may come for the same reason again and again, so a screen reader calls each of them by its moment as well.
fn card(t: Language, appointment: &AppointmentAnswer, overline: &str, rest: &Html) -> Html {
    let reason = &appointment.reason;
    let when = words::moment(t, appointment.starts_at);
    html! {
        (Card {
            overline,
            title: &format!("{reason}, {when}"),
            heading: Some(html! { (reason) }),
            level: HeadingLevel::H3,
            body: html! {
                (facts(t, appointment))
                (rest)
            },
            id: &format!("appointment-{}", appointment.id),
            ..Card::default()
        })
    }
}

/// When it is, who it is with, and where. That of a video call says how somebody gets in, because the button that leads
/// there does not let them in by itself.
pub(crate) fn facts(t: Language, appointment: &AppointmentAnswer) -> Html {
    let who = match (&appointment.clinician, &appointment.department) {
        (Some(clinician), Some(department)) => say!(
            t,
            "portal.appointment.whoWithValue",
            clinician = clinician,
            department = department
        ),
        (Some(one), None) | (None, Some(one)) => one.clone(),
        (None, None) => say!(t, "portal.appointment.careTeam").to_owned(),
    };
    let place = match (appointment.mode, &appointment.location) {
        (Some(VisitMode::Video), _) => say!(t, "portal.appointment.videoDefault"),
        (_, Some(location)) => location,
        (_, None) => say!(t, "portal.appointment.roomUnconfirmed"),
    };
    let when = say!(
        t,
        "portal.appointment.whenValue",
        dateTime = words::moment(t, appointment.starts_at),
        duration = words::duration(t, appointment.duration_minutes)
    );
    words::facts(&[
        (say!(t, "portal.appointment.when"), html! { (when) }),
        (say!(t, "portal.appointment.whoWith"), html! { (who) }),
        (say!(t, "portal.appointment.where"), html! { (place) }),
    ])
}

/// The buttons that lead to it: into the video call, and to the place on a map.
pub(crate) fn ways_there(t: Language, appointment: &AppointmentAnswer) -> Option<Html> {
    let join = appointment
        .join_url
        .as_deref()
        .filter(|address| is_a_website(address));
    let directions = appointment
        .directions_url
        .as_deref()
        .filter(|address| is_a_website(address));
    (join.is_some() || directions.is_some()).then(|| {
        html! {
            @if let Some(address) = join {
                (Button {
                    label: say!(t, "portal.appointments.join"),
                    icon: Some(Icon::Video),
                    press: Press::Open(address),
                    ..Button::default()
                })
            }
            @if let Some(address) = directions {
                (Button {
                    label: say!(t, "portal.appointments.directions"),
                    icon: Some(Icon::MapPin),
                    press: Press::Open(address),
                    ..Button::default()
                })
            }
        }
    })
}

/// Whether a browser goes to another page with it. An address that somebody has typed into the calendar can be anything,
/// and a program is one of the things it can be.
fn is_a_website(address: &str) -> bool {
    ["https://", "http://"].iter().any(|scheme| {
        address
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}
