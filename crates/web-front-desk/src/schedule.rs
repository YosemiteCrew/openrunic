//! The day: who comes when, to whom, and the visit that somebody looks at.

use maud::{Html, html};
use openrunic_api_patients::appointments::AppointmentAnswer;
use openrunic_app_core::{Answer, Asked, Command, Form, Page, Visit, format};
use openrunic_database::tables::scheduling::AppointmentStatus;
use openrunic_i18n::{Language, Message, message, say};
use openrunic_schema::Day;
use openrunic_ui::{
    Alert, AlertTone, Badge, BadgeTone, Button, ButtonVariant, Card, Choice, EmptyState, Icon,
    IconButton, Press, Select, Size, Tag,
};

use crate::day::{ClinicDay, Shown, name};
use crate::finding::Limits;
use crate::grid::grid;
use crate::{booking, chart, check_in, clock, finding, states, step};

/// The address of the day.
pub(crate) const SCHEDULE: &str = "/schedule";

/// What else is on the page.
#[derive(Default)]
pub(crate) struct Beside {
    /// The search for a free time. While it is open, every button of the page sends its form, so that what somebody has
    /// written there is still there afterwards. The link that hides it leaves the sentence behind.
    pub search: Option<Html>,
    /// What is kept of a search that is hidden. The address of the page has it, and so does every address to which its
    /// forms lead, for the moment when somebody opens the search again.
    pub limits: Limits,
    /// A question that covers all of it.
    pub question: Option<Html>,
}

/// The forms that the buttons of the page send. Each of them leads to an address, and holds what stays as it is.
struct Forms {
    is_searching: bool,
    /// Whether today is shown. Whoever stands at the desk without an appointment comes today.
    is_today: bool,
}

const PAGER: &str = "pager";
const VISITS: &str = "visits";
const FILTERS: &str = "filters";
const FIND: &str = "find-available";
const WALK_IN: &str = "walk-in";
const CHECK_IN: &str = "check-in";

impl Forms {
    /// The form that is sent for `alone`: this one, or the search.
    fn id(&self, alone: &'static str) -> &'static str {
        if self.is_searching {
            finding::FORM
        } else {
            alone
        }
    }

    /// The search has everything in one form, so it has to be told what was pressed.
    fn walk_in(&self) -> Press<'static> {
        if self.is_searching {
            step("walkIn")
        } else {
            Press::Submit
        }
    }

    /// The question of the check-in stands over the search, which is still there behind it.
    fn check_in(&self) -> Press<'static> {
        if self.is_searching {
            step("checkIn")
        } else {
            Press::Submit
        }
    }

    /// Today has no date in its address. Whoever keeps the address opens the day that it is then.
    fn today<'a>(&self, today: &'a str) -> Press<'a> {
        if self.is_searching {
            turn(today)
        } else {
            Press::Submit
        }
    }

    /// Nobody sees them. Their buttons stand all over the page.
    fn draw(&self, shown: &Shown, limits: &Limits) -> Html {
        let leads = |id, to, shown: Shown| {
            html! {
                form id=(id) method="get" action=(to) data-live[id == FILTERS] {
                    (shown.hidden())
                    (limits.hidden())
                }
            }
        };
        let (day, visit) = (None, None);
        let filters = Shown {
            facility: None,
            provider: None,
            ..*shown
        };
        html! {
            div hidden {
                @if !self.is_searching {
                    (leads(PAGER, SCHEDULE, Shown { day, visit, ..*shown }))
                    (leads(VISITS, SCHEDULE, Shown { visit, ..*shown }))
                    (leads(FILTERS, SCHEDULE, filters))
                    (leads(FIND, finding::FIND, *shown))
                    (leads(WALK_IN, booking::BOOK, *shown))
                    (leads(CHECK_IN, check_in::CHECK_IN, *shown))
                }
            }
        }
    }
}

/// Goes to this day.
fn turn(day: &str) -> Press<'_> {
    Press::SubmitAs {
        name: "day",
        value: day,
    }
}

/// The days that one press leads to.
struct Days {
    before: String,
    today: String,
    after: String,
}

pub(crate) async fn show(
    visit: Visit,
    Asked(shown): Asked<Shown>,
    Asked(limits): Asked<Limits>,
) -> Answer {
    let day = ClinicDay::read(&visit, &shown).await;
    let beside = Beside {
        limits,
        ..Beside::default()
    };
    page(&visit, &shown, day, beside)
}

/// The page of a day, whether the day came or not.
pub(crate) fn page(visit: &Visit, shown: &Shown, day: Answer<ClinicDay>, beside: Beside) -> Answer {
    let t = visit.t;
    let read = day.as_ref().ok();
    // When the day did not come, the pages before and after it can still be opened.
    let today = clock::day(visit.now);
    let on = read.map_or_else(|| shown.day.unwrap_or(today), |day| day.day);
    let forms = Forms {
        is_searching: beside.search.is_some(),
        is_today: on == today,
    };
    let days = Days {
        before: on.yesterday().map_or(on, Day::from).to_string(),
        today: today.to_string(),
        after: on.tomorrow().map_or(on, Day::from).to_string(),
    };
    let blocked = read.and_then(|day| day.blocked(t));
    let can_book = read.is_some() && blocked.is_none();
    let selected = read.and_then(|day| Some((day, day.visit(shown.visit)?)));

    let page = Page {
        tab: say!(t, "schedule.page.title").to_owned(),
        description: description(t, on, read),
        actions: Some(html! { (walk_in(t, &forms, can_book, false)) (find(t, &forms, can_book)) }),
        controls: Some(controls(t, &forms, &days, read)),
        commands: Some(commands(t, &forms, &days, can_book, selected)),
        rail: read.map(|day| {
            html! {
                div class="or-day-rail" {
                    (at_a_glance(t, day, &walk_in(t, &forms, can_book, true)))
                    (selected_visit(t, &forms, selected))
                }
            }
        }),
        ..Page::new(say!(t, "schedule.day.title"), Html::default())
    };
    let draw = |day: ClinicDay| {
        // With a single clinician nobody has asked the API about the others, and an empty column says all there is.
        if day.visits.is_empty() && day.provider.is_none() {
            nobody(t, can_book.then(|| find(t, &forms, true)))
        } else {
            grid(t, &day, shown.visit, forms.id(VISITS))
        }
    };
    let subject = say!(t, "schedule.day.subject");
    let day = if forms.is_searching {
        let search = Form::new(&()).named(finding::FORM);
        search.part(visit, subject, day, draw)?
    } else {
        visit.part(subject, day, draw)?
    };
    let body = html! {
        (forms.draw(shown, &beside.limits))
        @if let Some(why) = &blocked {
            (Alert {
                title: say!(t, "schedule.day.blocked.title"),
                message: why,
                ..Alert::new(AlertTone::Caution, say!(t, "common.tone.caution"))
            })
        }
        (beside.search.unwrap_or_default())
        (day)
        (beside.question.unwrap_or_default())
    };
    Ok(Page { body, ..page })
}

fn description(t: Language, on: Day, read: Option<&ClinicDay>) -> String {
    let date = format::date(t, on);
    match read.and_then(|day| day.site.as_ref()) {
        Some(site) => say!(
            t,
            "schedule.day.descriptionAtFacility",
            date = date,
            facility = &site.name
        ),
        None => say!(t, "schedule.day.description", date = date),
    }
}

fn walk_in(t: Language, forms: &Forms, can_book: bool, full_width: bool) -> Html {
    html! {
        @if forms.is_today {
            (Button {
                label: say!(t, "schedule.action.addWalkIn"),
                icon: Some(Icon::UserPlus),
                variant: ButtonVariant::Secondary,
                press: forms.walk_in(),
                form: forms.id(WALK_IN),
                disabled: !can_book,
                full_width,
                ..Button::default()
            })
        }
    }
}

fn find(t: Language, forms: &Forms, can_book: bool) -> Html {
    html! {
        (Button {
            label: say!(t, "schedule.action.findAvailable"),
            icon: Some(Icon::CalendarSearch),
            form: forms.id(FIND),
            disabled: !can_book,
            ..Button::default()
        })
    }
}

fn nobody(t: Language, action: Option<Html>) -> Html {
    html! {
        (EmptyState {
            title: say!(t, "schedule.day.empty.title"),
            message: say!(t, "schedule.day.empty.message"),
            icon: Some(Icon::CalendarDays),
            action,
        })
    }
}

/// The day, the site and the clinician that are shown, in the top bar.
fn controls(t: Language, forms: &Forms, days: &Days, read: Option<&ClinicDay>) -> Html {
    let form = forms.id(FILTERS);
    let filter = || Select {
        label_hidden: true,
        form,
        ..Select::default()
    };
    html! {
        // The buttons up here send the search as well, and Enter would press the first of them and turn the page.
        @if forms.is_searching { (finding::enter(form, "enter")) }
        div class="or-day-pager" {
            (IconButton {
                press: turn(&days.before),
                form: forms.id(PAGER),
                id: "previous-day",
                ..IconButton::new(Icon::ChevronLeft, say!(t, "schedule.day.previousDay"))
            })
            (Button {
                label: say!(t, "schedule.day.today"),
                variant: ButtonVariant::Ghost,
                size: Size::Small,
                press: forms.today(&days.today),
                form: forms.id(PAGER),
                id: "today",
                ..Button::default()
            })
            (IconButton {
                press: turn(&days.after),
                form: forms.id(PAGER),
                id: "next-day",
                ..IconButton::new(Icon::ChevronRight, say!(t, "schedule.day.nextDay"))
            })
            @if let Some(day) = read {
                (sites(t, day, filter()))
                (clinicians(t, day, filter()))
                (Button {
                    label: say!(t, "schedule.filter.show"),
                    variant: ButtonVariant::Secondary,
                    size: Size::Small,
                    form,
                    alone: true,
                    ..Button::default()
                })
            }
        }
    }
}

/// Which site. With a single one there is nothing to choose, and with none nothing to choose from.
pub(crate) fn sites(t: Language, day: &ClinicDay, like: Select<'_>) -> Html {
    let Some(site) = day.site.as_ref().filter(|_| day.sites.len() > 1) else {
        return Html::default();
    };
    let options = day.sites.iter();
    html! {
        (Select {
            label: say!(t, "schedule.filter.facility"),
            name: "facility",
            value: &site.id.to_string(),
            options: options.map(|site| Choice::new(site.id.to_string(), &*site.name)).collect(),
            ..like
        })
    }
}

/// Which clinician, or all of them.
pub(crate) fn clinicians(t: Language, day: &ClinicDay, like: Select<'_>) -> Html {
    let all = Choice::new("", say!(t, "schedule.filter.allProviders"));
    let known = day.shown_and_staff();
    let known = known.map(|known| Choice::new(known.id.to_string(), name(t, Some(known))));
    html! {
        (Select {
            label: say!(t, "schedule.filter.provider"),
            name: "provider",
            value: &day.provider.map(|id| id.to_string()).unwrap_or_default(),
            options: [all].into_iter().chain(known).collect(),
            ..like
        })
    }
}

fn commands(
    t: Language,
    forms: &Forms,
    days: &Days,
    can_book: bool,
    selected: Option<(&ClinicDay, &AppointmentAnswer)>,
) -> Html {
    let pager = forms.id(PAGER);
    let selected = selected.filter(|(day, visit)| day.awaits_check_in(visit));
    html! {
        // A palette that lists what can only be refused would send somebody the wrong way.
        @if can_book {
            (Command {
                words: say!(t, "schedule.day.command.findAvailable.keywords"),
                form: forms.id(FIND),
                ..Command::new(
                    "find-available",
                    Icon::CalendarSearch,
                    say!(t, "schedule.day.command.findAvailable"),
                    Press::Submit,
                )
            })
            @if forms.is_today {
                (Command {
                    words: say!(t, "schedule.day.command.walkIn.keywords"),
                    form: forms.id(WALK_IN),
                    ..Command::new(
                        "walk-in",
                        Icon::UserPlus,
                        say!(t, "schedule.action.addWalkIn"),
                        forms.walk_in(),
                    )
                })
            }
        }
        (Command {
            words: say!(t, "schedule.day.command.today.keywords"),
            form: pager,
            ..Command::new(
                "today",
                Icon::CalendarCheck,
                say!(t, "schedule.day.command.today"),
                forms.today(&days.today),
            )
        })
        (Command {
            form: pager,
            ..Command::new(
                "previous-day",
                Icon::ChevronLeft,
                say!(t, "schedule.day.command.previousDay"),
                turn(&days.before),
            )
        })
        (Command {
            form: pager,
            ..Command::new(
                "next-day",
                Icon::ChevronRight,
                say!(t, "schedule.day.command.nextDay"),
                turn(&days.after),
            )
        })
        @if let Some((day, visit)) = selected {
            (Command {
                words: say!(t, "schedule.day.command.checkIn.keywords"),
                form: forms.id(CHECK_IN),
                ..Command::new(
                    "check-in",
                    Icon::LogIn,
                    &check_in::named(t, day, visit, say!(t, "schedule.day.command.checkInSelected")),
                    forms.check_in(),
                )
            })
        }
    }
}

/// What the rail counts, and in which states a visit counts for it.
const COUNTERS: [(Message, &[AppointmentStatus]); 5] = [
    (
        message!("schedule.dayRail.counter.booked"),
        &[
            AppointmentStatus::Proposed,
            AppointmentStatus::Pending,
            AppointmentStatus::Booked,
        ],
    ),
    (
        message!("schedule.dayRail.counter.inTheBuilding"),
        &[
            AppointmentStatus::Arrived,
            AppointmentStatus::CheckedIn,
            AppointmentStatus::Roomed,
            AppointmentStatus::InProgress,
        ],
    ),
    (
        message!("schedule.dayRail.counter.checkedOut"),
        &[AppointmentStatus::CheckedOut, AppointmentStatus::Fulfilled],
    ),
    (
        message!("schedule.dayRail.counter.noShow"),
        &[AppointmentStatus::Noshow],
    ),
    (
        message!("schedule.dayRail.counter.cancelled"),
        &[AppointmentStatus::Cancelled],
    ),
];

fn at_a_glance(t: Language, day: &ClinicDay, walk_in: &Html) -> Html {
    let count = |statuses: &[AppointmentStatus]| {
        let counts = day.visits.iter();
        counts
            .filter(|visit| statuses.contains(&visit.status))
            .count() as u64
    };
    let date = format::date(t, day.day);
    let overline = if day.is_today() {
        say!(t, "schedule.dayRail.overline")
    } else {
        &date
    };
    html! {
        (Card {
            overline,
            title: say!(t, "schedule.dayRail.title"),
            body: html! {
                dl class="or-day-rail__counts" {
                    @for (label, statuses) in COUNTERS {
                        div class="or-day-rail__count" {
                            dt class="or-small" { (t.text(label)) }
                            dd class="or-mono or-day-rail__count-value" { (t.number(count(statuses))) }
                        }
                    }
                }
                (walk_in)
            },
            ..Card::default()
        })
    }
}

/// The visit that somebody has chosen in the grid.
fn selected_visit(
    t: Language,
    forms: &Forms,
    selected: Option<(&ClinicDay, &AppointmentAnswer)>,
) -> Html {
    let (title, body) = match selected {
        Some((day, visit)) => (
            clock::written(t, *visit.start),
            details(t, forms, day, visit),
        ),
        None => (
            say!(t, "schedule.dayRail.noVisitSelected").to_owned(),
            html! { p class="or-body" { (say!(t, "schedule.dayRail.selectPrompt")) } },
        ),
    };
    html! {
        (Card {
            overline: say!(t, "schedule.dayRail.selectedOverline"),
            title: &title,
            body,
            ..Card::default()
        })
    }
}

fn details(t: Language, forms: &Forms, day: &ClinicDay, visit: &AppointmentAnswer) -> Html {
    let patient = day.patient(visit);
    let is_here = states::has_come(visit.status);
    let tone = if is_here {
        BadgeTone::Success
    } else {
        states::tone(visit.status)
    };
    html! {
        div class="or-day-rail__visit" {
            p class="or-body-lg or-day-rail__patient" {
                (day.who(t, visit, say!(t, "schedule.visit.unassignedSlot")))
            }
            @if let Some(patient) = patient {
                p class="or-small or-day-rail__meta" {
                    span class="or-mono" { (format::mrn(&patient.mrn)) }
                    " · "
                    (format::age(t, patient.birth_date, patient.deceased_at, day.day))
                }
            }
            p class="or-body" { (visit.kind.display) }
            @if let Some(reason) = &visit.reason_text { p class="or-small" { (reason) } }
            div class="or-day-rail__chips" {
                (Badge { label: t.text(states::label(visit.status)), tone, ..Badge::default() })
                (Tag {
                    label: visit.room.as_deref().unwrap_or(say!(t, "schedule.dayRail.noRoomAssigned")),
                    ..Tag::default()
                })
            }
            div class="or-day-rail__actions" {
                // Somebody who is here already needs no check-in, and the button says so. For a visit that does not take
                // place there is nothing to check in, and no button.
                @if is_here {
                    (Button {
                        label: say!(t, "schedule.checkIn.already"),
                        icon: Some(Icon::LogIn),
                        disabled: true,
                        ..Button::default()
                    })
                } @else if day.awaits_check_in(visit) {
                    (Button {
                        label: &check_in::named(t, day, visit, say!(t, "schedule.checkIn.generic")),
                        icon: Some(Icon::LogIn),
                        press: forms.check_in(),
                        form: forms.id(CHECK_IN),
                        ..Button::default()
                    })
                }
                @if let Some(patient) = visit.patient_id {
                    (Button {
                        label: say!(t, "schedule.dayRail.openChart"),
                        icon: Some(Icon::FolderOpen),
                        variant: ButtonVariant::Secondary,
                        press: Press::Open(&chart(patient)),
                        ..Button::default()
                    })
                    (Button {
                        label: say!(t, "schedule.dayRail.insurance"),
                        icon: Some(Icon::ShieldCheck),
                        variant: ButtonVariant::Ghost,
                        press: Press::Open(&format!("{}/insurance", chart(patient))),
                        ..Button::default()
                    })
                }
            }
        }
    }
}
