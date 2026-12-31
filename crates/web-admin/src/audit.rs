//! The audit trail: who looked at what, who changed what and when, with filters to find something in it, and the check
//! that nobody has changed it since.

use maud::{Html, html};
use openrunic_api_core::{Direction, Flag, Page as Rows, Paging};
use openrunic_api_patients::path::PATIENTS;
use openrunic_api_patients::patients::{PatientAnswer, PatientQuery};
use openrunic_api_platform::audit::{
    AuditEventAnswer, AuditQuery, AuditSort, CHECKED, VerificationAnswer, VerificationQuery,
};
use openrunic_api_platform::path;
use openrunic_app_core::{
    Answer, Asked, Change, Command, Failure, Form, Mistakes, Page, PostForm, Reply, Visit, address,
    field, format, name,
};
use openrunic_i18n::{Language, counted, say};
use openrunic_schema::{Day, Instant};
use openrunic_ui::{
    Alert, AlertTone, Align, Badge, BadgeTone, Button, ButtonVariant, Card, Checkbox, Column,
    EmptyState, Icon, Input, InputKind, Press, Size, Table, Tag,
};
use openrunic_web_reports::shared::{breadcrumb, filter_bar};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::event;
use crate::export;
use crate::trail::{self, ACTIONS, PURPOSES, People};
use crate::users;

/// The address of the trail.
pub(crate) const AUDIT: &str = "/admin/audit";

/// The id of the form with the filters, and the beginning of the ids in it.
const FILTERS: &str = "filters";

/// The same for the MRN, which is sent by itself.
const CHART: &str = "chart";

/// How many events are on a page. The API does not give more at once.
const EVENTS: u32 = 100;

/// Which events are shown.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Shown {
    from: Option<Day>,
    to: Option<Day>,
    actor: Option<String>,
    action: Option<String>,
    purpose: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    breakglass: bool,
    /// Whose chart it was.
    patient: Option<Uuid>,
    /// Which page of them. The first has no number.
    page: Option<u64>,
    /// The number of the newest event when somebody turned the first page.
    up_to: Option<i64>,
}

impl Shown {
    /// The days that are shown, both of them included: those that were asked for, or else the month in which somebody
    /// looks.
    pub(crate) fn period(&self, visit: &Visit) -> (Day, Day) {
        let today = Instant::from(visit.now).day();
        let first = || Day::from(today.first_of_month());
        let last = || Day::from(today.last_of_month());
        (
            self.from.unwrap_or_else(first),
            self.to.unwrap_or_else(last),
        )
    }

    /// What the API is asked for, the newest first.
    pub(crate) fn query(&self, visit: &Visit, paging: Paging) -> AuditQuery {
        let (from, to) = self.period(visit);
        // The API leaves out the moment at which the time ends, so this is the one at which the next day begins.
        let after = to.tomorrow().map_or(to, Day::from);
        AuditQuery {
            paging,
            patient_id: self.patient,
            actor_id: self.actor.clone(),
            action: self.action.clone(),
            breakglass: self.breakglass.then_some(Flag::True),
            purpose_of_use: self.purpose.clone(),
            from: Some(from.begins()),
            to: Some(after.begins()),
            up_to_seq: self.up_to,
            sort: AuditSort::Seq,
            order: Direction::Desc,
            ..AuditQuery::default()
        }
    }

    /// The same events as these, whatever is written down from now on. Whoever reads the trail is written down in it as
    /// well, and each new event would move an old one from its page to the next.
    ///
    /// Only the first page has the newest of all in it. A later one has its number from the address.
    pub(crate) fn as_of(&self, events: &Rows<AuditEventAnswer>) -> Self {
        let newest = events.first().filter(|_| events.page.page == 1);
        let newest = newest.and_then(|event| event.seq.parse().ok());
        Self {
            up_to: self.up_to.or(newest),
            ..self.clone()
        }
    }

    /// The same on the first page, which is always the one with the newest events.
    fn on_the_first_page(&self) -> Self {
        Self {
            page: None,
            up_to: None,
            ..self.clone()
        }
    }

    /// The same days, and nothing else that is asked for.
    fn days(&self) -> Self {
        Self {
            from: self.from,
            to: self.to,
            ..Self::default()
        }
    }
}

/// Whether the chain is to be checked. It stands in the address, but not among the filters: what was found is true for the
/// moment at which somebody asked, and is gone with the next thing that they look for.
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Checking {
    check: bool,
    /// The number of the event after which it goes on, and the hash of that one.
    after: Option<i64>,
    hash: Option<String>,
}

/// The address that checks the chain.
pub(crate) fn check(shown: &Shown) -> String {
    let from_the_first_on = Checking {
        check: true,
        ..Checking::default()
    };
    address(&address(AUDIT, shown), &from_the_first_on)
}

/// The address that goes on where a check has ended.
fn go_on(shown: &Shown, found: &VerificationAnswer) -> String {
    let after = Checking {
        check: true,
        after: found.tail_seq.as_deref().and_then(|seq| seq.parse().ok()),
        hash: found.tail_hash.clone(),
    };
    address(&address(AUDIT, shown), &after)
}

/// Whose chart somebody asks for. An MRN names a patient, so it is sent like a form and never written into an address.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Wanted {
    mrn: String,
    /// Whether somebody has sent it, and is not in the middle of typing it.
    find: bool,
}

/// What stands on the page beside the list.
#[derive(Default)]
pub(crate) struct Beside<'a> {
    /// The MRN as somebody has just typed it.
    pub(crate) typed: Option<&'a Form<'a, Wanted>>,
    /// The event that is open.
    pub(crate) event: Option<&'a AuditEventAnswer>,
    /// What the check of the chain has found.
    pub(crate) check: Option<Answer<VerificationAnswer>>,
    /// Why nobody knows whose chart is asked for. There is no trail to show then.
    pub(crate) unknown: Option<Failure>,
}

pub(crate) async fn show(
    visit: Visit,
    Asked(shown): Asked<Shown>,
    Asked(checking): Asked<Checking>,
) -> Answer {
    let check = if checking.check {
        let after = VerificationQuery {
            after_seq: checking.after,
            after_hash: checking.hash,
        };
        Some(visit.find(path::VERIFICATION, &after).await)
    } else {
        None
    };
    let beside = Beside {
        check,
        ..Beside::default()
    };
    page(&visit, &shown, beside).await
}

/// Finds the patient with the MRN that somebody types. From then on the address has their identifier.
pub(crate) async fn ask(Asked(asked): Asked<Shown>, change: Change<Wanted>) -> Answer<Reply> {
    let mut mistakes = Mistakes::default();
    let mut shown = Shown {
        patient: None,
        ..asked.on_the_first_page()
    };
    let mut unknown = None;
    let mrn = format::mrn(&change.values.mrn);
    if !mrn.is_empty() {
        // Nobody has this identifier. Until a patient is found there are no events on the page and in the file, because
        // those of everybody would look like the answer.
        shown.patient = Some(Uuid::nil());
        let query = PatientQuery {
            mrn: Some(mrn),
            ..PatientQuery::default()
        };
        let found: Answer<Rows<PatientAnswer>> = change.find(PATIENTS, &query).await;
        match found {
            Err(failure) => unknown = Some(failure),
            Ok(found) => match found.first() {
                Some(patient) => shown.patient = Some(patient.id),
                None => {
                    let nobody = say!(change.t, "admin.audit.filter.mrnUnknown");
                    mistakes.at(name!(change.values.mrn), nobody);
                }
            },
        }
    }
    let is_sent = change.values.find;
    let form = if is_sent {
        change.form(&mistakes)
    } else {
        change.form_so_far(&mistakes)
    };
    let form = form.named(CHART);
    let beside = Beside {
        typed: Some(&form),
        unknown,
        ..Beside::default()
    };
    let page = page(&change, &shown, beside).await?;
    if is_sent && !mistakes.is_empty() {
        change.again(&mistakes, page)
    } else {
        change.ask(page)
    }
}

/// What the trail says to the question of somebody.
struct Trail {
    events: Rows<AuditEventAnswer>,
    /// How many of all that were found are emergency access.
    emergencies: u64,
    people: People,
}

impl Trail {
    async fn of(visit: &Visit, shown: &Shown, open: Option<&AuditEventAnswer>) -> Answer<Self> {
        let on = |page| {
            let paging = Paging {
                page,
                page_size: EVENTS,
                ..Paging::default()
            };
            shown.query(visit, paging)
        };
        let asked = on(shown.page.unwrap_or(1).max(1));
        let (events, me) = tokio::join!(
            visit.find::<Rows<AuditEventAnswer>>(path::AUDIT, &asked),
            visit.get(path::ME),
        );
        let (mut events, me) = (events?, me?);
        // An address that somebody has kept can name a page that is not there any more. The last one is.
        if events.is_empty() && events.page.total > 0 {
            events = visit
                .find(path::AUDIT, &on(events.page.total_pages))
                .await?;
        }
        // This comes second, so that whoever may not read the trail is refused once for one look at it.
        let emergencies = if shown.breakglass {
            events.page.total
        } else {
            let emergencies = AuditQuery {
                breakglass: Some(Flag::True),
                ..shown.query(visit, Paging::default())
            };
            let found: Rows<AuditEventAnswer> = visit.find(path::AUDIT, &emergencies).await?;
            found.page.total
        };
        let mut named = events.data.clone();
        named.extend(open.cloned());
        Ok(Self {
            people: People::of(visit, &me, &named, shown.patient).await?,
            emergencies,
            events,
        })
    }
}

/// The trail, and beside it what `beside` says.
pub(crate) async fn page(visit: &Visit, shown: &Shown, beside: Beside<'_>) -> Answer {
    let t = visit.t;
    let trail = match beside.unknown {
        Some(failure) => Err(failure),
        None => Trail::of(visit, shown, beside.event).await,
    };
    let known = trail.as_ref().ok();
    // Whoever cannot read the trail is offered neither a file of it nor the check: both would be refused as well.
    let fits = known.is_some_and(|trail| trail.events.page.total <= export::MOST);
    let notice = notice(visit, shown, beside.check, known.is_some())?;
    let filters = filters(visit, shown, known, beside.typed);
    let drawer = known
        .zip(beside.event)
        .map(|(trail, event)| event::drawer(t, shown, event, &trail.people));
    let subject = say!(t, "admin.audit.subject");
    let draw = |trail: Trail| list(visit, shown, &trail);
    let list = match beside.typed {
        Some(form) => form.part(visit, subject, trail, draw)?,
        None => visit.part(subject, trail, draw)?,
    };
    let label = say!(t, "admin.areas.audit.label");
    let file = address(export::FILE, shown);
    // Whoever looks into one chart asks about that one. Everything else that is chosen would only hide some of them.
    let emergencies = Shown {
        breakglass: true,
        patient: shown.patient,
        ..shown.days()
    };
    Ok(Page {
        breadcrumb: breadcrumb(t, (label, AUDIT), None),
        description: say!(t, "admin.audit.description").to_owned(),
        actions: fits.then(|| {
            html! {
                (Button {
                    label: say!(t, "admin.audit.export"),
                    variant: ButtonVariant::Secondary,
                    icon: Some(Icon::Download),
                    press: Press::Download(&file),
                    ..Button::default()
                })
            }
        }),
        commands: Some(html! {
            @if fits {
                (Command {
                    words: say!(t, "admin.audit.command.export.keywords"),
                    ..Command::new(
                        "export",
                        Icon::Download,
                        say!(t, "admin.audit.command.export"),
                        Press::Download(&file),
                    )
                })
            }
            (Command {
                words: say!(t, "admin.audit.command.breakglass.keywords"),
                ..Command::new(
                    "breakglass",
                    Icon::ShieldAlert,
                    say!(t, "admin.audit.command.breakglass"),
                    Press::Open(&address(AUDIT, &emergencies)),
                )
            })
        }),
        ..Page::new(
            label,
            html! {
                (notice)
                (filters)
                (list)
                @if let Some(drawer) = drawer { (drawer) }
            },
        )
    })
}

/// What this record is, and whether it is in order, for whoever has asked.
fn notice(
    visit: &Visit,
    shown: &Shown,
    found: Option<Answer<VerificationAnswer>>,
    can_check: bool,
) -> Answer<Html> {
    let t = visit.t;
    let is_in_order = matches!(&found, Some(Ok(found)) if found.valid && found.complete);
    let found = found
        .map(|found| {
            visit.part(say!(t, "admin.audit.check.subject"), found, |it| {
                checked(t, shown, &it)
            })
        })
        .transpose()?;
    Ok(html! {
        (Card {
            class: "or-notice or-notice--read-only",
            body: html! {
                p class="or-body" {
                    strong { (say!(t, "admin.audit.readOnly.title")) } " "
                    (say!(t, "admin.audit.readOnly.body"))
                }
                div class="or-cell-chips" {
                    @if is_in_order {
                        (Badge {
                            label: say!(t, "admin.audit.chip.hashVerified"),
                            tone: BadgeTone::Success,
                            ..Badge::default()
                        })
                    }
                    (Tag { label: say!(t, "admin.audit.chip.readOnly"), ..Tag::default() })
                    @if can_check {
                        (Button {
                            label: say!(t, "admin.audit.check"),
                            variant: ButtonVariant::Ghost,
                            size: Size::Small,
                            icon: Some(Icon::ShieldCheck),
                            press: Press::Open(&check(shown)),
                            ..Button::default()
                        })
                    }
                }
                @if let Some(found) = found { (found) }
            },
            ..Card::default()
        })
    })
}

/// What the check has found, and how far it went. "In order" without that would promise more than was looked at.
fn checked(t: Language, shown: &Shown, found: &VerificationAnswer) -> Html {
    let last = found.tail_seq.as_deref().unwrap_or_default();
    let broken = found.broken_at_seq.as_deref().unwrap_or_default();
    let reason = found.reason.as_deref().unwrap_or_default();
    html! {
        @if !found.valid {
            (Alert {
                title: &say!(t, "admin.audit.check.broken.title", sequence = broken),
                message: &say!(t, "admin.audit.check.broken.message", reason = reason),
                ..Alert::new(AlertTone::Danger, say!(t, "admin.audit.check.danger"))
            })
        } @else if found.tail_seq.is_none() {
            p class="or-small" { (say!(t, "admin.audit.check.nothing")) }
        } @else {
            p class="or-small" {
                (counted!(
                    t,
                    "admin.audit.check.checked.one",
                    "admin.audit.check.checked.other",
                    found.checked,
                    last = last
                ))
                @if !found.complete {
                    " " (say!(t, "admin.audit.check.partly", most = t.number(CHECKED)))
                }
            }
            @if !found.complete {
                (Button {
                    label: say!(t, "admin.audit.check.next"),
                    variant: ButtonVariant::Ghost,
                    size: Size::Small,
                    press: Press::Open(&go_on(shown, found)),
                    ..Button::default()
                })
            }
        }
        @if !found.recorded { p class="or-small" { (say!(t, "admin.audit.check.notRecorded")) } }
    }
}

/// The first and the last day that are shown, as a browser writes them.
struct Days {
    from: String,
    to: String,
}

/// The filters. An address says what is chosen, and only the MRN is a form of its own.
fn filters(
    visit: &Visit,
    shown: &Shown,
    trail: Option<&Trail>,
    typed: Option<&Form<'_, Wanted>>,
) -> Html {
    let t = visit.t;
    let (from, to) = shown.period(visit);
    let days = Days {
        from: from.to_string(),
        to: to.to_string(),
    };
    let days = Form::new(&days).named(FILTERS);
    let from = field!(days.from);
    let to = field!(days.to);
    let form = Form::new(shown).named(FILTERS);
    let actor = field!(form.actor);
    let action = field!(form.action);
    let purpose = field!(form.purpose);
    let breakglass = field!(form.breakglass);
    let people = trail.map(|trail| &trail.people);
    let patient = people.and_then(|people| people.patient(shown.patient));
    let sees_patients = people.is_some_and(|people| people.sees_patients);
    let known = Wanted {
        mrn: patient
            .map(|patient| format::mrn(&patient.mrn))
            .unwrap_or_default(),
        find: false,
    };
    let known = Form::new(&known).named(CHART);
    let chart = typed.unwrap_or(&known);
    let anyone = say!(t, "admin.audit.filter.anyone");
    let any_action = say!(t, "admin.audit.filter.anyAction");
    let any_purpose = say!(t, "admin.audit.filter.anyPurpose");
    // The patient is not in it: the MRN beside it says who that is, and while somebody types, the browser takes an answer
    // only when the form in it still goes to the same address.
    let there = Shown {
        patient: None,
        ..shown.on_the_first_page()
    };
    let there = address(AUDIT, &there);
    let fields = html! {
        form id=(FILTERS) class="or-filterbar__form" method="get" action=(AUDIT) data-live {
            (Input { kind: InputKind::Date, ..from.input(say!(t, "admin.audit.filter.from")) })
            (Input { kind: InputKind::Date, ..to.input(say!(t, "admin.audit.filter.to")) })
            (actor.select(say!(t, "admin.audit.filter.actor"), choices(anyone, actors(shown, trail))))
            (action.select(say!(t, "admin.audit.filter.action"), choices(any_action, actions(t, shown, trail))))
            (purpose.select(say!(t, "admin.audit.filter.purpose"), choices(any_purpose, purposes(t, shown))))
            (breakglass.checkbox(say!(t, "admin.audit.filter.breakglassOnly")))
            @match shown.patient {
                // The MRN is not in the field beside it, because whoever looks may not know it or nobody has it. Something
                // has to say that these are not all the events, and to take that back.
                Some(chart) if patient.is_none() && typed.is_none() => (Checkbox {
                    label: say!(t, "admin.audit.filter.oneChart"),
                    name: "patient",
                    id: "filters-patient",
                    value: &chart.to_string(),
                    checked: true,
                    ..Checkbox::default()
                }),
                // An MRN that nobody has goes on finding nothing when another filter is changed.
                Some(_) if trail.is_some() => (field!(form.patient).hidden()),
                _ => {}
            }
            (Button {
                label: say!(t, "admin.action.apply"),
                variant: ButtonVariant::Secondary,
                alone: true,
                ..Button::default()
            })
        }
        @if sees_patients || typed.is_some() {
            (PostForm {
                live: &there,
                class: "or-filterbar__form",
                ..PostForm::new(t, chart, &there, html! {
                    (Input {
                        mono: true,
                        placeholder: "OR-100482",
                        autocomplete: "off",
                        ..field!(chart.mrn).input(say!(t, "admin.audit.filter.mrn"))
                    })
                    // Enter presses it, also where nobody sees it.
                    (Button {
                        label: say!(t, "admin.audit.filter.find"),
                        variant: ButtonVariant::Secondary,
                        alone: true,
                        press: Press::SubmitAs { name: "find", value: "true" },
                        ..Button::default()
                    })
                })
            })
        }
    };
    let summary = trail.map_or_else(String::new, |trail| found(t, trail));
    let file = trail.map(|trail| trail.events.page.total).map(|total| {
        html! {
            @if total > export::MOST {
                p class="or-small" { (export::too_many(t, total)) }
            } @else {
                (Button {
                    label: say!(t, "admin.audit.exportCsv"),
                    variant: ButtonVariant::Ghost,
                    size: Size::Small,
                    icon: Some(Icon::Download),
                    press: Press::Download(&address(export::FILE, shown)),
                    ..Button::default()
                })
            }
        }
    });
    filter_bar(
        say!(t, "admin.audit.filter.label"),
        &fields,
        &summary,
        file.as_ref(),
    )
}

/// "42 events, 1 breakglass".
fn found(t: Language, trail: &Trail) -> String {
    let total = trail.events.page.total;
    if trail.emergencies == 0 {
        return counted!(
            t,
            "admin.audit.summary.one",
            "admin.audit.summary.other",
            total
        );
    }
    counted!(
        t,
        "admin.audit.summaryBreakglass.one",
        "admin.audit.summaryBreakglass.other",
        total,
        breakglass = t.number(trail.emergencies)
    )
}

/// A list to choose from, with "all of them" in front.
fn choices(all: &str, some: Vec<(String, String)>) -> Vec<(Option<String>, String)> {
    let some = some.into_iter().map(|(value, words)| (Some(value), words));
    std::iter::once((None, all.to_owned()))
        .chain(some)
        .collect()
}

/// Adds what was chosen when it is not among the choices, or the list would say that everything is shown.
fn with_chosen(mut some: Vec<(String, String)>, chosen: Option<&String>) -> Vec<(String, String)> {
    if let Some(chosen) = chosen
        && !some.iter().any(|(value, _)| value == chosen)
    {
        some.push((chosen.clone(), chosen.clone()));
    }
    some
}

/// Everybody who works here, or who is named on the page when somebody may not see the staff.
fn actors(shown: &Shown, trail: Option<&Trail>) -> Vec<(String, String)> {
    let mut actors = Vec::new();
    if let Some(Trail { events, people, .. }) = trail {
        let staff = people.staff.iter();
        actors.extend(staff.map(|user| (user.id.to_string(), users::name(user))));
        let is_chosen = |event: &&AuditEventAnswer| Some(&event.actor_id) == shown.actor.as_ref();
        let named = events
            .iter()
            .filter(|it| people.staff.is_empty() || is_chosen(it));
        for event in named {
            if !actors.iter().any(|(id, _)| *id == event.actor_id) {
                actors.push((event.actor_id.clone(), people.actor(event)));
            }
        }
    }
    with_chosen(actors, shown.actor.as_ref())
}

/// What the API writes down by itself, whatever else is on the page, and what was chosen.
fn actions(t: Language, shown: &Shown, trail: Option<&Trail>) -> Vec<(String, String)> {
    let written = ACTIONS.iter().map(|(code, _)| *code);
    let events = trail.iter().flat_map(|trail| trail.events.iter());
    let on_the_page = events.map(|event| event.action.as_str());
    let mut codes: Vec<&str> = Vec::new();
    for code in written.chain(on_the_page).chain(shown.action.as_deref()) {
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    let choice = |code: &str| (code.to_owned(), trail::choice(t, code));
    codes.into_iter().map(choice).collect()
}

fn purposes(t: Language, shown: &Shown) -> Vec<(String, String)> {
    let purposes = PURPOSES.iter();
    let purposes = purposes.map(|(code, word)| ((*code).to_owned(), t.text(*word).to_owned()));
    with_chosen(purposes.collect(), shown.purpose.as_ref())
}

fn list(visit: &Visit, shown: &Shown, trail: &Trail) -> Html {
    let t = visit.t;
    if trail.events.page.total == 0 {
        return html! {
            (EmptyState {
                title: say!(t, "admin.audit.empty.title"),
                message: say!(t, "admin.audit.empty.message"),
                icon: Some(Icon::ScrollText),
                action: Some(html! {
                    (Button {
                        label: say!(t, "admin.audit.empty.action"),
                        variant: ButtonVariant::Secondary,
                        press: Press::Open(&address(AUDIT, &shown.days())),
                        ..Button::default()
                    })
                }),
            })
        };
    }
    html! {
        (table(visit, shown, trail))
        (pages(t, shown, &trail.events))
    }
}

fn table(visit: &Visit, shown: &Shown, trail: &Trail) -> Html {
    let t = visit.t;
    let people = &trail.people;
    html! {
        (Table {
            caption: say!(t, "admin.audit.tableCaption"),
            id: "events",
            rows: &trail.events.data,
            row_id: &|event| format!("event-{}", event.id),
            columns: &[
                Column {
                    header: say!(t, "admin.audit.column.when"),
                    cell: &|event| html! {
                        span class="or-cell-stack" {
                            span class="or-small" { (format::recent_moment(t, *event.occurred_at, visit.now)) }
                            span class="or-caption or-mono" { "#" (event.seq) }
                        }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "admin.audit.column.actor"),
                    cell: &|event| html! {
                        span class="or-cell-stack" {
                            span class="or-body" { (people.actor(event)) }
                            span class="or-caption" { (trail::actor_kind(t, event)) }
                        }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "admin.audit.column.action"),
                    cell: &|event| html! {
                        span class="or-cell-stack" {
                            span class="or-small" { (trail::action(t, event)) }
                            @if trail::failed(event) {
                                span class="or-caption" { (say!(t, "admin.audit.failed")) }
                            }
                        }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "admin.audit.column.target"),
                    cell: &|event| {
                        let target = trail::target(event);
                        html! {
                            span class="or-cell-stack" {
                                span class="or-small" { (target) }
                                @if target != event.target_type {
                                    span class="or-caption" { (event.target_type) }
                                }
                            }
                        }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "admin.audit.column.patient"),
                    cell: &|event| html! {
                        @match people.whose(t, event) {
                            Err(why) => span class="or-caption" { (why) },
                            Ok(patient) => span class="or-cell-stack" {
                                span class="or-small" { (patient.name.full()) }
                                span class="or-caption or-mono" { (format::mrn(&patient.mrn)) }
                            },
                        }
                    },
                    ..Column::default()
                },
                Column {
                    header: say!(t, "admin.audit.column.purpose"),
                    cell: &|event| trail::purpose(t, event),
                    ..Column::default()
                },
                Column {
                    header: say!(t, "admin.audit.column.detail"),
                    align: Some(Align::Right),
                    cell: &|event| html! {
                        (Button {
                            label: &say!(t, "admin.audit.openEvent", sequence = event.seq),
                            variant: ButtonVariant::Ghost,
                            size: Size::Small,
                            press: Press::Open(&address(&event::event(event.id), shown)),
                            ..Button::default()
                        })
                    },
                    ..Column::default()
                },
            ],
        })
    }
}

/// Which of the events these are, and the way to the others. A trail that is longer than a page must not look as if this
/// were all.
fn pages(t: Language, shown: &Shown, events: &Rows<AuditEventAnswer>) -> Html {
    let (page, total) = (events.page.page, events.page.total);
    if events.page.total_pages <= 1 {
        return html! {};
    }
    let before = page.saturating_sub(1).saturating_mul(EVENTS.into());
    let window = say!(
        t,
        "admin.audit.window",
        first = t.number(before + 1),
        last = t.number(before + events.len() as u64),
        total = t.number(total),
    );
    let turn = |label: &'static str, page: u64| {
        let there = if page > 1 {
            Shown {
                page: Some(page),
                ..shown.as_of(events)
            }
        } else {
            shown.on_the_first_page()
        };
        html! {
            (Button {
                label,
                variant: ButtonVariant::Ghost,
                size: Size::Small,
                press: Press::Open(&address(AUDIT, &there)),
                ..Button::default()
            })
        }
    };
    html! {
        nav class="or-cell-chips" aria-label=(say!(t, "admin.audit.tableCaption")) {
            span class="or-small" { (window) }
            @if page > 1 { (turn(say!(t, "admin.audit.newer"), page - 1)) }
            @if page < events.page.total_pages { (turn(say!(t, "admin.audit.older"), page + 1)) }
        }
    }
}
