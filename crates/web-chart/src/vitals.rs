//! What was measured on a patient: blood pressure, pulse, weight and the like, and for a child where that stands among
//! others of the same age.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use jiff::SignedDuration;
use maud::{Html, html};
use openrunic_api_clinical::observations::{
    NewObservation, ObservationAnswer, ObservationChange, ObservationQuery,
};
use openrunic_api_clinical::path;
use openrunic_app_core::{
    Answer, Change, Form, Id, Message, Mistakes, Page, Reply, Visit, field, format, name,
};
use openrunic_database::tables::clinical::{ObservationCategory, ObservationStatus};
use openrunic_i18n::{self as i18n, Language, message, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Alert, AlertTone, Badge, BadgeTone, Button, ButtonVariant, Card, Column, EmptyState, Icon,
    Input, InputKind, Press, Table,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::chart::{Tab, add, at, change as link_to, changeable, of};
use crate::growth;
use crate::reading::Measured;
use crate::record::{Record, or_missing, time, today};
use crate::sheet::{self, Reader, buttons, ended};
use crate::words;

/// The code list that the names of the signs come from.
const LOINC: &str = "http://loinc.org";

/// The ids of the two forms, and the beginnings of the ids in them.
const FORM: &str = "vitals";
const CORRECTION: &str = "reading";

pub(crate) fn new(patient: Uuid) -> String {
    format!("{}/vitals/new", of(patient))
}

fn one(patient: Uuid, reading: Uuid) -> String {
    format!("{}/vitals/{reading}", of(patient))
}

/// Whether the value holds. One that was called off or written down by mistake is on the list and nowhere else.
fn holds(reading: &ObservationAnswer) -> bool {
    !matches!(
        reading.status,
        ObservationStatus::Cancelled | ObservationStatus::EnteredInError
    )
}

pub(crate) async fn panel(visit: &Visit, record: &Record) -> Answer<Html> {
    let t = visit.t;
    let patient = record.patient.id;
    let of_patient = ObservationQuery {
        patient_id: Some(patient),
        category: Some(ObservationCategory::VitalSigns),
        ..ObservationQuery::default()
    };
    let (readings, growth) = tokio::join!(
        visit.all::<ObservationAnswer>(path::OBSERVATIONS, &of_patient),
        growth::panel(visit, record),
    );
    let readings = visit.part(say!(t, "chart.subject.vitals"), readings, |mut readings| {
        readings.sort_by_key(|reading| Reverse(reading.effective_at));
        match readings.is_empty() {
            true => none(t, record),
            false => html! {
                (add(record, say!(t, "chart.vitals.add"), &new(patient)))
                (latest(t, &readings))
                (every(t, record, &readings))
            },
        }
    })?;
    Ok(html! { (readings) (growth?) })
}

fn none(t: Language, record: &Record) -> Html {
    html! {
        (EmptyState {
            icon: Some(Icon::HeartPulse),
            title: say!(t, "chart.empty.vitals.title"),
            message: say!(t, "chart.empty.vitals.message"),
            action: record.is_open().then(|| html! {
                (Button {
                    label: say!(t, "chart.vitals.add"),
                    icon: Some(Icon::Plus),
                    variant: ButtonVariant::Secondary,
                    press: Press::Open(&new(record.patient.id)),
                    ..Button::default()
                })
            }),
        })
    }
}

/// The last value of each thing that was measured, with its day: a weight of two years ago is not the weight.
fn latest(t: Language, newest_first: &[ObservationAnswer]) -> Html {
    let mut latest: Vec<&ObservationAnswer> = Vec::new();
    for reading in newest_first.iter().filter(|reading| holds(reading)) {
        if !latest.iter().any(|other| other.code == reading.code) {
            latest.push(reading);
        }
    }
    html! {
        @if !latest.is_empty() {
            (Card {
                title: say!(t, "chart.vitals.latest"),
                body: html! {
                    div class="or-chart-vitals" {
                        @for reading in latest {
                            (Measured::from(reading).readout(t, &format::moment(t, *reading.effective_at)))
                        }
                    }
                },
                ..Card::default()
            })
        }
    }
}

fn every(t: Language, record: &Record, newest_first: &[ObservationAnswer]) -> Html {
    let rows: Vec<_> = newest_first.iter().collect();
    html! {
        (Card {
            title: say!(t, "chart.tab.vitals"),
            body: table(t, "vitals", say!(t, "chart.vitals.caption"), &rows, record.is_open()),
            ..Card::default()
        })
    }
}

fn table(
    t: Language,
    id: &str,
    caption: &str,
    rows: &[&ObservationAnswer],
    can_change: bool,
) -> Html {
    let columns = [
        Column {
            header: say!(t, "chart.vitals.column.when"),
            cell: &|reading: &&ObservationAnswer| html! { (format::moment(t, *reading.effective_at)) },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.vitals.column.what"),
            cell: &|reading| {
                html! {
                    (reading.display)
                    @if let Some(status) = words::observation(reading.status) {
                        @let tone = if holds(reading) { BadgeTone::Neutral } else { BadgeTone::Danger };
                        " " (Badge { label: t.text(status), tone, ..Badge::default() })
                    }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.vitals.column.value"),
            numeric: true,
            cell: &|reading| html! { (Measured::from(*reading).text(t)) },
            ..Column::default()
        },
    ];
    let link = |reading: &&ObservationAnswer| {
        let taken = format::moment(t, *reading.effective_at);
        let name = format!("{}, {taken}", reading.display);
        link_to(t, &name, &one(reading.patient_id, reading.id))
    };
    let columns = changeable(t, columns, can_change.then_some(&link));
    html! {
        (Table {
            caption,
            id,
            rows,
            row_id: &|reading| format!("vital-{}", reading.id),
            columns: &columns,
        })
    }
}

/// Something that can be measured.
struct Sign {
    /// What its field is sent as.
    id: &'static str,
    label: i18n::Message,
    code: &'static str,
    /// Its name on the chart.
    display: &'static str,
    unit: &'static str,
    /// Between which numbers somebody can mean it. This catches a slip, such as a temperature in Fahrenheit or a height
    /// in metres, and says nothing about what is normal.
    limits: (f64, f64),
    /// For which ages it is on the form, in months. A child under two is measured lying down and an older one standing.
    /// These are two measurements with two codes, and only the right one can be held against a growth chart.
    ages: (i32, i32),
}

/// How many months somebody is old at most.
const ALWAYS: i32 = i32::MAX;

const SIGNS: [Sign; 10] = [
    Sign {
        id: "systolic",
        label: message!("chart.vitals.systolic"),
        code: "8480-6",
        display: "Systolic blood pressure",
        unit: "mm[Hg]",
        limits: (30.0, 350.0),
        ages: (0, ALWAYS),
    },
    Sign {
        id: "diastolic",
        label: message!("chart.vitals.diastolic"),
        code: "8462-4",
        display: "Diastolic blood pressure",
        unit: "mm[Hg]",
        limits: (10.0, 250.0),
        ages: (0, ALWAYS),
    },
    Sign {
        id: "pulse",
        label: message!("chart.vitals.pulse"),
        code: "8867-4",
        display: "Heart rate",
        unit: "/min",
        limits: (10.0, 400.0),
        ages: (0, ALWAYS),
    },
    Sign {
        id: "temperature",
        label: message!("chart.vitals.temperature"),
        code: "8310-5",
        display: "Body temperature",
        unit: "Cel",
        limits: (20.0, 46.0),
        ages: (0, ALWAYS),
    },
    Sign {
        id: "breathing",
        label: message!("chart.vitals.breathing"),
        code: "9279-1",
        display: "Respiratory rate",
        unit: "/min",
        limits: (2.0, 200.0),
        ages: (0, ALWAYS),
    },
    Sign {
        id: "oxygen",
        label: message!("chart.vitals.oxygen"),
        code: "59408-5",
        display: "Oxygen saturation by pulse oximetry",
        unit: "%",
        limits: (20.0, 100.0),
        ages: (0, ALWAYS),
    },
    Sign {
        id: "weight",
        label: message!("chart.vitals.weight"),
        code: "29463-7",
        display: "Body weight",
        unit: "kg",
        limits: (0.2, 700.0),
        ages: (0, ALWAYS),
    },
    Sign {
        id: "length",
        label: message!("chart.vitals.length"),
        code: "8306-3",
        display: "Body length, lying down",
        unit: "cm",
        limits: (20.0, 130.0),
        ages: (0, 36),
    },
    Sign {
        id: "height",
        label: message!("chart.vitals.height"),
        code: "8302-2",
        display: "Body height",
        unit: "cm",
        limits: (40.0, 260.0),
        ages: (24, ALWAYS),
    },
    Sign {
        id: "head",
        label: message!("chart.vitals.head"),
        code: "9843-4",
        display: "Head circumference",
        unit: "cm",
        limits: (15.0, 80.0),
        ages: (0, 36),
    },
];

impl Sign {
    /// What its field is sent as, for a mistake in it.
    fn name(&self) -> String {
        format!("signs.{}", self.id)
    }
}

/// The signs that are measured on somebody of this age.
fn signs(visit: &Visit, record: &Record) -> impl Iterator<Item = &'static Sign> {
    let lived = today(visit).since((jiff::Unit::Month, *record.patient.birth_date));
    let months = lived.map_or(ALWAYS, |lived| lived.get_months());
    let is_for = move |sign: &&Sign| sign.ages.0 <= months && months <= sign.ages.1;
    SIGNS.iter().filter(is_for)
}

/// What somebody measured, all of it at one moment.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Draft {
    day: String,
    time: String,
    /// What was typed for each sign, by its id.
    signs: BTreeMap<String, String>,
}

/// What was measured at one moment: which sign, and its value.
type Values = Vec<(&'static Sign, f64)>;

impl Draft {
    fn blank(visit: &Visit) -> Self {
        Self {
            day: today(visit).to_string(),
            time: time(visit.t, Instant::from(visit.now)),
            signs: BTreeMap::new(),
        }
    }

    fn typed(&self, sign: &Sign) -> &String {
        static NOTHING: String = String::new();
        self.signs.get(sign.id).unwrap_or(&NOTHING)
    }

    /// The moment, and the values that were taken then.
    fn checked(&self, visit: &Visit, record: &Record) -> Result<(Instant, Values), Mistakes> {
        let t = visit.t;
        let mut read = Reader::new(visit, record);
        read.text(
            name!(self.day),
            &self.day,
            say!(t, "chart.vitals.mistake.day"),
        );
        let day = read.day(name!(self.day), &self.day);
        let at = day.map(|day| format!("{day}T{}:00.000Z", self.time.trim()).parse::<Instant>());
        let at = match at {
            Some(Err(_)) => {
                read.mistakes
                    .at(name!(self.time), say!(t, "chart.vitals.mistake.time"));
                None
            }
            Some(Ok(at)) if *at > visit.now => {
                read.mistakes
                    .at(name!(self.time), say!(t, "chart.form.mistake.future"));
                None
            }
            at => at.and_then(Result::ok),
        };
        let mut values = Vec::new();
        for sign in signs(visit, record) {
            if let Some(value) = read.number(sign.name(), self.typed(sign), sign.limits) {
                values.push((sign, value));
            }
        }
        let value = |id| {
            values
                .iter()
                .find(|(sign, _)| sign.id == id)
                .map(|(_, value)| *value)
        };
        if value("diastolic")
            .zip(value("systolic"))
            .is_some_and(|(low, high)| low >= high)
        {
            read.mistakes
                .at("signs.diastolic", say!(t, "chart.vitals.mistake.pressure"));
        }
        if signs(visit, record).all(|sign| self.typed(sign).trim().is_empty()) {
            read.mistakes.at("", say!(t, "chart.vitals.mistake.none"));
        }
        read.read((at.unwrap_or_else(|| Instant::from(visit.now)), values))
    }
}

pub(crate) async fn blank(visit: Visit, Id(patient): Id) -> Answer {
    let record = Record::read(&visit, patient).await?.writable(visit.t)?;
    let draft = Draft::blank(&visit);
    Ok(new_page(
        &visit,
        &record,
        &Form::new(&draft).named(FORM),
        &[],
    ))
}

/// Records one reading after the other, because the API takes one at a time. When one of them fails, the page comes back
/// with that one and those behind it, and says which are on the chart already.
pub(crate) async fn record(Id(patient): Id, mut change: Change<Draft>) -> Answer<Reply> {
    let t = change.t;
    let record = Record::read(&change, patient).await?.writable(t)?;
    let mut done: Vec<ObservationAnswer> = Vec::new();
    let mistakes = match change.values.checked(&change, &record) {
        Ok((at, values)) => match or_missing(known(&change, patient, at).await)? {
            Ok(known) => send(&mut change, patient, (at, values), &known, &mut done).await,
            Err(failure) => {
                let mut mistakes = Mistakes::default();
                mistakes.at("", failure.explained(t, say!(t, "chart.subject.vitals")).1);
                mistakes
            }
        },
        Err(mistakes) => mistakes,
    };
    if mistakes.is_empty() {
        let message = Message::done(say!(t, "chart.vitals.recorded"), list(t, &done));
        return change.done(at(patient, Tab::Vitals), message);
    }
    let form = change.form(&mistakes).named(FORM);
    let page = new_page(&change, &record, &form, &done);
    change.again(&mistakes, page)
}

/// What is on the chart for this moment. Somebody who sends the form again, because no answer came, finds here what was
/// recorded all the same.
async fn known(
    change: &Change<Draft>,
    patient: Uuid,
    at: Instant,
) -> Answer<Vec<ObservationAnswer>> {
    // What the API gives ends before `to`, so a window from a moment to the same one has nothing in it.
    let after = Instant::from(*at + SignedDuration::from_millis(1));
    let then = ObservationQuery {
        patient_id: Some(patient),
        category: Some(ObservationCategory::VitalSigns),
        from: Some(at),
        to: Some(after),
        ..ObservationQuery::default()
    };
    change.all(path::OBSERVATIONS, &then).await
}

async fn send(
    change: &mut Change<Draft>,
    patient: Uuid,
    (at, values): (Instant, Values),
    known: &[ObservationAnswer],
    done: &mut Vec<ObservationAnswer>,
) -> Mistakes {
    let t = change.t;
    let known = |sign: &Sign| {
        let is_it = |one: &&ObservationAnswer| {
            one.effective_at == at && one.code == sign.code && holds(one)
        };
        known.iter().find(is_it)
    };
    let mut mistakes = Mistakes::default();
    for (sign, value) in &values {
        let is_the_same = |known: &&ObservationAnswer| {
            known.value_number == Some(*value) && known.unit.as_deref() == Some(sign.unit)
        };
        let another = known(sign).filter(|known| !is_the_same(known));
        if let Some(another) = another {
            let there = Measured::from(another).text(t);
            mistakes.at(
                sign.name(),
                say!(t, "chart.vitals.mistake.known", value = there),
            );
        }
    }
    if !mistakes.is_empty() {
        return mistakes;
    }
    for (sign, value) in values {
        let saved = match known(sign) {
            Some(known) => Ok(known.clone()),
            None => {
                change
                    .post(path::OBSERVATIONS, &reading(patient, sign, value, at))
                    .await
            }
        };
        match saved {
            Ok(saved) => {
                done.push(saved);
                change.values.signs.remove(sign.id);
            }
            Err(mistakes) => return mistakes,
        }
    }
    mistakes
}

fn reading(patient: Uuid, sign: &Sign, value: f64, at: Instant) -> NewObservation {
    NewObservation {
        patient_id: patient,
        encounter_id: None,
        category: Some(ObservationCategory::VitalSigns),
        status: Some(ObservationStatus::Final),
        loinc_code: Some(sign.code.to_owned()),
        code: sign.code.to_owned(),
        code_system: Some(LOINC.to_owned()),
        display: sign.display.to_owned(),
        value_number: Some(value),
        value_text: None,
        value_code: None,
        value_boolean: None,
        unit: Some(sign.unit.to_owned()),
        reference_low: None,
        reference_high: None,
        interpretation_code: None,
        body_site_code: None,
        effective_at: at,
        issued_at: None,
        performer_id: None,
        form_submission_id: None,
    }
}

/// "Body weight 62 kg, Heart rate 68 /min".
fn list(t: Language, readings: &[ObservationAnswer]) -> String {
    let words = readings
        .iter()
        .map(|one| format!("{} {}", one.display, Measured::from(one).text(t)));
    words.collect::<Vec<_>>().join(", ")
}

fn new_page(
    visit: &Visit,
    record: &Record,
    form: &Form<'_, Draft>,
    done: &[ObservationAnswer],
) -> Page {
    let t = visit.t;
    let patient = record.patient.id;
    let back = at(patient, Tab::Vitals);
    let title = say!(t, "chart.vitals.add");
    let body = html! {
        (Card {
            body: html! {
                div class="or-chart-form" {
                    (Input {
                        kind: InputKind::Date,
                        required: true,
                        ..field!(form.day).input(say!(t, "chart.vitals.field.day"))
                    })
                    (Input {
                        kind: InputKind::Time,
                        required: true,
                        hint: say!(t, "chart.vitals.field.timeHint"),
                        ..field!(form.time).input(say!(t, "chart.vitals.field.time"))
                    })
                }
                div class="or-chart-form" {
                    @for sign in signs(visit, record) {
                        (Input {
                            mono: true,
                            suffix: &format::unit(sign.unit),
                            ..form.field(&sign.name(), form.values.typed(sign)).input(t.text(sign.label))
                        })
                    }
                }
                (buttons(t, &back, say!(t, "chart.form.record"), Press::Submit))
            },
            ..Card::default()
        })
    };
    sheet::page(
        visit,
        record,
        &back,
        title,
        html! {
            @if !done.is_empty() {
                (Alert {
                    title: say!(t, "chart.vitals.partly.title"),
                    message: &say!(t, "chart.vitals.partly.message", what = list(t, done)),
                    id: "recorded",
                    ..Alert::new(AlertTone::Info, say!(t, "common.tone.info"))
                })
            }
            (sheet::form(t, form, &new(patient), body))
        },
    )
}

/// What is to become of a reading.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Correction {
    value_number: String,
    /// Whether it was written down by mistake: for another patient, or something that nobody has measured.
    is_wrong: bool,
    /// When the row that is on the page was changed last.
    seen: Option<Instant>,
}

impl Correction {
    fn of(known: &ObservationAnswer) -> Self {
        Self {
            value_number: known
                .value_number
                .map(|value| value.to_string())
                .unwrap_or_default(),
            is_wrong: known.status == ObservationStatus::EnteredInError,
            seen: None,
        }
    }

    fn to_change(
        &self,
        visit: &Visit,
        record: &Record,
        known: &ObservationAnswer,
    ) -> Result<ObservationChange, Mistakes> {
        let mut read = Reader::new(visit, record);
        read.seen(self.seen, known.updated_at);
        if self.is_wrong {
            let is_new = known.status != ObservationStatus::EnteredInError;
            let status = is_new.then_some(ObservationStatus::EnteredInError);
            return read.change(ObservationChange {
                status,
                ..ObservationChange::default()
            });
        }
        let sign = SIGNS.iter().find(|sign| sign.code == known.code);
        let is_in = known.unit.as_deref();
        // The limits are those of a number in the unit of the form. A weight in pounds has others.
        let limits = sign
            .filter(|sign| is_in == Some(sign.unit))
            .map(|sign| sign.limits);
        let limits = limits.unwrap_or((0.0, 1e9));
        let value = read.number(name!(self.value_number), &self.value_number, limits);
        let value = read.new_value(name!(self.value_number), value, known.value_number);
        let is_back = known.status == ObservationStatus::EnteredInError;
        let status = (value.is_some() || is_back).then_some(ObservationStatus::Corrected);
        read.change(ObservationChange {
            status,
            value_number: value,
            unit: value.and(known.unit.clone()),
            ..ObservationChange::default()
        })
    }
}

pub(crate) async fn show(visit: Visit, Id((patient, id)): Id<(Uuid, Uuid)>) -> Answer {
    let record = Record::read(&visit, patient).await?.writable(visit.t)?;
    let known = row(&visit, &record, id).await?;
    let draft = Correction::of(&known);
    Ok(page(
        &visit,
        &record,
        &Form::new(&draft).named(CORRECTION),
        &known,
    ))
}

pub(crate) async fn save(
    Id((patient, id)): Id<(Uuid, Uuid)>,
    change: Change<Correction>,
) -> Answer<Reply> {
    let t = change.t;
    let record = Record::read(&change, patient).await?.writable(t)?;
    let known = row(&change, &record, id).await?;
    let answer = match change.values.to_change(&change, &record, &known) {
        Ok(new) => {
            change
                .patch::<ObservationAnswer>(&path::observation(id), &new)
                .await
        }
        Err(mistakes) => Err(mistakes),
    };
    let said = |saved: ObservationAnswer| {
        let status = words::observation(saved.status).map(|status| t.text(status));
        let name = format!("{} {}", saved.display, Measured::from(&saved).text(t));
        let text = match status {
            Some(status) => say!(t, "chart.form.changedTo", name = name, status = status),
            None => name,
        };
        Message::done(say!(t, "chart.form.changed"), text)
    };
    ended(
        &change,
        CORRECTION,
        answer,
        &at(patient, Tab::Vitals),
        said,
        |form| Ok(page(&change, &record, form, &known)),
    )
}

/// A reading of this patient. The lab has its own for its values, and nobody corrects those here.
async fn row(visit: &Visit, record: &Record, id: Uuid) -> Answer<ObservationAnswer> {
    let patient = |known: &ObservationAnswer| match known.category {
        ObservationCategory::VitalSigns => known.patient_id,
        _ => Uuid::nil(),
    };
    sheet::row(visit, &path::observation(id), record, patient).await
}

fn page(
    visit: &Visit,
    record: &Record,
    form: &Form<'_, Correction>,
    known: &ObservationAnswer,
) -> Page {
    let t = visit.t;
    let patient = record.patient.id;
    let back = at(patient, Tab::Vitals);
    let now = say!(t, "chart.form.now");
    let unit = known.unit.as_deref().map(format::unit).unwrap_or_default();
    let body = html! {
        (Card {
            body: html! {
                (sheet::seen(known.updated_at))
                div class="or-chart-form" {
                    @if known.value_number.is_some() {
                        (Input {
                            mono: true,
                            suffix: &unit,
                            ..field!(form.value_number).input(say!(t, "chart.vitals.column.value"))
                        })
                    }
                    (field!(form.is_wrong).checkbox(say!(t, "chart.vitals.field.isWrong")))
                }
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
