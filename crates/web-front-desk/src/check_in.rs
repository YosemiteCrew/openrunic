//! Checking somebody in, with a question first: it moves them onto the flow board, where others act on it.
//!
//! The question stands over the day, or over the search for a free time when that is open. Somebody who is looking for a
//! time on the telephone checks in whoever comes to the desk, and goes on with the search as it was.

use maud::{Html, html};
use openrunic_api_patients::appointments::{AppointmentAnswer, AppointmentChange};
use openrunic_api_patients::path;
use openrunic_app_core::{
    Answer, Asked, Change, Failure, FailureKind, Form, Link, Message, PostForm, Reply, Visit,
    address,
};
use openrunic_database::tables::scheduling::AppointmentStatus;
use openrunic_i18n::{Language, say};
use openrunic_ui::{Button, ButtonVariant, Control, Modal, ModalWidth, Press};

use serde::{Deserialize, Serialize};

use crate::clock;
use crate::day::{ClinicDay, Shown};
use crate::finding::{self, FIND, Limits, Wanted, kept};
use crate::schedule::{self, Beside, SCHEDULE};
use crate::{flow_board, refused};

/// The address of the question.
pub(crate) const CHECK_IN: &str = "/schedule/check-in";

const FORM: &str = "check-in-question";

/// What goes along with the question.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Arrival {
    /// The search behind it, when it is open.
    wanted: Option<Wanted>,
    /// Whether somebody goes back to it without an answer.
    back: bool,
}

/// What the button says: the name that somebody is called by, or `nobody` when there is none.
pub(crate) fn named(
    t: Language,
    day: &ClinicDay,
    visit: &AppointmentAnswer,
    nobody: &str,
) -> String {
    day.patient(visit).map_or_else(
        || nobody.to_owned(),
        |patient| say!(t, "schedule.checkIn.named", name = patient.name.called()),
    )
}

pub(crate) async fn ask(
    visit: Visit,
    Asked(shown): Asked<Shown>,
    Asked(limits): Asked<Limits>,
) -> Answer {
    let day = ClinicDay::read(&visit, &shown).await;
    let arrival = Arrival::default();
    let form = Form::new(&arrival).named(FORM);
    page(&visit, &shown, &limits, day, &form, false)
}

/// The question over the search that is open.
pub(crate) fn over(
    visit: &Visit,
    shown: &Shown,
    day: Answer<ClinicDay>,
    wanted: &Wanted,
) -> Answer {
    let arrival = Arrival {
        wanted: Some(wanted.clone()),
        back: false,
    };
    let form = Form::new(&arrival).named(FORM);
    page(visit, shown, &Limits::default(), day, &form, false)
}

pub(crate) async fn check_in(
    Asked(shown): Asked<Shown>,
    Asked(limits): Asked<Limits>,
    change: Change<Arrival>,
) -> Answer<Reply> {
    let t = change.t;
    let wanted = change.values.wanted.as_ref();
    // The search can be open behind the question, with the times that are free.
    let day = ClinicDay::read_to_book(&change, &shown).await;
    // The question names the day that it is about. In the addresses that follow, today has no date.
    let today = clock::day(change.now);
    let shown = Shown {
        day: shown.day.filter(|day| *day != today),
        ..shown
    };
    if change.values.back {
        return change.ask(behind(&change, &shown, &limits, day, wanted, None)?);
    }
    let day = day?;
    let found = chosen(t, &day, &shown)?;
    let done = match found.status {
        // The question can have been open since yesterday. Whoever answers it then means somebody else.
        _ if !day.is_near(found) => Err(refused(say!(t, "schedule.checkIn.otherDay"))),
        // The button was pressed twice, or somebody else was quicker. They are checked in, and that was asked for.
        AppointmentStatus::CheckedIn => Ok(found.clone()),
        _ if day.awaits_check_in(found) => {
            let arrives = AppointmentChange {
                status: Some(AppointmentStatus::CheckedIn),
                ..AppointmentChange::default()
            };
            let path = path::appointment(found.id);
            change.patch::<AppointmentAnswer>(&path, &arrives).await
        }
        // Somebody else has moved them on or has cancelled the visit since the page was drawn.
        _ => Err(refused(say!(t, "schedule.visit.changed"))),
    };
    match done {
        Ok(visit) => {
            let title = say!(t, "schedule.checkIn.toast.title");
            let message = if day.is_today() {
                let text = match day.patient(&visit) {
                    Some(patient) => say!(
                        t,
                        "schedule.checkIn.toast.message",
                        name = patient.name.full()
                    ),
                    None => say!(t, "schedule.checkIn.toast.messageUnassigned").to_owned(),
                };
                Message {
                    link: Some(Link::new(
                        say!(t, "schedule.checkIn.toast.openFlowBoard"),
                        flow_board::of(shown.facility),
                    )),
                    ..Message::done(title, text)
                }
            } else {
                Message::done(title, say!(t, "schedule.checkIn.notOnBoard"))
            };
            // The sentence of the search is in no address, but what it was read into is.
            let there = match wanted {
                Some(wanted) => address(&address(FIND, &shown), &wanted.limits()),
                None => address(&address(SCHEDULE, &shown), &limits),
            };
            change.done(there, message)
        }
        Err(mistakes) => {
            let form = change.form(&mistakes).named(FORM);
            let page = page(&change, &shown, &limits, Ok(day), &form, true)?;
            change.again(&mistakes, page)
        }
    }
}

/// The visit that the address names.
fn chosen<'a>(t: Language, day: &'a ClinicDay, shown: &Shown) -> Answer<&'a AppointmentAnswer> {
    let missing = || Failure::new(FailureKind::NotFound).about(say!(t, "schedule.visit.subject"));
    day.visit(shown.visit).ok_or_else(missing)
}

/// The day, with the search when that is open, and the question over both when there is one. `limits` are those of a search
/// that is hidden.
fn behind(
    visit: &Visit,
    shown: &Shown,
    limits: &Limits,
    day: Answer<ClinicDay>,
    wanted: Option<&Wanted>,
    question: Option<Html>,
) -> Answer {
    if let Some(wanted) = wanted {
        return finding::still_open(visit, shown, day, wanted, question);
    }
    let beside = Beside {
        limits: limits.clone(),
        question,
        ..Beside::default()
    };
    schedule::page(visit, shown, day, beside)
}

fn page(
    visit: &Visit,
    shown: &Shown,
    limits: &Limits,
    day: Answer<ClinicDay>,
    form: &Form<'_, Arrival>,
    is_refused: bool,
) -> Answer {
    let t = visit.t;
    let wanted = form.values.wanted.as_ref();
    // When the day did not come, its page says so and there is nothing to ask about.
    let Ok(read) = &day else {
        return behind(visit, shown, limits, day, wanted, None);
    };
    let found = chosen(t, read, shown)?;
    let is_open = read.awaits_check_in(found);
    if !is_open && !is_refused {
        // An address that was kept asks for nothing that has been done since. What became of the visit stands beside it.
        return behind(visit, shown, limits, day, wanted, None);
    }
    let described = match read.patient(found) {
        _ if !read.is_today() => say!(t, "schedule.checkIn.notOnBoard").to_owned(),
        Some(patient) => say!(
            t,
            "schedule.checkIn.describe",
            name = patient.name.full(),
            time = clock::written(t, *found.start),
            visitType = found.kind.display.to_lowercase()
        ),
        None => say!(t, "schedule.checkIn.describeUnassigned").to_owned(),
    };
    let label = named(t, read, found, say!(t, "schedule.checkIn.visit"));
    let schedule = address(&address(SCHEDULE, shown), limits);
    // The sentence is in no address, so the way back to the search sends it again.
    let back = match wanted {
        Some(_) => Press::SubmitAs {
            name: "back",
            value: "true",
        },
        None => Press::Open(&schedule),
    };
    let mistakes = is_refused.then(|| form.summary(t));
    let question = html! {
        @if let Some(wanted) = wanted { (kept(form, wanted)) }
        (Modal {
            title: say!(t, "schedule.checkIn.title"),
            description: &described,
            alert: true,
            width: ModalWidth::Decision,
            close: Some(Control { label: say!(t, "common.close"), press: back }),
            body: mistakes,
            footer: Some(html! {
                (Button {
                    label: say!(t, "schedule.action.cancel"),
                    variant: ButtonVariant::Secondary,
                    press: back,
                    closes: true,
                    ..Button::default()
                })
                @if is_open {
                    (Button {
                        label: &label,
                        busy: say!(t, "schedule.checkIn.submitting"),
                        ..Button::default()
                    })
                }
            }),
            ..Modal::default()
        })
    };
    // It is about this day still when somebody answers it after midnight.
    let asked = Shown {
        day: Some(read.day),
        ..*shown
    };
    let here = address(&address(CHECK_IN, &asked), limits);
    let question = html! { (PostForm::new(t, form, &here, question)) };
    behind(visit, shown, limits, day, wanted, Some(question))
}
