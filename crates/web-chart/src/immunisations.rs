//! The vaccines that a patient was given, and those that they were not.

use std::cmp::Reverse;

use maud::{Html, html};
use openrunic_api_clinical::immunisations::{
    ImmunisationAnswer, ImmunisationChange, NewImmunisation,
};
use openrunic_api_clinical::path;
use openrunic_app_core::{
    Answer, Change, Form, Id, Message, Mistakes, Page, Reply, Visit, field, format, name,
};
use openrunic_database::tables::clinical::ImmunizationStatus;
use openrunic_i18n::{self as i18n, Language, message, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, Column, EmptyState, Icon, Input, InputKind,
    Press, Table,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::chart::{Tab, add, at, change as link_to, changeable, of};
use crate::codes::{self, Lookup, Step};
use crate::record::{Record, or_missing, rows, today};
use crate::sheet::{self, Reader, buttons, choices, ended, typed};
use crate::words;

/// The code list that a vaccine is chosen from.
const CVX: &str = "http://hl7.org/fhir/sid/cvx";

/// The id of the form, and the beginning of the ids in it.
const FORM: &str = "immunisation";

/// Codes of HL7 with what people call them. The export names HL7 as the source of these codes, so the form offers no
/// others. One that came from elsewhere is shown as it is.
type Codes = [(&'static str, i18n::Message)];

const SITES: &Codes = &[
    ("LD", message!("chart.immunisations.site.leftDeltoid")),
    ("RD", message!("chart.immunisations.site.rightDeltoid")),
    ("LA", message!("chart.immunisations.site.leftArm")),
    ("RA", message!("chart.immunisations.site.rightArm")),
    ("LT", message!("chart.immunisations.site.leftThigh")),
    ("RT", message!("chart.immunisations.site.rightThigh")),
];

const ROUTES: &Codes = &[
    ("IM", message!("chart.immunisations.route.intramuscular")),
    ("SQ", message!("chart.immunisations.route.subcutaneous")),
    ("IDINJ", message!("chart.immunisations.route.intradermal")),
    ("PO", message!("chart.immunisations.route.oral")),
    ("NASINHL", message!("chart.immunisations.route.nasal")),
];

const REASONS: &Codes = &[
    ("PATOBJ", message!("chart.immunisations.reason.objection")),
    ("MEDPREC", message!("chart.immunisations.reason.medical")),
    ("IMMUNE", message!("chart.immunisations.reason.immune")),
    ("OSTOCK", message!("chart.immunisations.reason.stock")),
];

/// What a code stands for, or the code when nobody here knows.
fn meaning(t: Language, codes: &Codes, code: &str) -> String {
    let known = codes.iter().find(|(known, _)| *known == code);
    known.map_or(code, |(_, words)| t.text(*words)).to_owned()
}

/// The same as a list to choose from. What is recorded already is always in it, or saving something else would change it
/// to whatever stands first.
fn coded(t: Language, codes: &Codes, known: Option<&str>) -> Vec<(String, String)> {
    let all = codes
        .iter()
        .map(|(code, words)| ((*code).to_owned(), t.text(*words).to_owned()));
    let mut all: Vec<_> = all.collect();
    match known {
        None => all.insert(0, (String::new(), say!(t, "common.notRecorded").to_owned())),
        Some(known) if !codes.iter().any(|(code, _)| *code == known) => {
            all.insert(0, (known.to_owned(), known.to_owned()));
        }
        Some(_) => {}
    }
    all
}

pub(crate) fn new(patient: Uuid) -> String {
    format!("{}/immunisations/new", of(patient))
}

fn one(patient: Uuid, immunisation: Uuid) -> String {
    format!("{}/immunisations/{immunisation}", of(patient))
}

/// "0.5 mL". A dose without its unit says that the unit is missing.
fn dose(t: Language, given: &ImmunisationAnswer) -> String {
    match (given.dose_quantity, &given.dose_unit) {
        (Some(quantity), Some(unit)) => format!("{quantity} {}", format::unit(unit)),
        (Some(quantity), None) => format!("{quantity} {}", say!(t, "chart.reading.noUnit")),
        (None, _) => say!(t, "common.notRecorded").to_owned(),
    }
}

pub(crate) fn panel(t: Language, record: &Record, given: &[ImmunisationAnswer]) -> Html {
    let patient = record.patient.id;
    if given.is_empty() {
        return html! {
            (EmptyState {
                icon: Some(Icon::ShieldCheck),
                title: say!(t, "chart.empty.immunisations.title"),
                message: say!(t, "chart.empty.immunisations.message"),
                action: record.is_open().then(|| html! {
                    (Button {
                        label: say!(t, "chart.immunisations.add"),
                        icon: Some(Icon::Plus),
                        variant: ButtonVariant::Secondary,
                        press: Press::Open(&new(patient)),
                        ..Button::default()
                    })
                }),
            })
        };
    }
    let mut newest_first: Vec<&ImmunisationAnswer> = given.iter().collect();
    newest_first.sort_by_key(|one| Reverse(one.administered_at));
    let caption = say!(t, "chart.immunisations.caption");
    html! {
        (add(record, say!(t, "chart.immunisations.add"), &new(patient)))
        (Card {
            title: say!(t, "chart.tab.immunisations"),
            body: table(t, "immunisations", caption, &newest_first, record.is_open()),
            ..Card::default()
        })
    }
}

fn table(
    t: Language,
    id: &str,
    caption: &str,
    rows: &[&ImmunisationAnswer],
    can_change: bool,
) -> Html {
    let not_recorded = say!(t, "common.notRecorded");
    let place = |codes, code: &Option<String>| {
        let code = code.as_deref();
        code.map_or_else(|| not_recorded.to_owned(), |code| meaning(t, codes, code))
    };
    let columns = [
        Column {
            header: say!(t, "chart.immunisations.column.vaccine"),
            cell: &|given: &&ImmunisationAnswer| {
                html! {
                    span class="or-chart-cell__text" { (given.display) }
                    span class="or-caption or-chart-cell__sub" { "CVX " span class="or-mono" { (given.cvx_code) } }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.immunisations.column.status"),
            cell: &|given| {
                html! {
                    @let tone = match given.status {
                        ImmunizationStatus::Completed => BadgeTone::Success,
                        ImmunizationStatus::NotDone => BadgeTone::Neutral,
                        ImmunizationStatus::EnteredInError => BadgeTone::Danger,
                    };
                    (Badge { label: t.text(words::immunisation_status(given.status)), tone, ..Badge::default() })
                    @if let Some(reason) = &given.refusal_reason_code {
                        span class="or-caption or-chart-cell__sub" { (meaning(t, REASONS, reason)) }
                    }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.immunisations.column.date"),
            cell: &|given| html! { (format::date(t, given.administered_at.day())) },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.immunisations.column.dose"),
            numeric: true,
            cell: &|given| html! { (dose(t, given)) },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.immunisations.column.site"),
            cell: &|given| {
                html! {
                    (place(SITES, &given.site_code))
                    @if let Some(route) = &given.route_code {
                        span class="or-caption or-chart-cell__sub" { (meaning(t, ROUTES, route)) }
                    }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.immunisations.column.lot"),
            cell: &|given| {
                html! {
                    @match &given.lot_number {
                        Some(lot) => span class="or-mono" { (lot) },
                        None => (not_recorded),
                    }
                    @if let Some(expires) = given.expiration_date {
                        span class="or-caption or-chart-cell__sub" {
                            (say!(t, "chart.documents.expires", date = format::date(t, expires)))
                        }
                    }
                }
            },
            ..Column::default()
        },
    ];
    let link =
        |given: &&ImmunisationAnswer| link_to(t, &given.display, &one(given.patient_id, given.id));
    let columns = changeable(t, columns, can_change.then_some(&link));
    html! {
        (Table {
            caption,
            id,
            rows,
            row_id: &|given| format!("immunisation-{}", given.id),
            columns: &columns,
        })
    }
}

/// What somebody types into the form. The names are those of the API, so what it has against one of them stands at the
/// right field.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Draft {
    display: String,
    cvx_code: String,
    status: Option<ImmunizationStatus>,
    /// The day. Of a vaccine that somebody had elsewhere nobody knows the hour.
    administered_at: String,
    dose_quantity: String,
    dose_unit: String,
    site_code: String,
    route_code: String,
    lot_number: String,
    expiration_date: String,
    refusal_reason_code: String,
    /// The match of the code list that somebody took.
    pick: String,
    step: Step,
    /// When the row that is on the page was changed last.
    seen: Option<Instant>,
}

impl Draft {
    fn blank(visit: &Visit) -> Self {
        Self {
            status: Some(ImmunizationStatus::Completed),
            administered_at: today(visit).to_string(),
            dose_unit: "mL".to_owned(),
            ..Self::default()
        }
    }

    fn of(known: &ImmunisationAnswer) -> Self {
        let text = |text: &Option<String>| text.clone().unwrap_or_default();
        Self {
            status: Some(known.status),
            site_code: text(&known.site_code),
            route_code: text(&known.route_code),
            lot_number: text(&known.lot_number),
            expiration_date: known
                .expiration_date
                .map(|day| day.to_string())
                .unwrap_or_default(),
            refusal_reason_code: text(&known.refusal_reason_code),
            ..Self::default()
        }
    }

    /// `known` are the vaccines that are on the chart already.
    fn to_record(
        &self,
        visit: &Visit,
        record: &Record,
        known: &Answer<Vec<ImmunisationAnswer>>,
    ) -> Result<NewImmunisation, Mistakes> {
        let t = visit.t;
        let mut read = Reader::new(visit, record);
        let display = say!(t, "chart.immunisations.mistake.display");
        let display = read.text(name!(self.display), &self.display, display);
        let code = say!(t, "chart.immunisations.mistake.code");
        let code = read.text(name!(self.cvx_code), &self.cvx_code, code);
        let day = say!(t, "chart.immunisations.mistake.day");
        read.text(name!(self.administered_at), &self.administered_at, day);
        let day = read.day(name!(self.administered_at), &self.administered_at);
        let known = read.known(known, say!(t, "chart.subject.immunisations"));
        let is_known = |known: &ImmunisationAnswer| {
            known.status != ImmunizationStatus::EnteredInError
                && known.cvx_code == code
                && Some(known.administered_at.day()) == day
        };
        if known.iter().any(is_known) {
            let mistake = say!(t, "chart.immunisations.mistake.known");
            read.mistakes.at(name!(self.administered_at), mistake);
        }
        if self.status == Some(ImmunizationStatus::Completed)
            && typed(&self.refusal_reason_code).is_some()
        {
            let mistake = say!(t, "chart.immunisations.mistake.reason");
            read.mistakes.at(name!(self.refusal_reason_code), mistake);
        }
        let quantity = read.number(
            name!(self.dose_quantity),
            &self.dose_quantity,
            (0.001, 1000.0),
        );
        let unit = typed(&self.dose_unit).filter(|_| quantity.is_some());
        if quantity.is_some() && unit.is_none() {
            read.mistakes.at(
                name!(self.dose_unit),
                say!(t, "chart.immunisations.mistake.unit"),
            );
        }
        // Today it is now, so that it comes after everything else that has happened today.
        let now = Instant::from(visit.now);
        let at = day.map_or(now, |day| if day == now.day() { now } else { day.begins() });
        let new = NewImmunisation {
            patient_id: record.patient.id,
            encounter_id: None,
            status: self.status,
            cvx_code: code,
            mvx_code: None,
            ndc_code: None,
            display,
            lot_number: typed(&self.lot_number),
            expiration_date: read.any_day(name!(self.expiration_date), &self.expiration_date),
            site_code: typed(&self.site_code),
            route_code: typed(&self.route_code),
            dose_quantity: quantity,
            dose_unit: unit,
            administered_at: at,
            administered_by_id: None,
            vis_date: None,
            refusal_reason_code: typed(&self.refusal_reason_code),
        };
        read.read(new)
    }

    fn to_change(
        &self,
        visit: &Visit,
        record: &Record,
        known: &ImmunisationAnswer,
    ) -> Result<ImmunisationChange, Mistakes> {
        let mut read = Reader::new(visit, record);
        read.seen(self.seen, known.updated_at);
        let lot = known.lot_number.as_deref();
        let expires = read.any_day(name!(self.expiration_date), &self.expiration_date);
        let expires = read.new_value(name!(self.expiration_date), expires, known.expiration_date);
        let mut code =
            |name, code: &str, known: &Option<String>| read.new_text(name, code, known.as_deref());
        let site_code = code(name!(self.site_code), &self.site_code, &known.site_code);
        let route_code = code(name!(self.route_code), &self.route_code, &known.route_code);
        let reason = &known.refusal_reason_code;
        let reason = code(
            name!(self.refusal_reason_code),
            &self.refusal_reason_code,
            reason,
        );
        let change = ImmunisationChange {
            status: self.status.filter(|new| *new != known.status),
            lot_number: read.new_text(name!(self.lot_number), &self.lot_number, lot),
            expiration_date: expires,
            site_code,
            route_code,
            refusal_reason_code: reason,
            ..ImmunisationChange::default()
        };
        read.change(change)
    }
}

pub(crate) async fn blank(visit: Visit, Id(patient): Id) -> Answer {
    let record = Record::read(&visit, patient).await?.writable(visit.t)?;
    let draft = Draft::blank(&visit);
    new_page(
        &visit,
        &record,
        &Form::new(&draft).named(FORM),
        Lookup::Closed,
    )
}

pub(crate) async fn record(Id(patient): Id, change: Change<Draft>) -> Answer<Reply> {
    let t = change.t;
    let record = Record::read(&change, patient).await?.writable(t)?;
    let draft = &change.values;
    if let Some((cvx_code, display)) = codes::taken(&draft.pick) {
        let draft = Draft {
            cvx_code,
            display,
            ..draft.clone()
        };
        let form = Form::new(&draft).named(FORM);
        return change.ask(new_page(&change, &record, &form, Lookup::Taken)?);
    }
    if draft.step != Step::Record {
        let found = codes::find(&change, CVX, &draft.display).await;
        let none = Mistakes::default();
        let form = change.form(&none).named(FORM);
        return change.ask(new_page(&change, &record, &form, found)?);
    }
    let known = or_missing(rows(&change, path::IMMUNISATIONS, patient).await)?;
    let answer = match draft.to_record(&change, &record, &known) {
        Ok(new) => {
            change
                .post::<ImmunisationAnswer>(path::IMMUNISATIONS, &new)
                .await
        }
        Err(mistakes) => Err(mistakes),
    };
    let said = |saved: ImmunisationAnswer| {
        Message::done(
            say!(t, "chart.immunisations.recorded"),
            changed_to(t, &saved),
        )
    };
    ended(
        &change,
        FORM,
        answer,
        &at(patient, Tab::Immunisations),
        said,
        |form| new_page(&change, &record, form, Lookup::Closed),
    )
}

pub(crate) async fn show(visit: Visit, Id((patient, id)): Id<(Uuid, Uuid)>) -> Answer {
    let record = Record::read(&visit, patient).await?.writable(visit.t)?;
    let known = known(&visit, &record, id).await?;
    let draft = Draft::of(&known);
    Ok(page(
        &visit,
        &record,
        &Form::new(&draft).named(FORM),
        &known,
    ))
}

pub(crate) async fn save(
    Id((patient, id)): Id<(Uuid, Uuid)>,
    change: Change<Draft>,
) -> Answer<Reply> {
    let t = change.t;
    let record = Record::read(&change, patient).await?.writable(t)?;
    let known = known(&change, &record, id).await?;
    let answer = match change.values.to_change(&change, &record, &known) {
        Ok(new) => {
            change
                .patch::<ImmunisationAnswer>(&path::immunisation(id), &new)
                .await
        }
        Err(mistakes) => Err(mistakes),
    };
    let said = |saved: ImmunisationAnswer| {
        Message::done(say!(t, "chart.form.changed"), changed_to(t, &saved))
    };
    ended(
        &change,
        FORM,
        answer,
        &at(patient, Tab::Immunisations),
        said,
        |form| Ok(page(&change, &record, form, &known)),
    )
}

fn changed_to(t: Language, saved: &ImmunisationAnswer) -> String {
    let status = t.text(words::immunisation_status(saved.status));
    say!(
        t,
        "chart.form.changedTo",
        name = saved.display.as_str(),
        status = status
    )
}

async fn known(visit: &Visit, record: &Record, id: Uuid) -> Answer<ImmunisationAnswer> {
    let patient = |known: &ImmunisationAnswer| known.patient_id;
    sheet::row(visit, &path::immunisation(id), record, patient).await
}

fn new_page(visit: &Visit, record: &Record, form: &Form<'_, Draft>, lookup: Lookup) -> Answer {
    let t = visit.t;
    let patient = record.patient.id;
    let back = at(patient, Tab::Immunisations);
    let title = say!(t, "chart.immunisations.add");
    let display = field!(form.display);
    let name = display.input(say!(t, "chart.immunisations.column.vaccine"));
    let name = codes::field(visit, form, name, lookup)?;
    let body = html! {
        (Card {
            body: html! {
                (name)
                div class="or-chart-form" {
                    (Input {
                        required: true,
                        mono: true,
                        ..field!(form.cvx_code).input(say!(t, "chart.immunisations.field.code"))
                    })
                    (Input {
                        kind: InputKind::Date,
                        required: true,
                        ..field!(form.administered_at).input(say!(t, "chart.immunisations.column.date"))
                    })
                    (Input {
                        mono: true,
                        ..field!(form.dose_quantity).input(say!(t, "chart.immunisations.column.dose"))
                    })
                    (Input { mono: true, ..field!(form.dose_unit).input(say!(t, "chart.immunisations.field.unit")) })
                    (details(t, form, None))
                }
                (buttons(t, &back, say!(t, "chart.form.record"), codes::RECORD))
            },
            ..Card::default()
        })
    };
    Ok(sheet::page(
        visit,
        record,
        &back,
        title,
        html! { (sheet::form(t, form, &new(patient), body)) },
    ))
}

fn page(
    visit: &Visit,
    record: &Record,
    form: &Form<'_, Draft>,
    known: &ImmunisationAnswer,
) -> Page {
    let t = visit.t;
    let patient = record.patient.id;
    let back = at(patient, Tab::Immunisations);
    let now = say!(t, "chart.form.now");
    let body = html! {
        (Card {
            body: html! {
                (sheet::seen(known.updated_at))
                div class="or-chart-form" { (details(t, form, Some(known))) }
                (buttons(t, &back, say!(t, "chart.form.save"), Press::Submit))
            },
            ..Card::default()
        })
    };
    let title = say!(t, "chart.action.changeOf", name = known.display.as_str());
    sheet::page(
        visit,
        record,
        &back,
        &title,
        html! {
            (Card { body: table(t, "now", now, &[known], false), ..Card::default() })
            (sheet::form(t, form, &one(patient, known.id), body))
        },
    )
}

/// Whether they got it, where, and from which lot. What was written down by mistake is on the chart already.
fn details(t: Language, form: &Form<'_, Draft>, known: Option<&ImmunisationAnswer>) -> Html {
    use ImmunizationStatus::{Completed, EnteredInError, NotDone};
    let recorded = |code: fn(&ImmunisationAnswer) -> &Option<String>| {
        known.and_then(|known| code(known).as_deref())
    };
    let site = recorded(|known| &known.site_code);
    let route = recorded(|known| &known.route_code);
    let reason = recorded(|known| &known.refusal_reason_code);
    let states = [Completed, NotDone]
        .into_iter()
        .chain(known.map(|_| EnteredInError));
    html! {
        (field!(form.status).select(
            say!(t, "chart.immunisations.column.status"),
            choices(t, None, states, words::immunisation_status),
        ))
        (field!(form.refusal_reason_code).select(
            say!(t, "chart.immunisations.field.reason"),
            coded(t, REASONS, reason),
        ))
        (field!(form.site_code).select(say!(t, "chart.immunisations.column.site"), coded(t, SITES, site)))
        (field!(form.route_code).select(say!(t, "chart.immunisations.field.route"), coded(t, ROUTES, route)))
        (Input { mono: true, ..field!(form.lot_number).input(say!(t, "chart.immunisations.column.lot")) })
        (Input {
            kind: InputKind::Date,
            ..field!(form.expiration_date).input(say!(t, "chart.immunisations.field.expires"))
        })
    }
}
