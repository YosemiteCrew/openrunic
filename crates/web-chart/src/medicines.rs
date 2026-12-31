//! What a patient takes, what they took, and what was prescribed.

use maud::{Html, html};
use openrunic_api_core::screening::{beside_the_list, is_about};
use openrunic_api_medications::path;
use openrunic_api_medications::prescriptions::PrescriptionAnswer;
use openrunic_api_medications::screening::MedicationToScreen;
use openrunic_api_medications::statements::{
    MedicationStatementAnswer, MedicationStatementChange, NewMedicationStatement, is_over, is_taken,
};
use openrunic_app_core::{
    Answer, Change, Form, Id, Message, Mistakes, Page, Reply, Visit, field, format, name,
};
use openrunic_database::tables::clinical::{
    MedicationRequestStatus, MedicationSource, MedicationStatementStatus,
};
use openrunic_i18n::{Language, message, say};
use openrunic_ui::{Badge, BadgeTone, ButtonVariant, Card, Column, Icon, Input, InputKind, Table};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::chart::{Lists, Nothing, Tab, add, at, change as link_to, changeable, nothing, of};
use crate::codes::{self, Lookup, Step};
use crate::entry::{Changing, Entry, up_to_date};
use crate::record::{Record, Staff, missing, today};
use crate::screening::Check;
use crate::sheet::{self, Reader, Seen, buttons, choices, ended, typed};
use crate::words;

/// The code list that a medicine is chosen from.
const RXNORM: &str = "http://www.nlm.nih.gov/research/umls/rxnorm";

/// The id of the form, and the beginning of the ids in it.
const FORM: &str = "medication";

pub(crate) fn new(patient: Uuid) -> String {
    format!("{}/medications/new", of(patient))
}

fn one(patient: Uuid, medicine: Uuid) -> String {
    format!("{}/medications/{medicine}", of(patient))
}

/// Whether they take it now.
fn is_active(medicine: &MedicationStatementAnswer) -> bool {
    medicine.status == MedicationStatementStatus::Active
}

/// How they are to take it.
fn directions(t: Language, medicine: &MedicationStatementAnswer) -> String {
    let directions = medicine
        .sig_text
        .clone()
        .filter(|text| !text.trim().is_empty());
    directions.unwrap_or_else(|| say!(t, "common.notRecorded").to_owned())
}

/// A medicine that somebody has at the moment.
pub(crate) struct Current<'a> {
    pub name: &'a str,
    /// How they are to take it.
    pub directions: String,
    /// How far the prescription is, for one that is not on the list of what they take.
    pub prescription: Option<&'static str>,
}

impl<'a> Current<'a> {
    /// What the list says that they take, and after it what this practice has prescribed beside it, each medicine once. An
    /// entry can say so and be about an earlier time. The prescription is given later then, and its directions count.
    fn all(
        t: Language,
        listed: &'a [MedicationStatementAnswer],
        written: &'a [PrescriptionAnswer],
    ) -> Vec<Self> {
        let prescribed = beside_the_list(listed, written);
        let is_prescribed_anew = |entry: &&MedicationStatementAnswer| {
            prescribed.iter().any(|one| is_about(*entry, *one))
        };
        let taken = listed
            .iter()
            .filter(|medicine| is_active(medicine) && !is_prescribed_anew(medicine));
        let taken: Vec<_> = taken.collect();
        let taken = taken.into_iter().map(|medicine| Self {
            name: &medicine.display,
            directions: directions(t, medicine),
            prescription: None,
        });
        let prescribed = prescribed.into_iter().map(|one| Self {
            name: &one.display,
            directions: one.sig_text.clone(),
            prescription: Some(t.text(words::prescription_status(one.status))),
        });
        taken.chain(prescribed).collect()
    }
}

/// What somebody has at the moment, as `draw` shows it. It is only asked to show that there is nothing when both lists
/// came, because the one that did not may have something in it.
pub(crate) fn current(
    t: Language,
    record: &Record,
    draw: impl FnOnce(&[Current<'_>]) -> Html,
) -> Html {
    let listed = match &record.medicines {
        Ok(listed) => listed,
        // Only the list says what they have stopped since it was prescribed.
        Err(failure) => return missing(t, failure, say!(t, "chart.subject.medications")),
    };
    let written = record.prescriptions.as_deref();
    let current = Current::all(t, listed, written.unwrap_or_default());
    html! {
        @if written.is_ok() || !current.is_empty() { (draw(&current)) }
        @if let Err(failure) = written { (missing(t, failure, say!(t, "chart.subject.prescriptions"))) }
    }
}

const NO_MEDICINES: Nothing = Nothing {
    icon: Icon::Pill,
    title: message!("chart.empty.medications.title"),
    message: message!("chart.empty.medications.message"),
    action: message!("chart.empty.medications.action"),
    address: "/orders",
    variant: ButtonVariant::Secondary,
};

const LISTS: Lists = Lists {
    title: message!("chart.medications.title"),
    nothing: message!("chart.summary.noMedications"),
    now: ("medications", message!("chart.medications.caption")),
    others_title: message!("chart.medications.notActive.title"),
    others: (
        "medications-not-active",
        message!("chart.medications.notActive.caption"),
    ),
};

pub(crate) fn panel(visit: &Visit, record: &Record, staff: &Staff) -> Answer<Html> {
    let t = visit.t;
    let patient = record.patient.id;
    let prescribed = &record.prescriptions;
    let add = add(record, say!(t, "chart.medications.add"), &new(patient));
    let taken = record.medicines.as_ref().map_err(Clone::clone);
    let nothing_is_known = taken.as_ref().is_ok_and(|taken| taken.is_empty())
        && prescribed.as_ref().is_ok_and(Vec::is_empty);
    if nothing_is_known {
        return Ok(html! { (add) (nothing(t, &NO_MEDICINES)) });
    }
    let taken = visit.part(say!(t, "chart.subject.medications"), taken, |taken| {
        // The second list is everything that is not on the first, whatever its state. A medicine that is on hold is on
        // the chart, and one that is on neither list would look as if nobody had ever given it.
        let (active, others): (Vec<_>, Vec<_>) =
            taken.iter().partition(|medicine| is_active(medicine));
        // What was prescribed is current as well and stands in the table below. So a list without anything only says that
        // they have nothing when the prescriptions came and none of them counts.
        let written = prescribed.as_deref();
        let has_none = written.is_ok_and(|written| Current::all(t, taken, written).is_empty());
        let nothing = match has_none {
            true => LISTS.nothing,
            false => message!("chart.medications.onlyPrescribed"),
        };
        let lists = Lists { nothing, ..LISTS };
        lists.draw(t, &active, &others, |id, caption, rows| {
            table(t, id, caption, rows, record.is_open())
        })
    })?;
    Ok(html! {
        (add)
        (taken)
        (Card {
            title: say!(t, "chart.prescriptions.title"),
            body: match prescribed {
                Ok(prescribed) => prescriptions(t, staff, prescribed),
                Err(failure) => missing(t, failure, say!(t, "chart.subject.prescriptions")),
            },
            ..Card::default()
        })
    })
}

fn table(
    t: Language,
    id: &str,
    caption: &str,
    rows: &[&MedicationStatementAnswer],
    can_change: bool,
) -> Html {
    // Of one that they still take, it is the day until which they are to take it.
    let last_day = match rows.iter().all(|medicine| is_active(medicine)) {
        true => say!(t, "chart.medications.column.until"),
        false => say!(t, "chart.medications.column.stopped"),
    };
    let columns = [
        Column {
            header: say!(t, "chart.medications.column.drug"),
            cell: &|medicine: &&MedicationStatementAnswer| {
                html! {
                    span class="or-chart-cell__text" { (medicine.display) }
                    @if let Some(code) = &medicine.rxnorm_code {
                        span class="or-caption or-chart-cell__sub" { "RxNorm " span class="or-mono" { (code) } }
                    }
                    @if let Some(note) = &medicine.note { span class="or-caption or-chart-cell__sub" { (note) } }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.medications.column.sig"),
            cell: &|medicine| html! { span class="or-chart-cell__text" { (directions(t, medicine)) } },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.medications.column.status"),
            cell: &|medicine| html! { (t.text(words::medicine_status(medicine.status))) },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.medications.column.started"),
            cell: &|medicine| html! { (format::date(t, medicine.effective_start)) },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.medications.column.source"),
            cell: &|medicine| html! { (t.text(words::medicine_source(medicine.source))) },
            ..Column::default()
        },
    ];
    let stopped = Column {
        header: last_day,
        cell: &|medicine: &&MedicationStatementAnswer| html! { (format::date(t, medicine.effective_end)) },
        ..Column::default()
    };
    let has_ended = |medicine: &&MedicationStatementAnswer| {
        !is_active(medicine) || medicine.effective_end.is_some()
    };
    let has_ended = rows.iter().any(has_ended);
    let columns = columns.into_iter().chain(has_ended.then_some(stopped));
    let link = |medicine: &&MedicationStatementAnswer| {
        link_to(t, &medicine.display, &one(medicine.patient_id, medicine.id))
    };
    let columns = changeable(t, columns, can_change.then_some(&link));
    html! {
        (Table {
            caption,
            id,
            rows,
            row_id: &|medicine| format!("medication-{}", medicine.id),
            columns: &columns,
        })
    }
}

/// What was prescribed here, with the number of refills that went with it. How many are left is known to whoever gives
/// them out, so the heading says that these are the ones that were allowed.
fn prescriptions(t: Language, staff: &Staff, prescribed: &[PrescriptionAnswer]) -> Html {
    html! {
        @if prescribed.is_empty() {
            p class="or-body" { (say!(t, "chart.prescriptions.none")) }
        } @else {
            (Table {
                caption: say!(t, "chart.prescriptions.caption"),
                id: "prescriptions",
                rows: prescribed,
                row_id: &|one| format!("prescription-{}", one.id),
                columns: &[
                    Column {
                        header: say!(t, "chart.medications.column.drug"),
                        cell: &|one| html! { (one.display) },
                        ..Column::default()
                    },
                    Column {
                        header: say!(t, "chart.medications.column.sig"),
                        cell: &|one| html! { span class="or-chart-cell__text" { (one.sig_text) } },
                        ..Column::default()
                    },
                    Column {
                        header: say!(t, "chart.medications.column.status"),
                        cell: &|one| html! {
                            @let has_failed = one.status == MedicationRequestStatus::Error;
                            @let tone = if has_failed { BadgeTone::Danger } else { BadgeTone::Neutral };
                            (Badge { label: t.text(words::prescription_status(one.status)), tone, ..Badge::default() })
                        },
                        ..Column::default()
                    },
                    Column {
                        header: say!(t, "chart.medications.column.prescriber"),
                        cell: &|one| html! { (staff.name(t, one.prescriber_id)) },
                        ..Column::default()
                    },
                    Column {
                        header: say!(t, "chart.prescriptions.column.written"),
                        cell: &|one| html! { (format::date(t, one.written_at.day())) },
                        ..Column::default()
                    },
                    Column {
                        header: say!(t, "chart.prescriptions.column.refills"),
                        numeric: true,
                        cell: &|one| html! { (one.refills) },
                        ..Column::default()
                    },
                ],
            })
        }
    }
}

/// What somebody types into the form. The names are those of the API, so what it has against one of them stands at the
/// right field.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Draft {
    display: String,
    rxnorm_code: String,
    sig_text: String,
    status: Option<MedicationStatementStatus>,
    source: Option<MedicationSource>,
    effective_start: String,
    effective_end: String,
    note: String,
    /// The match of the code list that somebody takes, and the one that they took before.
    pick: String,
    taken: String,
    step: Step,
    /// What the check had against it, as far as somebody has read it.
    read: Vec<String>,
    /// The row that is on the page.
    seen: Seen,
}

impl Draft {
    /// What the API takes a medicine for when nothing else is said, so that everybody sees it before it is recorded.
    fn blank() -> Self {
        Self {
            status: Some(MedicationStatementStatus::Active),
            source: Some(MedicationSource::Reported),
            ..Self::default()
        }
    }

    fn of(known: &MedicationStatementAnswer) -> Self {
        Self {
            display: known.display.clone(),
            sig_text: known.sig_text.clone().unwrap_or_default(),
            status: Some(known.status),
            source: Some(known.source),
            effective_end: known
                .effective_end
                .map(|day| day.to_string())
                .unwrap_or_default(),
            note: known.note.clone().unwrap_or_default(),
            ..Self::default()
        }
    }

    fn to_record(
        &self,
        visit: &Visit,
        record: &Record,
    ) -> Result<NewMedicationStatement, Mistakes> {
        let t = visit.t;
        let mut read = Reader::new(visit, record);
        let display = say!(t, "chart.medications.mistake.display");
        let display = read.text(name!(self.display), &self.display, display);
        let known = read.known(&record.medicines, say!(t, "chart.subject.medications"));
        // What somebody is about to take may begin on a day that is still to come.
        let start = match self.status {
            Some(MedicationStatementStatus::Intended) => {
                read.any_day(name!(self.effective_start), &self.effective_start)
            }
            _ => read.day(name!(self.effective_start), &self.effective_start),
        };
        let end = read.any_day(name!(self.effective_end), &self.effective_end);
        read.in_order(name!(self.effective_end), start, end);
        let code = typed(&self.rxnorm_code);
        let is_it = |known: &&MedicationStatementAnswer| {
            known.display.trim().to_lowercase() == display.to_lowercase()
                || (code.is_some() && known.rxnorm_code == code)
        };
        let known: Vec<_> = known.iter().filter(is_it).collect();
        // One that they do not take now may be there twice, for other days.
        let is_same = |known: &&MedicationStatementAnswer| {
            Some(known.status) == self.status
                && (known.effective_start, known.effective_end) == (start, end)
        };
        let is_taken = self.status == Some(MedicationStatementStatus::Active);
        if is_taken && known.iter().any(|known| is_active(known)) {
            read.mistakes.at(
                name!(self.display),
                say!(t, "chart.medications.mistake.known"),
            );
        } else if known.iter().any(is_same) {
            read.mistakes
                .at(name!(self.display), say!(t, "chart.form.mistake.same"));
        }
        // The check goes by the code, so the code has to be that of the medicine whose name stands beside it.
        let means = code.as_deref();
        let means = means.and_then(|code| codes::meaning(&self.taken, code, &display));
        if let Some(name) = means {
            read.mistakes.at(
                name!(self.rxnorm_code),
                say!(t, "chart.medications.mistake.code", name = name),
            );
        }
        let new = NewMedicationStatement {
            patient_id: record.patient.id,
            encounter_id: None,
            rxnorm_code: code,
            display,
            sig_text: typed(&self.sig_text),
            status: self.status,
            source: self.source,
            effective_start: start,
            effective_end: end,
            note: typed(&self.note),
        };
        read.read(new)
    }

    fn to_change(
        &self,
        visit: &Visit,
        record: &Record,
        known: &MedicationStatementAnswer,
    ) -> Result<MedicationStatementChange, Mistakes> {
        let mut read = Reader::new(visit, record);
        read.seen(&self.seen, known.updated_at);
        let end = read.any_day(name!(self.effective_end), &self.effective_end);
        read.in_order(name!(self.effective_end), known.effective_start, end);
        let sig_text = known.sig_text.as_deref();
        // A code stays as it is, and the check goes by it. With another name beside it the entry would be two medicines.
        let display = match known.rxnorm_code {
            None => read.new_text(name!(self.display), &self.display, Some(&known.display)),
            Some(_) => None,
        };
        // Whoever takes a medicine again has no last day until somebody writes one down, so that field may be empty. The API
        // takes a day that is over away when it is told that they take it.
        let goes_on = end.is_none()
            && self.status.is_some_and(is_taken)
            && is_over(known.status, known.effective_end, today(visit));
        let effective_end = match goes_on {
            true => None,
            false => read.new_value(name!(self.effective_end), end, known.effective_end),
        };
        let change = MedicationStatementChange {
            status: self.status.filter(|new| goes_on || *new != known.status),
            source: self.source.filter(|new| *new != known.source),
            display,
            sig_text: read.new_text(name!(self.sig_text), &self.sig_text, sig_text),
            effective_end,
            note: read.new_text(name!(self.note), &self.note, known.note.as_deref()),
        };
        read.change(change)
    }
}

pub(crate) async fn blank(visit: Visit, Id(patient): Id) -> Answer {
    let record = Record::read(&visit, patient).await?.writable(visit.t)?;
    let draft = Draft::blank();
    let form = Form::new(&draft).named(FORM);
    new_page(&visit, &record, &form, Lookup::Closed, &Check::None)
}

pub(crate) async fn record(Id(patient): Id, change: Change<Draft>) -> Answer<Reply> {
    let t = change.t;
    let record = Record::read(&change, patient).await?.writable(t)?;
    let draft = &change.values;
    let none = Mistakes::default();
    if let Some((code, display)) = codes::taken(&draft.pick) {
        let draft = Draft {
            rxnorm_code: code,
            display,
            taken: draft.pick.clone(),
            ..draft.clone()
        };
        let form = Form::new(&draft).named(FORM);
        return change.ask(new_page(
            &change,
            &record,
            &form,
            Lookup::Taken,
            &Check::None,
        )?);
    }
    let form = change.form(&none).named(FORM);
    match draft.step {
        Step::Record | Step::Anyway => {}
        Step::Change => {
            return change.ask(new_page(
                &change,
                &record,
                &form,
                Lookup::Closed,
                &Check::None,
            )?);
        }
        Step::Find => {
            let found = codes::find(&change, RXNORM, &draft.display).await;
            return change.ask(new_page(&change, &record, &form, found, &Check::None)?);
        }
    }
    let mut check = Check::None;
    let answer = match draft.to_record(&change, &record) {
        Ok(new) => {
            if new.status.is_none_or(is_taken) {
                let medicine = MedicationToScreen {
                    patient_id: patient,
                    rxnorm_code: new.rxnorm_code.clone(),
                    display: new.display.clone(),
                    statement_id: None,
                    prescription_id: None,
                };
                check = Check::of(&change, &medicine).await?;
            }
            if !check.is_settled(draft.step, &draft.read) {
                return change.ask(new_page(&change, &record, &form, Lookup::Closed, &check)?);
            }
            change
                .post::<MedicationStatementAnswer>(path::STATEMENTS, &new)
                .await
        }
        Err(mistakes) => Err(mistakes),
    };
    let title = say!(t, "chart.medications.recorded");
    let said = |saved: MedicationStatementAnswer| said(t, title, &saved, &check);
    ended(
        &change,
        FORM,
        answer,
        &at(patient, Tab::Medications),
        said,
        |form| new_page(&change, &record, form, Lookup::Closed, &Check::None),
    )
}

pub(crate) async fn save(
    Id((patient, id)): Id<(Uuid, Uuid)>,
    mut change: Change<Draft>,
) -> Answer<Reply> {
    let t = change.t;
    let record = Record::read(&change, patient).await?.writable(t)?;
    let known: MedicationStatementAnswer = up_to_date(&mut change, &record, id).await?;
    let draft = &change.values;
    let none = Mistakes::default();
    // Whoever goes back to an entry that somebody else has changed in the meantime is told so, like everybody who saves one.
    if draft.step == Step::Change && draft.seen.is_of(known.updated_at) {
        let form = change.form(&none).named(FORM);
        return change.ask(page(&change, &record, &form, &known, &Check::None));
    }
    let mut check = Check::None;
    let answer = match draft.to_change(&change, &record, &known) {
        Ok(new) => {
            // They take it from now on, or it is another medicine than the one that was checked. What they were going to take
            // was checked when it was written down. Since then somebody may have found an allergy.
            let begins = new.status == Some(MedicationStatementStatus::Active)
                || new.status.is_some_and(is_taken) && !is_taken(known.status);
            let is_another = new.display.is_some() && is_taken(new.status.unwrap_or(known.status));
            if begins || is_another {
                let medicine = MedicationToScreen {
                    patient_id: patient,
                    rxnorm_code: known.rxnorm_code.clone(),
                    display: new.display.clone().unwrap_or_else(|| known.display.clone()),
                    statement_id: Some(id),
                    prescription_id: None,
                };
                check = Check::of(&change, &medicine).await?;
            }
            if !check.is_settled(draft.step, &draft.read) {
                let form = change.form(&none).named(FORM);
                return change.ask(page(&change, &record, &form, &known, &check));
            }
            change
                .patch::<MedicationStatementAnswer>(&path::statement(id), &new)
                .await
        }
        Err(mistakes) => Err(mistakes),
    };
    let title = say!(t, "chart.form.changed");
    let said = |saved: MedicationStatementAnswer| said(t, title, &saved, &check);
    ended(
        &change,
        FORM,
        answer,
        &at(patient, Tab::Medications),
        said,
        |form| Ok(page(&change, &record, form, &known, &Check::None)),
    )
}

/// What the next page says: what the API has recorded, and what came of the check.
fn said(t: Language, title: &str, saved: &MedicationStatementAnswer, check: &Check) -> Message {
    let status = t.text(words::medicine_status(saved.status));
    let name = saved.display.as_str();
    let text = say!(t, "chart.form.changedTo", name = name, status = status);
    let text = format!("{text} {}", check.words(t));
    Message::done(title, text.trim())
}

fn new_page(
    visit: &Visit,
    record: &Record,
    form: &Form<'_, Draft>,
    lookup: Lookup,
    check: &Check,
) -> Answer {
    let t = visit.t;
    let patient = record.patient.id;
    let back = at(patient, Tab::Medications);
    let title = say!(t, "chart.medications.add");
    let display = field!(form.display);
    let name = display.input(say!(t, "chart.medications.column.drug"));
    let name = codes::field(visit, form, name, &form.values.taken, lookup)?;
    let body = html! {
        (Card {
            body: html! {
                (name)
                div class="or-chart-form" {
                    (Input {
                        mono: true,
                        hint: say!(t, "chart.medications.field.codeHint"),
                        ..field!(form.rxnorm_code).input(say!(t, "chart.medications.field.code"))
                    })
                    (Input { ..field!(form.sig_text).input(say!(t, "chart.medications.column.sig")) })
                    (states(t, form, false))
                    (Input {
                        kind: InputKind::Date,
                        ..field!(form.effective_start).input(say!(t, "chart.medications.column.started"))
                    })
                    (ending(t, form))
                }
                (buttons(t, &back, say!(t, "chart.form.record"), codes::RECORD))
            },
            ..Card::default()
        })
        (check.question(t, form))
    };
    Ok(sheet::page(
        visit,
        record,
        &back,
        title,
        html! { (sheet::form(t, form, &new(patient), body)) },
    ))
}

impl Entry for MedicationStatementAnswer {
    type Draft = Draft;
    const FORM: &str = FORM;
    const TAB: Tab = Tab::Medications;

    fn path(id: Uuid) -> String {
        path::statement(id)
    }

    fn patient(&self) -> Uuid {
        self.patient_id
    }

    fn draft(&self) -> Draft {
        Draft::of(self)
    }

    fn page(&self, visit: &Visit, record: &Record, form: &Form<'_, Draft>) -> Answer {
        Ok(page(visit, record, form, self, &Check::None))
    }
}

fn page(
    visit: &Visit,
    record: &Record,
    form: &Form<'_, Draft>,
    known: &MedicationStatementAnswer,
    check: &Check,
) -> Page {
    let t = visit.t;
    let page = Changing {
        form,
        action: one(record.patient.id, known.id),
        name: &known.display,
        seen: sheet::seen(known.updated_at, &known.draft()),
        now: table(t, "now", say!(t, "chart.form.now"), &[known], false),
        fields: html! {
            @if known.rxnorm_code.is_none() {
                (Input { required: true, ..field!(form.display).input(say!(t, "chart.medications.column.drug")) })
            }
            (Input { ..field!(form.sig_text).input(say!(t, "chart.medications.column.sig")) })
            (states(t, form, true))
            (ending(t, form))
        },
        press: codes::RECORD,
        question: check.question(t, form),
    };
    page.page(visit, record, Tab::Medications)
}

/// Whether they take it, and who says so. What was written down by mistake is on the chart already.
fn states(t: Language, form: &Form<'_, Draft>, is_known: bool) -> Html {
    use MedicationStatementStatus::{
        Active, Completed, EnteredInError, Intended, NotTaken, OnHold, Stopped, Unknown,
    };
    let states = [
        Active, Intended, OnHold, Stopped, Completed, NotTaken, Unknown,
    ];
    let states = states.into_iter().chain(is_known.then_some(EnteredInError));
    let sources = [
        MedicationSource::Reported,
        MedicationSource::Prescribed,
        MedicationSource::Reconciled,
        MedicationSource::Imported,
    ];
    html! {
        (field!(form.status).select(
            say!(t, "chart.medications.column.status"),
            choices(t, None, states, words::medicine_status),
        ))
        (field!(form.source).select(
            say!(t, "chart.medications.column.source"),
            choices(t, None, sources, words::medicine_source),
        ))
    }
}

fn ending(t: Language, form: &Form<'_, Draft>) -> Html {
    html! {
        (Input {
            kind: InputKind::Date,
            ..field!(form.effective_end).input(say!(t, "chart.medications.column.until"))
        })
        (field!(form.note).textarea(say!(t, "chart.form.note")))
    }
}
