//! The chart itself: ten sections, one at a time, beside the rail.

use maud::{Html, html};
use openrunic_api_clinical::immunisations::ImmunisationAnswer;
use openrunic_api_clinical::path as clinical;
use openrunic_api_inbox::documents::DocumentAnswer;
use openrunic_api_inbox::path as inbox;
use openrunic_api_orders::path as orders;
use openrunic_api_orders::results::ReportAnswer;
use openrunic_api_patients::appointments::AppointmentAnswer;
use openrunic_app_core::{Answer, Asked, Command, Id, Page, Visit, address};
use openrunic_i18n::{Language, Message, message, say};
use openrunic_ui::{Button, ButtonVariant, Card, Column, EmptyState, Icon, Press, Size};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::record::{Record, Staff, or_missing, rows, today};
use crate::{
    allergies, documents, immunisations, medicines, problems, rail, results, summary, visits,
    vitals,
};

/// The sections of a chart.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Tab {
    /// What somebody reads in the half minute before a visit.
    #[default]
    Summary,
    Visits,
    Results,
    Medications,
    Documents,
    CareTeam,
    Problems,
    Allergies,
    Immunisations,
    Vitals,
}

/// A section, with its name in addresses and what it is called on the page.
struct Words {
    tab: Tab,
    id: &'static str,
    label: Message,
}

const TABS: [Words; 10] = [
    Words {
        tab: Tab::Summary,
        id: "summary",
        label: message!("chart.tab.summary"),
    },
    Words {
        tab: Tab::Visits,
        id: "visits",
        label: message!("chart.tab.visits"),
    },
    Words {
        tab: Tab::Results,
        id: "results",
        label: message!("chart.tab.results"),
    },
    Words {
        tab: Tab::Medications,
        id: "medications",
        label: message!("chart.tab.medications"),
    },
    Words {
        tab: Tab::Documents,
        id: "documents",
        label: message!("chart.tab.documents"),
    },
    Words {
        tab: Tab::CareTeam,
        id: "care-team",
        label: message!("chart.tab.careTeam"),
    },
    Words {
        tab: Tab::Problems,
        id: "problems",
        label: message!("chart.tab.problems"),
    },
    Words {
        tab: Tab::Allergies,
        id: "allergies",
        label: message!("chart.tab.allergies"),
    },
    Words {
        tab: Tab::Immunisations,
        id: "immunisations",
        label: message!("chart.tab.immunisations"),
    },
    Words {
        tab: Tab::Vitals,
        id: "vitals",
        label: message!("chart.tab.vitals"),
    },
];

/// What the address of a chart says.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    tab: Tab,
}

/// The address of a chart.
pub(crate) fn of(patient: Uuid) -> String {
    format!("/patients/{patient}")
}

/// The address of one of its sections.
pub(crate) fn at(patient: Uuid, tab: Tab) -> String {
    address(&of(patient), &Shown { tab })
}

/// Everything that the numbers on the tabs count, and the names in it.
struct Chart {
    record: Record,
    staff: Staff,
    reports: Answer<Vec<ReportAnswer>>,
    documents: Answer<Vec<DocumentAnswer>>,
    immunisations: Answer<Vec<ImmunisationAnswer>>,
}

pub(crate) async fn show(visit: Visit, Id(patient): Id, Asked(shown): Asked<Shown>) -> Answer {
    let t = visit.t;
    let record = Record::read(&visit, patient).await?;
    let (staff, reports, documents, immunisations) = tokio::join!(
        Staff::read(&visit),
        rows::<ReportAnswer>(&visit, orders::RESULTS, patient),
        rows::<DocumentAnswer>(&visit, inbox::DOCUMENTS, patient),
        rows::<ImmunisationAnswer>(&visit, clinical::IMMUNISATIONS, patient),
    );
    let chart = Chart {
        record,
        staff,
        reports: or_missing(reports)?.map(|mut reports| {
            results::newest_first(&mut reports);
            reports
        }),
        documents: or_missing(documents)?,
        immunisations: or_missing(immunisations)?,
    };
    let panel = panel(&visit, &chart, shown.tab).await?;
    let to_open = chart.record.visits.as_ref().ok();
    let to_open = to_open.and_then(|visited| visits::to_open(visited, today(&visit)));
    let note = to_open.map(|note| visits::note(note.id));
    let name = &chart.record.patient.name;
    let body = html! {
        div class="or-chart-tabs" role="tablist" aria-label=(say!(t, "chart.tabs.label")) {
            @for one in &TABS {
                @let is_shown = one.tab == shown.tab;
                a id={ "chart-tab-" (one.id) } role="tab" href=(at(patient, one.tab))
                    class={ "or-chart-tabs__tab" @if is_shown { " or-chart-tabs__tab--selected" } }
                    aria-selected=(is_shown) aria-controls=[is_shown.then(|| format!("chart-panel-{}", one.id))] {
                    (t.text(one.label))
                    @if let Some(count) = count(&chart, one.tab) {
                        span class="or-chart-tabs__count" { (t.number(count as u64)) }
                    }
                }
            }
        }
        @for one in TABS.iter().filter(|one| one.tab == shown.tab) {
            div id={ "chart-panel-" (one.id) } class="or-chart-panel" role="tabpanel" tabindex="0"
                aria-labelledby={ "chart-tab-" (one.id) } { (panel) }
        }
    };
    Ok(Page {
        tab: say!(
            t,
            "chart.page.titleForPatient",
            name = tab_name(&chart.record)
        ),
        actions: Some(actions(t, note.as_deref())),
        rail: Some(rail::beside(&visit, &chart.record)),
        commands: Some(commands(t, &chart.record, note.as_deref())),
        ..Page::new(name.full(), body)
    })
}

/// The patient in the tab of the browser. The family name comes first, because it is often all that is left of it when
/// somebody has nine charts open.
pub(crate) fn tab_name(record: &Record) -> String {
    let name = &record.patient.name;
    format!("{}, {}", name.family.to_uppercase(), name.called())
}

/// How many there are, for the sections that are lists. It is left out when the list did not come: the section says why,
/// and a nought here would say that there are none.
fn count(chart: &Chart, tab: Tab) -> Option<usize> {
    fn rows<T>(answer: &Answer<Vec<T>>) -> Option<usize> {
        answer.as_ref().ok().map(Vec::len)
    }
    let record = &chart.record;
    match tab {
        Tab::Summary | Tab::CareTeam | Tab::Vitals => None,
        Tab::Visits => rows(&record.visits),
        Tab::Results => chart
            .reports
            .as_ref()
            .ok()
            .map(|reports| results::count(reports)),
        // The section has a table for what they take and one for what was prescribed here.
        Tab::Medications => Some(rows(&record.medicines)? + rows(&record.prescriptions)?),
        Tab::Documents => rows(&chart.documents),
        Tab::Problems => rows(&record.problems),
        Tab::Allergies => rows(&record.allergies),
        Tab::Immunisations => rows(&chart.immunisations),
    }
}

/// Whether nothing at all is known, and nobody expects them today. It takes every list of the chart to say so: one that
/// did not come may have something in it.
async fn is_blank(visit: &Visit, chart: &Chart) -> Answer<bool> {
    fn is_empty<T>(rows: &Answer<Vec<T>>) -> bool {
        rows.as_ref().is_ok_and(Vec::is_empty)
    }
    let (record, today) = (&chart.record, today(visit));
    let is_nobody_expected = |booked: &Vec<AppointmentAnswer>| {
        let mut days = booked.iter().map(|one| one.start.day());
        days.all(|day| day != today)
    };
    // These three have no number, and every other section is a list.
    let mut lists = TABS
        .iter()
        .filter(|one| !matches!(one.tab, Tab::Summary | Tab::CareTeam | Tab::Vitals));
    let has_nothing = lists.all(|one| count(chart, one.tab) == Some(0))
        && record.visits_elsewhere == 0
        && record.balance.as_ref().is_none_or(|balance| {
            let balance = balance.as_ref();
            balance.is_ok_and(|balance| balance.statement_count == 0)
        })
        && record.appointments.as_ref().is_ok_and(is_nobody_expected);
    // The vital signs are only read here when they alone could say otherwise.
    Ok(has_nothing
        && is_empty(&or_missing(
            vitals::measured(visit, record.patient.id).await,
        )?))
}

async fn panel(visit: &Visit, chart: &Chart, tab: Tab) -> Answer<Html> {
    let (t, record) = (visit.t, &chart.record);
    match tab {
        Tab::Summary if is_blank(visit, chart).await? => Ok(nothing(t, &NO_HISTORY)),
        Tab::Summary => {
            // Three values are shown there, and every report has one at least.
            let newest = chart.reports.as_ref().map_err(Clone::clone).map(|reports| {
                let counting = reports.iter().filter(|report| results::holds(report));
                counting.take(3).cloned().collect::<Vec<_>>()
            });
            let found = match newest {
                Ok(newest) => or_missing(results::read(visit, &newest).await)?,
                Err(failure) => Err(failure),
            };
            Ok(summary::panel(visit, record, &chart.staff, &found))
        }
        Tab::Visits => list(
            visit,
            say!(t, "chart.subject.visits"),
            &record.visits,
            |visited| match visited.is_empty() && record.visits_elsewhere == 0 {
                true => nothing(t, &NO_VISITS),
                false => visits::panel(t, record, &chart.staff, visited),
            },
        ),
        Tab::Results => {
            let found = match &chart.reports {
                Ok(reports) => results::read(visit, reports).await,
                Err(failure) => Err(failure.clone()),
            };
            visit.part(
                say!(t, "chart.subject.results"),
                found,
                |found| match found.is_empty() {
                    true => nothing(t, &NO_RESULTS),
                    false => results::panel(t, &found),
                },
            )
        }
        Tab::Medications => medicines::panel(visit, record, &chart.staff),
        Tab::Documents => list(
            visit,
            say!(t, "chart.subject.documents"),
            &chart.documents,
            |filed| match filed.is_empty() {
                true => no_documents(t),
                false => documents::panel(visit, filed),
            },
        ),
        Tab::CareTeam => Ok(care_team(t)),
        Tab::Problems => list(
            visit,
            say!(t, "chart.subject.problems"),
            &record.problems,
            |known| problems::panel(t, record, known),
        ),
        Tab::Allergies => list(
            visit,
            say!(t, "chart.subject.allergies"),
            &record.allergies,
            |known| allergies::panel(t, record, known),
        ),
        Tab::Immunisations => list(
            visit,
            say!(t, "chart.subject.immunisations"),
            &chart.immunisations,
            |given| immunisations::panel(t, record, given),
        ),
        Tab::Vitals => vitals::panel(visit, record).await,
    }
}

/// A section that is a list, or that it did not come.
fn list<T>(
    visit: &Visit,
    subject: &str,
    rows: &Answer<Vec<T>>,
    draw: impl FnOnce(&[T]) -> Html,
) -> Answer<Html> {
    visit.part(subject, rows.as_ref().map_err(Clone::clone), |rows| {
        draw(rows)
    })
}

/// What stands in a section that is empty, why, and one way to go on. An empty panel looks as if it had not loaded.
pub(crate) struct Nothing {
    pub icon: Icon,
    pub title: Message,
    pub message: Message,
    pub action: Message,
    pub address: &'static str,
    pub variant: ButtonVariant,
}

const NO_HISTORY: Nothing = Nothing {
    icon: Icon::NotebookPen,
    title: message!("chart.empty.summary.title"),
    message: message!("chart.empty.summary.message"),
    action: message!("chart.empty.summary.action"),
    address: "/schedule",
    variant: ButtonVariant::Primary,
};

const NO_VISITS: Nothing = Nothing {
    icon: Icon::CalendarDays,
    title: message!("chart.empty.visits.title"),
    message: message!("chart.empty.visits.message"),
    action: message!("chart.empty.visits.action"),
    address: "/schedule",
    variant: ButtonVariant::Primary,
};

const NO_RESULTS: Nothing = Nothing {
    icon: Icon::FlaskConical,
    title: message!("chart.empty.results.title"),
    message: message!("chart.empty.results.message"),
    action: message!("chart.empty.results.action"),
    address: "/results",
    variant: ButtonVariant::Secondary,
};

pub(crate) fn nothing(t: Language, nothing: &Nothing) -> Html {
    html! {
        (EmptyState {
            icon: Some(nothing.icon),
            title: t.text(nothing.title),
            message: t.text(nothing.message),
            action: Some(html! {
                (Button {
                    label: t.text(nothing.action),
                    variant: nothing.variant,
                    press: Press::Open(nothing.address),
                    ..Button::default()
                })
            }),
        })
    }
}

/// No page adds a document yet, so there is none to go on to.
fn no_documents(t: Language) -> Html {
    html! {
        (EmptyState {
            icon: Some(Icon::FileText),
            title: say!(t, "chart.empty.documents.title"),
            message: say!(t, "chart.empty.documents.message"),
            ..EmptyState::default()
        })
    }
}

/// What the API gives to the pages does not have it yet. The section says that and not that there is nobody: the practice
/// may well have written down who looks after them.
fn care_team(t: Language) -> Html {
    let subject = say!(t, "chart.subject.careTeam");
    html! {
        (EmptyState {
            icon: Some(Icon::Users),
            title: say!(t, "common.error.notBuilt.title"),
            message: &say!(t, "common.error.notBuilt.message", subject = subject),
            ..EmptyState::default()
        })
    }
}

fn actions(t: Language, note: Option<&str>) -> Html {
    html! {
        (Button {
            label: say!(t, "chart.action.printSummary"),
            icon: Some(Icon::Printer),
            variant: ButtonVariant::Secondary,
            press: Press::Print,
            ..Button::default()
        })
        @if let Some(note) = note {
            (Button {
                label: say!(t, "chart.action.openVisitNote"),
                icon: Some(Icon::NotebookPen),
                press: Press::Open(note),
                ..Button::default()
            })
        }
    }
}

fn commands(t: Language, record: &Record, note: Option<&str>) -> Html {
    let patient = record.patient.id;
    let to_record = [
        (
            "allergy",
            say!(t, "chart.allergies.add"),
            allergies::new(patient),
        ),
        (
            "problem",
            say!(t, "chart.problems.add"),
            problems::new(patient),
        ),
        (
            "medication",
            say!(t, "chart.medications.add"),
            medicines::new(patient),
        ),
        (
            "immunisation",
            say!(t, "chart.immunisations.add"),
            immunisations::new(patient),
        ),
        ("vitals", say!(t, "chart.vitals.add"), vitals::new(patient)),
    ];
    html! {
        @if let Some(note) = note {
            (Command {
                words: say!(t, "chart.command.openNote.keywords"),
                ..Command::new(
                    "chart-open-note",
                    Icon::NotebookPen,
                    say!(t, "chart.summary.openVisitNote"),
                    Press::Open(note),
                )
            })
        }
        @for (id, label, address) in to_record.iter().filter(|_| record.is_open()) {
            (Command {
                words: say!(t, "chart.command.add.keywords"),
                ..Command::new(&format!("chart-add-{id}"), Icon::Plus, label, Press::Open(address))
            })
        }
        @for one in &TABS {
            @let name = t.text(one.label).to_lowercase();
            (Command {
                words: &format!("{}, {name}", say!(t, "chart.command.showTab.keywords")),
                ..Command::new(
                    &format!("chart-tab-{}", one.id),
                    Icon::PanelTop,
                    &say!(t, "chart.command.showTab", tab = name.as_str()),
                    Press::Open(&at(patient, one.tab)),
                )
            })
        }
        (Command {
            words: say!(t, "chart.command.print.keywords"),
            ..Command::new("chart-print", Icon::Printer, say!(t, "chart.command.print"), Press::Print)
        })
    }
}

/// The way to a form that records something, for as long as something may be recorded.
pub(crate) fn add(record: &Record, label: &str, address: &str) -> Html {
    html! {
        @if record.is_open() {
            div class="or-chart-actions" { (adds(label, address)) }
        }
    }
}

fn adds(label: &str, address: &str) -> Html {
    html! {
        (Button {
            label,
            icon: Some(Icon::Plus),
            variant: ButtonVariant::Secondary,
            press: Press::Open(address),
            ..Button::default()
        })
    }
}

/// A section in which nothing is recorded yet: its title, what that means, and the way to the form for the first one.
pub(crate) fn nothing_yet(
    record: &Record,
    icon: Icon,
    [title, message, add]: [&str; 3],
    address: &str,
) -> Html {
    html! {
        (EmptyState {
            icon: Some(icon),
            title,
            message,
            action: record.is_open().then(|| adds(add, address)),
        })
    }
}

/// The texts of a section with two lists: what counts now, and everything else.
pub(crate) struct Lists {
    pub title: Message,
    /// What stands there while nothing counts.
    pub nothing: Message,
    /// The id of the list and its caption.
    pub now: (&'static str, Message),
    pub others_title: Message,
    pub others: (&'static str, Message),
}

impl Lists {
    /// Both of them as `table` draws one from its id, its caption and its rows. The second one is there when it has any.
    pub fn draw<T>(
        &self,
        t: Language,
        now: &[&T],
        others: &[&T],
        table: impl Fn(&str, &str, &[&T]) -> Html,
    ) -> Html {
        let list = |(id, caption): (&str, Message), rows| table(id, t.text(caption), rows);
        html! {
            (Card {
                title: t.text(self.title),
                body: match now {
                    [] => html! { p class="or-body" { (t.text(self.nothing)) } },
                    now => list(self.now, now),
                },
                ..Card::default()
            })
            @if !others.is_empty() {
                (Card { title: t.text(self.others_title), body: list(self.others, others), ..Card::default() })
            }
        }
    }
}

/// The columns of a table, with one more that leads to the form for each row when something can be changed here.
pub(crate) fn changeable<'a, Row>(
    t: Language,
    columns: impl IntoIterator<Item = Column<'a, Row>>,
    link: Option<&'a dyn Fn(&Row) -> Html>,
) -> Vec<Column<'a, Row>> {
    let links = link.map(|link| Column {
        header: say!(t, "chart.column.change"),
        cell: link,
        ..Column::default()
    });
    columns.into_iter().chain(links).collect()
}

/// The link in a row that leads to the form for it. Its name says which row that is.
pub(crate) fn change(t: Language, name: &str, address: &str) -> Html {
    html! {
        (Button {
            label: say!(t, "chart.action.change"),
            name: &say!(t, "chart.action.changeOf", name = name),
            icon: Some(Icon::Pencil),
            variant: ButtonVariant::Ghost,
            size: Size::Small,
            press: Press::Open(address),
            ..Button::default()
        })
    }
}
