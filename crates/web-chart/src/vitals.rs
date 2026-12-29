//! What was measured on a patient: blood pressure, pulse, weight and the like, and for a child where that stands among
//! others of the same age.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use jiff::SignedDuration;
use maud::{Html, html};
use openrunic_api_clinical::observations::{
    NewObservation, ObservationAnswer, ObservationChange, ObservationQuery, Outcome,
};
use openrunic_api_clinical::path;
use openrunic_app_core::{
    Answer, Change, Form, Id, Message, Mistakes, Page, Reply, Visit, field, format, name,
};
use openrunic_database::tables::clinical::{ObservationCategory, ObservationStatus};
use openrunic_i18n::{self as i18n, Language, message, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Alert, AlertTone, Badge, BadgeTone, Card, Column, Icon, Input, InputKind, Press, Table,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::chart::{Tab, add, at, change as link_to, changeable, nothing_yet, of};
use crate::entry::{Changing, Entry, SavedAtOnce};
use crate::growth;
use crate::reading::Measured;
use crate::record::{Record, or_missing, time, today};
use crate::sheet::{self, Reader, Seen, buttons};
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

/// Everything that was measured on somebody, whether it holds or not.
pub(crate) async fn measured(visit: &Visit, patient: Uuid) -> Answer<Vec<ObservationAnswer>> {
    let of_patient = ObservationQuery {
        patient_id: Some(patient),
        category: Some(ObservationCategory::VitalSigns),
        ..ObservationQuery::default()
    };
    visit.all(path::OBSERVATIONS, &of_patient).await
}

pub(crate) async fn panel(visit: &Visit, record: &Record) -> Answer<Html> {
    let t = visit.t;
    let patient = record.patient.id;
    let (readings, growth) = tokio::join!(measured(visit, patient), growth::panel(visit, record));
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
    let words = [
        say!(t, "chart.empty.vitals.title"),
        say!(t, "chart.empty.vitals.message"),
        say!(t, "chart.vitals.add"),
    ];
    let form = new(record.patient.id);
    nothing_yet(record, Icon::HeartPulse, words, &form)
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

/// The measurements from their lines: the id, the text and the code, what the code is called, the unit, the limits, and the
/// ages.
macro_rules! signs {
    ($($id:literal $label:tt $code:literal $display:literal $unit:literal
        ($low:literal to $high:literal) ($from:tt to $until:tt))*) => {
        [$(Sign {
            id: $id,
            label: message!($label),
            code: $code,
            display: $display,
            unit: $unit,
            limits: ($low, $high),
            ages: ($from, $until),
        }),*]
    };
}

const SIGNS: [Sign; 10] = signs! {
    "systolic" "chart.vitals.systolic" "8480-6" "Systolic blood pressure" "mm[Hg]" (30.0 to 350.0) (0 to ALWAYS)
    "diastolic" "chart.vitals.diastolic" "8462-4" "Diastolic blood pressure" "mm[Hg]" (10.0 to 250.0) (0 to ALWAYS)
    "pulse" "chart.vitals.pulse" "8867-4" "Heart rate" "/min" (10.0 to 400.0) (0 to ALWAYS)
    "temperature" "chart.vitals.temperature" "8310-5" "Body temperature" "Cel" (20.0 to 46.0) (0 to ALWAYS)
    "breathing" "chart.vitals.breathing" "9279-1" "Respiratory rate" "/min" (2.0 to 200.0) (0 to ALWAYS)
    "oxygen" "chart.vitals.oxygen" "59408-5" "Oxygen saturation by pulse oximetry" "%" (20.0 to 100.0) (0 to ALWAYS)
    "weight" "chart.vitals.weight" "29463-7" "Body weight" "kg" (0.2 to 700.0) (0 to ALWAYS)
    "length" "chart.vitals.length" "8306-3" "Body length, lying down" "cm" (20.0 to 130.0) (0 to 36)
    "height" "chart.vitals.height" "8302-2" "Body height" "cm" (40.0 to 260.0) (24 to ALWAYS)
    "head" "chart.vitals.head" "9843-4" "Head circumference" "cm" (15.0 to 80.0) (0 to 36)
};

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
        outcome: Outcome {
            value_number: Some(value),
            unit: Some(sign.unit.to_owned()),
            ..Outcome::default()
        },
        body_site_code: None,
        effective_at: at,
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
    /// The row that is on the page.
    seen: Seen,
}

impl Correction {
    fn of(known: &ObservationAnswer) -> Self {
        Self {
            value_number: known
                .value_number
                .map(|value| value.to_string())
                .unwrap_or_default(),
            is_wrong: known.status == ObservationStatus::EnteredInError,
            seen: Seen::default(),
        }
    }

    fn to_change(
        &self,
        visit: &Visit,
        record: &Record,
        known: &ObservationAnswer,
    ) -> Result<ObservationChange, Mistakes> {
        let mut read = Reader::new(visit, record);
        read.seen(&self.seen, known.updated_at);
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
            outcome: Outcome {
                value_number: value,
                unit: value.and(known.unit.clone()),
                ..Outcome::default()
            },
        })
    }
}

impl Entry for ObservationAnswer {
    type Draft = Correction;
    const FORM: &str = CORRECTION;
    const TAB: Tab = Tab::Vitals;

    fn path(id: Uuid) -> String {
        path::observation(id)
    }

    /// The values of the laboratory are of the same kind, and nobody corrects those here: they are on nobody's chart.
    fn patient(&self) -> Uuid {
        match self.category {
            ObservationCategory::VitalSigns => self.patient_id,
            _ => Uuid::nil(),
        }
    }

    fn draft(&self) -> Correction {
        Correction::of(self)
    }

    fn page(&self, visit: &Visit, record: &Record, form: &Form<'_, Correction>) -> Answer {
        let t = visit.t;
        let unit = self.unit.as_deref().map(format::unit).unwrap_or_default();
        let page = Changing {
            form,
            action: one(record.patient.id, self.id),
            name: &self.display,
            seen: sheet::seen(self.updated_at, &self.draft()),
            now: table(t, "now", say!(t, "chart.form.now"), &[self], false),
            fields: html! {
                @if self.value_number.is_some() {
                    (Input {
                        mono: true,
                        suffix: &unit,
                        ..field!(form.value_number).input(say!(t, "chart.vitals.column.value"))
                    })
                }
                (field!(form.is_wrong).checkbox(say!(t, "chart.vitals.field.isWrong")))
            },
            press: Press::Submit,
            question: Html::default(),
        };
        Ok(page.page(visit, record, Self::TAB))
    }
}

impl SavedAtOnce for ObservationAnswer {
    type Change = ObservationChange;

    fn change(
        &self,
        draft: &Correction,
        visit: &Visit,
        record: &Record,
    ) -> Result<ObservationChange, Mistakes> {
        draft.to_change(visit, record, self)
    }

    fn said(self, t: Language) -> String {
        let name = format!("{} {}", self.display, Measured::from(&self).text(t));
        match words::observation(self.status) {
            Some(status) => {
                let status = t.text(status);
                say!(t, "chart.form.changedTo", name = name, status = status)
            }
            None => name,
        }
    }
}
