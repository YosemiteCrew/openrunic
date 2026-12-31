//! The list of patients: a search, four ways to look at it, and a table.

use maud::{Html, html};
use openrunic_api_core::{Direction, Flag, Page as Rows, Paging};
use openrunic_api_patients::path;
use openrunic_api_patients::patients::{PatientAnswer, PatientQuery, PatientSort};
use openrunic_api_platform::facilities::{FacilityAnswer, FacilityQuery};
use openrunic_api_platform::path::{FACILITIES, ME};
use openrunic_api_platform::session::MeAnswer;
use openrunic_app_core::{
    Answer, Asked, Change, Command, Form, Page, PostForm, Reply, Visit, address, field, format,
};
use openrunic_database::tables::registration::{AdministrativeGender, SensitivityClass};
use openrunic_i18n::{Language, Message, counted, message, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Align, Badge, BadgeTone, Button, ButtonVariant, Card, Column, EmptyState, Icon, Input,
    InputKind, Press, Size, Table,
};
use serde::{Deserialize, Serialize};

use crate::chart;
use crate::registration::NEW;

/// The address of the list.
pub(crate) const PATIENTS: &str = "/patients";

/// As many as the API gives at once. Nobody looks through more of them than that: they type a name.
const ROWS: u32 = 100;

/// The id of the form with the search, and the beginning of the ids in it.
const SEARCH: &str = "search";

/// The id of the form with the views.
const VIEW: &str = "view";

/// The ways to look at the list that people here come back to.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum View {
    /// Everybody.
    #[default]
    All,
    /// Those the practice still sees.
    Active,
    /// Those it does not see any more.
    Inactive,
    /// The newest first.
    Recent,
}

/// A view, with its name in addresses and what it is called on the page.
struct Words {
    view: View,
    id: &'static str,
    label: Message,
    description: Message,
    command: Message,
}

const VIEWS: [Words; 4] = [
    Words {
        view: View::All,
        id: "all",
        label: message!("patients.view.all.label"),
        description: message!("patients.view.all.description"),
        command: message!("patients.view.all.command"),
    },
    Words {
        view: View::Active,
        id: "active",
        label: message!("patients.view.active.label"),
        description: message!("patients.view.active.description"),
        command: message!("patients.view.active.command"),
    },
    Words {
        view: View::Inactive,
        id: "inactive",
        label: message!("patients.view.inactive.label"),
        description: message!("patients.view.inactive.description"),
        command: message!("patients.view.inactive.command"),
    },
    Words {
        view: View::Recent,
        id: "recent",
        label: message!("patients.view.recent.label"),
        description: message!("patients.view.recent.description"),
        command: message!("patients.view.recent.command"),
    },
];

/// What the address of the list says.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    view: View,
}

/// What somebody looks for. It is sent like a form and never stands in the address, because it is most often a name,
/// and an address stays behind in the history of a computer that others use too.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Search {
    view: View,
    q: String,
}

impl Search {
    fn query(&self) -> PatientQuery {
        let words = self.q.trim();
        let (sort, order) = match self.view {
            View::Recent => (PatientSort::CreatedAt, Direction::Desc),
            _ => (PatientSort::FamilyName, Direction::Asc),
        };
        PatientQuery {
            paging: Paging {
                page_size: ROWS,
                ..Paging::default()
            },
            q: (!words.is_empty()).then(|| words.to_owned()),
            active: match self.view {
                View::Active => Some(Flag::True),
                View::Inactive => Some(Flag::False),
                View::All | View::Recent => None,
            },
            sort,
            order,
            ..PatientQuery::default()
        }
    }
}

pub(crate) async fn show(visit: Visit, Asked(shown): Asked<Shown>) -> Answer {
    let search = Search {
        view: shown.view,
        ..Search::default()
    };
    page(&visit, &search).await
}

pub(crate) async fn search(change: Change<Search>) -> Answer<Reply> {
    change.ask(page(&change, &change.values).await?)
}

/// Whether there are patients whom somebody does not find here, because their record belongs to another site. Whoever
/// does not hear of it registers them a second time.
pub(crate) async fn misses_a_site(visit: &Visit) -> bool {
    let me: Answer<MeAnswer> = visit.get(ME).await;
    let Some(theirs) = me.ok().and_then(|me| me.facility_ids) else {
        return false;
    };
    let every = FacilityQuery::default();
    let sites: Answer<Vec<FacilityAnswer>> = visit.all(FACILITIES, &every).await;
    let is_missed = |site: &FacilityAnswer| !theirs.contains(&site.id);
    sites.is_ok_and(|sites| sites.iter().any(is_missed))
}

async fn page(visit: &Visit, search: &Search) -> Answer {
    let t = visit.t;
    let form = Form::new(search).named(SEARCH);
    let words = search.q.trim();
    let misses_some = misses_a_site(visit).await;
    let view = VIEWS.iter().find(|view| view.view == search.view);
    let (label, description) = view.map_or(("", ""), |view| match view.view {
        View::All if misses_some => (t.text(view.label), say!(t, "patients.view.all.ownSites")),
        _ => (t.text(view.label), t.text(view.description)),
    });

    let found = visit
        .find::<Rows<PatientAnswer>>(path::PATIENTS, &search.query())
        .await;
    let list = form.part(visit, say!(t, "patients.roster.subject"), found, |found| {
        if found.is_empty() {
            return nobody(t, words, misses_some);
        }
        let caption = match words {
            "" => label.to_owned(),
            words => say!(
                t,
                "patients.roster.captionFiltered",
                view = label,
                term = words
            ),
        };
        table(visit, &found, &caption)
    })?;

    let body = html! {
        (Card {
            overline: say!(t, "patients.roster.searchOverline"),
            title: say!(t, "patients.roster.searchTitle"),
            body: html! {
                (PostForm {
                    live: PATIENTS,
                    ..PostForm::new(t, &form, PATIENTS, html! {
                        (field!(form.view).hidden())
                        (Input {
                            kind: InputKind::Search,
                            hint: say!(t, "patients.roster.searchHint"),
                            placeholder: say!(t, "patients.roster.searchPlaceholder"),
                            icon: Some(Icon::Search),
                            ..field!(form.q).input(say!(t, "patients.roster.searchLabel"))
                        })
                    })
                })
                (views(t, search))
                p class="or-caption or-roster__view-note" {
                    (description)
                    @if misses_some { " " (say!(t, "patients.roster.ownSites")) }
                }
            },
            ..Card::default()
        })
        (list)
    };
    Ok(Page {
        description: say!(t, "patients.roster.description").to_owned(),
        actions: Some(register(t)),
        commands: Some(commands(t, search)),
        ..Page::new(say!(t, "patients.roster.title"), body)
    })
}

/// The button that everybody comes here for who has not found somebody.
fn register(t: Language) -> Html {
    html! {
        (Button {
            label: say!(t, "patients.roster.register"),
            icon: Some(Icon::UserPlus),
            press: Press::Open(NEW),
            ..Button::default()
        })
    }
}

/// The buttons that change the view. They are a form of their own, because Enter in the search presses the first
/// button of its form, and must not change the view.
fn views(t: Language, search: &Search) -> Html {
    let buttons = html! {
        fieldset class="or-roster__views" aria-label=(say!(t, "patients.roster.savedViews")) {
            @for view in &VIEWS {
                @let is_shown = view.view == search.view;
                (Button {
                    label: t.text(view.label),
                    size: Size::Small,
                    variant: if is_shown { ButtonVariant::Secondary } else { ButtonVariant::Ghost },
                    press: Press::SubmitAs { name: "view", value: view.id },
                    pressed: Some(is_shown),
                    ..Button::default()
                })
            }
        }
    };
    let form = Form::new(search).named(VIEW);
    html! {
        // The address says which view it is, until there are words that it must not say.
        @if search.q.is_empty() {
            form id=(VIEW) method="get" action=(PATIENTS) { (buttons) }
        } @else {
            (PostForm::new(t, &form, PATIENTS, html! { (field!(form.q).hidden()) (buttons) }))
        }
    }
}

fn commands(t: Language, search: &Search) -> Html {
    let same_view = address(PATIENTS, &Shown { view: search.view });
    html! {
        @for view in &VIEWS {
            (Command {
                words: &format!("{}, {}", say!(t, "patients.command.viewKeywords"), view.id),
                form: VIEW,
                ..Command::new(
                    &format!("view-{}", view.id),
                    Icon::ListFilter,
                    t.text(view.command),
                    Press::SubmitAs { name: "view", value: view.id },
                )
            })
        }
        (Command {
            words: say!(t, "patients.command.clearSearch.keywords"),
            ..Command::new(
                "clear-search",
                Icon::X,
                say!(t, "patients.command.clearSearch"),
                Press::Open(&same_view),
            )
        })
    }
}

/// Nobody is there: either nobody is called so, or there is nobody of this kind.
fn nobody(t: Language, words: &str, misses_some: bool) -> Html {
    let (title, message) = if words.is_empty() {
        (
            say!(t, "patients.roster.emptyViewTitle"),
            say!(t, "patients.roster.emptyViewMessage"),
        )
    } else if misses_some {
        (
            say!(t, "patients.roster.emptySearchTitle"),
            say!(t, "patients.roster.emptySearchOwnSites"),
        )
    } else {
        (
            say!(t, "patients.roster.emptySearchTitle"),
            say!(t, "patients.roster.emptySearchMessage"),
        )
    };
    html! {
        (EmptyState {
            title,
            message,
            icon: Some(Icon::UserSearch),
            action: Some(register(t)),
        })
    }
}

fn table(visit: &Visit, found: &Rows<PatientAnswer>, caption: &str) -> Html {
    let t = visit.t;
    let today = Instant::from(visit.now).day();
    let shown = found.len() as u64;
    let total = found.page.total;
    html! {
        (Table {
            caption,
            id: "patients",
            rows: found,
            row_id: &|patient| format!("patient-{}", patient.id),
            columns: &[
                Column {
                    header: say!(t, "patients.table.name"),
                    cell: &|patient| html! {
                        a class="or-roster__link" href=(chart(patient.id)) { (patient.name.listing()) }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "patients.table.mrn"),
                    mono: true,
                    cell: &|patient| html! { (format::mrn(&patient.mrn)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "patients.table.birthDate"),
                    cell: &|patient| html! { (format::date(t, patient.birth_date)) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "patients.table.age"),
                    numeric: true,
                    cell: &|patient| html! {
                        (format::age(t, patient.birth_date, patient.deceased_at, today))
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "patients.table.sex"),
                    cell: &|patient| html! { (t.text(sex(patient.sex_at_birth))) },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "patients.table.contact"),
                    cell: &|patient| html! {
                        (patient.telecom.phone_mobile.as_deref().unwrap_or(say!(t, "common.notRecorded")))
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "patients.table.status"),
                    cell: &|patient| status(visit, patient),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "patients.table.actions"),
                    align: Some(Align::Right),
                    cell: &|patient| html! {
                        (Button {
                            label: say!(t, "patients.table.insurance"),
                            name: &say!(t, "patients.table.insuranceFor", name = patient.name.full()),
                            icon: Some(Icon::ShieldCheck),
                            variant: ButtonVariant::Ghost,
                            size: Size::Small,
                            press: Press::Open(&format!("{}/insurance", chart(patient.id))),
                            ..Button::default()
                        })
                    },
                    ..Column::default()
                },
            ],
        })
        p class="or-caption or-roster__count" {
            // The numbers are those of the API. What is on the page says how much of it somebody sees.
            @if shown < total {
                (counted!(
                    t,
                    "patients.roster.windowOne",
                    "patients.roster.windowOther",
                    shown,
                    total = t.number(total),
                ))
            } @else {
                (counted!(t, "patients.roster.countOne", "patients.roster.countOther", total))
            }
        }
    }
}

/// The one thing about a record that somebody at the desk has to know first.
fn status(visit: &Visit, patient: &PatientAnswer) -> Html {
    let t = visit.t;
    let died = patient
        .deceased_at
        .map(|at| format::recent_date(t, at.day(), visit.now));
    let (tone, label) = match (died, patient.sensitivity_class) {
        (Some(date), _) => (
            BadgeTone::Neutral,
            say!(t, "patients.status.deceased", date = date),
        ),
        _ if !patient.active => (
            BadgeTone::Neutral,
            say!(t, "patients.status.inactive").to_owned(),
        ),
        (None, SensitivityClass::Normal) => (
            BadgeTone::Success,
            say!(t, "patients.status.active").to_owned(),
        ),
        (None, class) => (BadgeTone::Danger, t.text(sensitivity(class)).to_owned()),
    };
    html! { (Badge { label: &label, tone, ..Badge::default() }) }
}

/// What a level of confidentiality is called.
pub(crate) fn sensitivity(class: SensitivityClass) -> Message {
    match class {
        SensitivityClass::Normal => message!("patients.sensitivity.normal"),
        SensitivityClass::Restricted => message!("patients.sensitivity.restricted"),
        SensitivityClass::VeryRestricted => message!("patients.sensitivity.veryRestricted"),
    }
}

/// What the sex at birth is called.
pub(crate) fn sex(sex: AdministrativeGender) -> Message {
    match sex {
        AdministrativeGender::Female => message!("patients.sexAtBirth.female"),
        AdministrativeGender::Male => message!("patients.sexAtBirth.male"),
        AdministrativeGender::Other => message!("patients.sexAtBirth.other"),
        AdministrativeGender::Unknown => message!("patients.sexAtBirth.unknown"),
    }
}
