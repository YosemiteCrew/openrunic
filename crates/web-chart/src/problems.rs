//! What a patient has, and what they had.

use maud::{Html, html};
use openrunic_api_clinical::path;
use openrunic_api_clinical::problems::{
    NewProblem, ProblemAnswer, ProblemChange, ProblemDetails, goes_on,
};
use openrunic_app_core::{
    Answer, Change, Form, Id, Message, Mistakes, Reply, Visit, field, format, name,
};
use openrunic_database::tables::clinical::{
    ConditionCategory, ConditionClinicalStatus, ConditionVerificationStatus,
};
use openrunic_i18n::{Language, message, say};
use openrunic_ui::{Badge, BadgeTone, Card, Column, Icon, Input, InputKind, Press, Table};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::chart::{Lists, Tab, add, at, change as link_to, changeable, nothing_yet, of};
use crate::codes::{self, Lookup, Step};
use crate::entry::{Changing, Entry, SavedAtOnce};
use crate::record::Record;
use crate::sheet::{self, Reader, Seen, buttons, choices, ended, typed};
use crate::words;

/// The id of the form, and the beginning of the ids in it.
const FORM: &str = "problem";

/// The code list that a problem is chosen from.
pub(crate) const ICD_10: &str = "http://hl7.org/fhir/sid/icd-10-cm";

pub(crate) fn new(patient: Uuid) -> String {
    format!("{}/problems/new", of(patient))
}

fn one(patient: Uuid, problem: Uuid) -> String {
    format!("{}/problems/{problem}", of(patient))
}

/// Whether it stands on the list of what they have now. What was only written down for the bill of a visit does not, nor
/// does what turned out to be something else.
pub(crate) fn is_active(problem: &ProblemAnswer) -> bool {
    let holds = !matches!(
        problem.verification_status,
        ConditionVerificationStatus::Refuted | ConditionVerificationStatus::EnteredInError
    );
    let is_on_the_list = problem.category == ConditionCategory::ProblemListItem;
    is_on_the_list && goes_on(problem.clinical_status) && holds
}

/// What it is called. A suspicion says that it is one, wherever the name stands.
pub(crate) fn name(t: Language, problem: &ProblemAnswer) -> Html {
    html! {
        (problem.display)
        @if problem.verification_status != ConditionVerificationStatus::Confirmed {
            " " (Badge { label: t.text(words::certainty(problem.verification_status)), ..Badge::default() })
        }
    }
}

/// "ICD-10, since 18 Feb 2022, active".
pub(crate) fn about(t: Language, problem: &ProblemAnswer) -> String {
    let system = system(&problem.code_system);
    let status = t.text(words::problem_status_inline(problem.clinical_status));
    match problem.onset_date {
        Some(onset) => say!(
            t,
            "chart.summary.problemMeta",
            system = system,
            onset = format::date(t, onset),
            status = status
        ),
        None => say!(
            t,
            "chart.summary.problemMetaNoOnset",
            system = system,
            status = status
        ),
    }
}

/// What people call a code list. One that is not known here is named by its address, so that nobody takes its codes for
/// those of another.
fn system(system: &str) -> &str {
    match system {
        ICD_10 => "ICD-10",
        "http://snomed.info/sct" => "SNOMED CT",
        other => other,
    }
}

const LISTS: Lists = Lists {
    title: message!("chart.summary.activeProblems"),
    nothing: message!("chart.summary.noActiveProblems"),
    now: ("problems", message!("chart.problems.caption")),
    others_title: message!("chart.problems.others.title"),
    others: ("problems-others", message!("chart.problems.others.caption")),
};

pub(crate) fn panel(t: Language, record: &Record, known: &[ProblemAnswer]) -> Html {
    let patient = record.patient.id;
    if known.is_empty() {
        let words = [
            say!(t, "chart.rail.problems.none"),
            say!(t, "chart.empty.problems.message"),
            say!(t, "chart.problems.add"),
        ];
        return nothing_yet(record, Icon::ClipboardList, words, &new(patient));
    }
    let (active, others): (Vec<_>, Vec<_>) = known.iter().partition(|problem| is_active(problem));
    html! {
        (add(record, say!(t, "chart.problems.add"), &new(patient)))
        (LISTS.draw(t, &active, &others, |id, caption, rows| table(t, id, caption, rows, record.is_open())))
    }
}

fn table(t: Language, id: &str, caption: &str, rows: &[&ProblemAnswer], can_change: bool) -> Html {
    let columns = [
        Column {
            header: say!(t, "chart.problems.column.problem"),
            cell: &|problem: &&ProblemAnswer| {
                html! {
                    span class="or-chart-cell__text" { (name(t, problem)) }
                    @if let Some(note) = &problem.note { span class="or-caption or-chart-cell__sub" { (note) } }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.problems.column.code"),
            cell: &|problem| {
                html! {
                    span class="or-mono" { (problem.code) }
                    span class="or-caption or-chart-cell__sub" { (system(&problem.code_system)) }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.problems.column.category"),
            cell: &|problem| html! { (t.text(words::problem_category(problem.category))) },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.problems.column.status"),
            cell: &|problem| {
                html! {
                    @let tone = if is_active(problem) { BadgeTone::Success } else { BadgeTone::Neutral };
                    (Badge { label: t.text(words::problem_status(problem.clinical_status)), tone, ..Badge::default() })
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.problems.column.since"),
            cell: &|problem| html! { (format::date(t, problem.onset_date)) },
            ..Column::default()
        },
    ];
    // Nobody has forgotten the last day of something that goes on. The column is there when one of the rows is over.
    let until = Column {
        header: say!(t, "chart.problems.column.until"),
        cell: &|problem: &&ProblemAnswer| html! { (format::date(t, problem.abatement_date)) },
        ..Column::default()
    };
    let is_over =
        |problem: &&ProblemAnswer| !is_active(problem) || problem.abatement_date.is_some();
    let columns = columns
        .into_iter()
        .chain(rows.iter().any(is_over).then_some(until));
    let link = |problem: &&ProblemAnswer| {
        link_to(t, &problem.display, &one(problem.patient_id, problem.id))
    };
    let columns = changeable(t, columns, can_change.then_some(&link));
    html! {
        (Table {
            caption,
            id,
            rows,
            row_id: &|problem| format!("problem-{}", problem.id),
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
    code: String,
    category: Option<ConditionCategory>,
    clinical_status: Option<ConditionClinicalStatus>,
    verification_status: Option<ConditionVerificationStatus>,
    onset_date: String,
    abatement_date: String,
    note: String,
    /// The match of the code list that somebody takes, and the one that they took before.
    pick: String,
    taken: String,
    step: Step,
    /// The row that is on the page.
    seen: Seen,
}

impl Draft {
    /// What the API takes a problem for when nothing else is said, so that everybody sees it before it is recorded.
    fn blank() -> Self {
        Self {
            category: Some(ConditionCategory::ProblemListItem),
            clinical_status: Some(ConditionClinicalStatus::Active),
            verification_status: Some(ConditionVerificationStatus::Confirmed),
            ..Self::default()
        }
    }

    fn of(known: &ProblemAnswer) -> Self {
        Self {
            display: known.display.clone(),
            category: Some(known.category),
            clinical_status: Some(known.clinical_status),
            verification_status: Some(known.verification_status),
            abatement_date: known
                .abatement_date
                .map(|day| day.to_string())
                .unwrap_or_default(),
            note: known.note.clone().unwrap_or_default(),
            ..Self::default()
        }
    }

    fn to_record(&self, visit: &Visit, record: &Record) -> Result<NewProblem, Mistakes> {
        let t = visit.t;
        let mut read = Reader::new(visit, record);
        let display = say!(t, "chart.problems.mistake.display");
        let display = read.text(name!(self.display), &self.display, display);
        let code = read.text(
            name!(self.code),
            &self.code,
            say!(t, "chart.problems.mistake.code"),
        );
        if let Some(name) = codes::meaning(&self.taken, &code, &display) {
            let mistake = say!(t, "chart.problems.mistake.codeOf", name = name);
            read.mistakes.at(name!(self.code), mistake);
        }
        let known = read.known(&record.problems, say!(t, "chart.subject.problems"));
        let onset = read.day(name!(self.onset_date), &self.onset_date);
        let abatement = read.day(name!(self.abatement_date), &self.abatement_date);
        read.in_order(name!(self.abatement_date), onset, abatement);
        let is_it = |known: &&ProblemAnswer| {
            known.code.eq_ignore_ascii_case(&code)
                && known.display.trim().to_lowercase() == display.to_lowercase()
        };
        let known: Vec<_> = known.iter().filter(is_it).collect();
        // One that is over may have been there before, and a diagnosis may be that of several visits, each with its days.
        let is_same = |known: &&ProblemAnswer| {
            (Some(known.category), Some(known.clinical_status))
                == (self.category, self.clinical_status)
                && (known.onset_date, known.abatement_date) == (onset, abatement)
        };
        let is_on_the_list = self.category == Some(ConditionCategory::ProblemListItem);
        if is_on_the_list && known.iter().any(|known| is_active(known)) {
            read.mistakes
                .at(name!(self.display), say!(t, "chart.problems.mistake.known"));
        } else if known.iter().any(is_same) {
            read.mistakes
                .at(name!(self.display), say!(t, "chart.form.mistake.same"));
        }
        let new = NewProblem {
            patient_id: record.patient.id,
            encounter_id: None,
            category: self.category,
            code,
            code_system: Some(ICD_10.to_owned()),
            display,
            snomed_code: None,
            clinical_status: self.clinical_status,
            verification_status: self.verification_status,
            onset_date: onset,
            details: ProblemDetails {
                abatement_date: abatement,
                note: typed(&self.note),
                ..ProblemDetails::default()
            },
        };
        read.read(new)
    }

    fn to_change(
        &self,
        visit: &Visit,
        record: &Record,
        known: &ProblemAnswer,
    ) -> Result<ProblemChange, Mistakes> {
        let mut read = Reader::new(visit, record);
        read.seen(&self.seen, known.updated_at);
        let abatement = read.day(name!(self.abatement_date), &self.abatement_date);
        read.in_order(name!(self.abatement_date), known.onset_date, abatement);
        let certainty = self.verification_status;
        // What has come back is not over, so its last day may be empty. The API takes the one that is there away when it is
        // told that somebody has the problem now.
        let is_back = abatement.is_none()
            && known.abatement_date.is_some()
            && self.clinical_status.is_some_and(goes_on);
        let abatement_date = match is_back {
            true => None,
            false => read.new_value(name!(self.abatement_date), abatement, known.abatement_date),
        };
        let change = ProblemChange {
            category: self.category.filter(|new| *new != known.category),
            display: read.new_text(name!(self.display), &self.display, Some(&known.display)),
            clinical_status: self
                .clinical_status
                .filter(|new| is_back || *new != known.clinical_status),
            verification_status: certainty.filter(|new| *new != known.verification_status),
            details: ProblemDetails {
                abatement_date,
                note: read.new_text(name!(self.note), &self.note, known.note.as_deref()),
                ..ProblemDetails::default()
            },
        };
        read.change(change)
    }
}

pub(crate) async fn blank(visit: Visit, Id(patient): Id) -> Answer {
    let record = Record::read(&visit, patient).await?.writable(visit.t)?;
    let draft = Draft::blank();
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
    if let Some((code, display)) = codes::taken(&draft.pick) {
        let draft = Draft {
            code,
            display,
            taken: draft.pick.clone(),
            ..draft.clone()
        };
        let form = Form::new(&draft).named(FORM);
        return change.ask(new_page(&change, &record, &form, Lookup::Taken)?);
    }
    if draft.step != Step::Record {
        let found = codes::find(&change, ICD_10, &draft.display).await;
        let none = Mistakes::default();
        let form = change.form(&none).named(FORM);
        return change.ask(new_page(&change, &record, &form, found)?);
    }
    let answer = match draft.to_record(&change, &record) {
        Ok(new) => change.post::<ProblemAnswer>(path::PROBLEMS, &new).await,
        Err(mistakes) => Err(mistakes),
    };
    let said = |saved: ProblemAnswer| {
        let text = say!(
            t,
            "chart.problems.recordedAs",
            name = saved.display,
            code = saved.code
        );
        Message::done(say!(t, "chart.problems.recorded"), text)
    };
    ended(
        &change,
        FORM,
        answer,
        &at(patient, Tab::Problems),
        said,
        |form| new_page(&change, &record, form, Lookup::Closed),
    )
}

fn new_page(visit: &Visit, record: &Record, form: &Form<'_, Draft>, lookup: Lookup) -> Answer {
    let t = visit.t;
    let patient = record.patient.id;
    let back = at(patient, Tab::Problems);
    let title = say!(t, "chart.problems.add");
    let display = field!(form.display);
    let name = display.input(say!(t, "chart.problems.column.problem"));
    let name = codes::field(visit, form, name, &form.values.taken, lookup)?;
    let body = html! {
        (Card {
            body: html! {
                (name)
                div class="or-chart-form" {
                    (Input {
                        required: true,
                        mono: true,
                        ..field!(form.code).input(say!(t, "chart.problems.field.code"))
                    })
                    (states(t, form, None))
                    (Input {
                        kind: InputKind::Date,
                        ..field!(form.onset_date).input(say!(t, "chart.problems.column.since"))
                    })
                    (ending(t, form))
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

impl Entry for ProblemAnswer {
    type Draft = Draft;
    const FORM: &str = FORM;
    const TAB: Tab = Tab::Problems;

    fn path(id: Uuid) -> String {
        path::problem(id)
    }

    fn patient(&self) -> Uuid {
        self.patient_id
    }

    fn draft(&self) -> Draft {
        Draft::of(self)
    }

    fn page(&self, visit: &Visit, record: &Record, form: &Form<'_, Draft>) -> Answer {
        let t = visit.t;
        let code = self.code.as_str();
        let code = say!(t, "chart.problems.field.nameHint", code = code);
        let page = Changing {
            form,
            action: one(record.patient.id, self.id),
            name: &self.display,
            seen: sheet::seen(self.updated_at, &self.draft()),
            now: table(t, "now", say!(t, "chart.form.now"), &[self], false),
            fields: html! {
                (Input {
                    required: true,
                    hint: &code,
                    ..field!(form.display).input(say!(t, "chart.problems.column.problem"))
                })
                (states(t, form, Some(self)))
                (ending(t, form))
            },
            press: Press::Submit,
            question: Html::default(),
        };
        Ok(page.page(visit, record, Self::TAB))
    }
}

impl SavedAtOnce for ProblemAnswer {
    type Change = ProblemChange;

    fn change(
        &self,
        draft: &Draft,
        visit: &Visit,
        record: &Record,
    ) -> Result<ProblemChange, Mistakes> {
        draft.to_change(visit, record, self)
    }

    fn said(self, t: Language) -> String {
        let status = t.text(words::problem_status(self.clinical_status));
        say!(
            t,
            "chart.form.changedTo",
            name = self.display,
            status = status
        )
    }
}

/// Of what kind it is, how it is going, and how sure they are. What was written down by mistake is on the chart already.
///
/// The diagnoses of a visit are numbered, and its charges point at those numbers. So one that is `known` stays a diagnosis,
/// or something else.
fn states(t: Language, form: &Form<'_, Draft>, known: Option<&ProblemAnswer>) -> Html {
    use ConditionClinicalStatus::{Active, Inactive, Recurrence, Relapse, Remission, Resolved};
    use ConditionVerificationStatus::{
        Confirmed, Differential, EnteredInError, Provisional, Refuted, Unconfirmed,
    };
    let kinds = [
        ConditionCategory::ProblemListItem,
        ConditionCategory::EncounterDiagnosis,
        ConditionCategory::Surgery,
        ConditionCategory::Dental,
    ];
    let is_diagnosis = |kind| kind == ConditionCategory::EncounterDiagnosis;
    let numbered = known.filter(|known| known.encounter_id.is_some());
    let kinds = kinds.into_iter().filter(|kind| {
        numbered.is_none_or(|known| is_diagnosis(known.category) == is_diagnosis(*kind))
    });
    let certainties = [Confirmed, Provisional, Unconfirmed, Differential, Refuted];
    let certainties = certainties.into_iter().chain(known.map(|_| EnteredInError));
    html! {
        (field!(form.category).select(
            say!(t, "chart.problems.column.category"),
            choices(t, None, kinds, words::problem_category),
        ))
        (field!(form.clinical_status).select(
            say!(t, "chart.problems.column.status"),
            choices(t, None, [Active, Recurrence, Relapse, Remission, Inactive, Resolved], words::problem_status),
        ))
        (field!(form.verification_status).select(
            say!(t, "chart.problems.field.certainty"),
            choices(t, None, certainties, words::certainty),
        ))
    }
}

fn ending(t: Language, form: &Form<'_, Draft>) -> Html {
    html! {
        (Input {
            kind: InputKind::Date,
            hint: say!(t, "chart.problems.field.untilHint"),
            ..field!(form.abatement_date).input(say!(t, "chart.problems.column.until"))
        })
        (field!(form.note).textarea(say!(t, "chart.form.note")))
    }
}
