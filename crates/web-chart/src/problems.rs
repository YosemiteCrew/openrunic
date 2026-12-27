//! What a patient has, and what they had.

use maud::{Html, html};
use openrunic_api_clinical::path;
use openrunic_api_clinical::problems::{NewProblem, ProblemAnswer, ProblemChange};
use openrunic_app_core::{
    Answer, Change, Form, Id, Message, Mistakes, Page, Reply, Visit, field, format, name,
};
use openrunic_database::tables::clinical::{
    ConditionCategory, ConditionClinicalStatus, ConditionVerificationStatus,
};
use openrunic_i18n::{Language, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, Column, EmptyState, Icon, Input, InputKind,
    Press, Table,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::chart::{Tab, add, at, change as link_to, changeable, of};
use crate::codes::{self, Lookup, Step};
use crate::record::Record;
use crate::sheet::{self, Reader, buttons, choices, ended, typed};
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
    let goes_on = matches!(
        problem.clinical_status,
        ConditionClinicalStatus::Active
            | ConditionClinicalStatus::Recurrence
            | ConditionClinicalStatus::Relapse
    );
    let holds = !matches!(
        problem.verification_status,
        ConditionVerificationStatus::Refuted | ConditionVerificationStatus::EnteredInError
    );
    problem.category == ConditionCategory::ProblemListItem && goes_on && holds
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

pub(crate) fn panel(t: Language, record: &Record, known: &[ProblemAnswer]) -> Html {
    let patient = record.patient.id;
    if known.is_empty() {
        return html! {
            (EmptyState {
                icon: Some(Icon::ClipboardList),
                title: say!(t, "chart.rail.problems.none"),
                message: say!(t, "chart.empty.problems.message"),
                action: record.is_open().then(|| html! {
                    (Button {
                        label: say!(t, "chart.problems.add"),
                        icon: Some(Icon::Plus),
                        variant: ButtonVariant::Secondary,
                        press: Press::Open(&new(patient)),
                        ..Button::default()
                    })
                }),
            })
        };
    }
    let (active, others): (Vec<_>, Vec<_>) = known.iter().partition(|problem| is_active(problem));
    html! {
        (add(record, say!(t, "chart.problems.add"), &new(patient)))
        (Card {
            title: say!(t, "chart.summary.activeProblems"),
            body: html! {
                @if active.is_empty() {
                    p class="or-body" { (say!(t, "chart.summary.noActiveProblems")) }
                } @else {
                    (table(t, "problems", say!(t, "chart.problems.caption"), &active, record.is_open()))
                }
            },
            ..Card::default()
        })
        @if !others.is_empty() {
            (Card {
                title: say!(t, "chart.problems.others.title"),
                body: table(t, "problems-others", say!(t, "chart.problems.others.caption"), &others, record.is_open()),
                ..Card::default()
            })
        }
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
    /// The match of the code list that somebody took.
    pick: String,
    step: Step,
    /// When the row that is on the page was changed last.
    seen: Option<Instant>,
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
            abatement_date: abatement,
            severity_code: None,
            body_site_code: None,
            note: typed(&self.note),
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
        read.seen(self.seen, known.updated_at);
        let abatement = read.day(name!(self.abatement_date), &self.abatement_date);
        read.in_order(name!(self.abatement_date), known.onset_date, abatement);
        let certainty = self.verification_status;
        let change = ProblemChange {
            category: self.category.filter(|new| *new != known.category),
            display: read.new_text(name!(self.display), &self.display, Some(&known.display)),
            clinical_status: self
                .clinical_status
                .filter(|new| *new != known.clinical_status),
            verification_status: certainty.filter(|new| *new != known.verification_status),
            abatement_date: read.new_value(
                name!(self.abatement_date),
                abatement,
                known.abatement_date,
            ),
            severity_code: None,
            body_site_code: None,
            note: read.new_text(name!(self.note), &self.note, known.note.as_deref()),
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
                .patch::<ProblemAnswer>(&path::problem(id), &new)
                .await
        }
        Err(mistakes) => Err(mistakes),
    };
    let said = |saved: ProblemAnswer| {
        let status = t.text(words::problem_status(saved.clinical_status));
        Message::done(
            say!(t, "chart.form.changed"),
            say!(
                t,
                "chart.form.changedTo",
                name = saved.display,
                status = status
            ),
        )
    };
    ended(
        &change,
        FORM,
        answer,
        &at(patient, Tab::Problems),
        said,
        |form| Ok(page(&change, &record, form, &known)),
    )
}

async fn known(visit: &Visit, record: &Record, id: Uuid) -> Answer<ProblemAnswer> {
    sheet::row(
        visit,
        &path::problem(id),
        record,
        |known: &ProblemAnswer| known.patient_id,
    )
    .await
}

fn new_page(visit: &Visit, record: &Record, form: &Form<'_, Draft>, lookup: Lookup) -> Answer {
    let t = visit.t;
    let patient = record.patient.id;
    let back = at(patient, Tab::Problems);
    let title = say!(t, "chart.problems.add");
    let display = field!(form.display);
    let name = display.input(say!(t, "chart.problems.column.problem"));
    let name = codes::field(visit, form, name, lookup)?;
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
                    (states(t, form, false))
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

fn page(visit: &Visit, record: &Record, form: &Form<'_, Draft>, known: &ProblemAnswer) -> Page {
    let t = visit.t;
    let patient = record.patient.id;
    let back = at(patient, Tab::Problems);
    let now = say!(t, "chart.form.now");
    let code = say!(
        t,
        "chart.problems.field.nameHint",
        code = known.code.as_str()
    );
    let body = html! {
        (Card {
            body: html! {
                (sheet::seen(known.updated_at))
                div class="or-chart-form" {
                    (Input {
                        required: true,
                        hint: &code,
                        ..field!(form.display).input(say!(t, "chart.problems.column.problem"))
                    })
                    (states(t, form, true))
                    (ending(t, form))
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

/// Of what kind it is, how it is going, and how sure they are. What was written down by mistake is on the chart already.
fn states(t: Language, form: &Form<'_, Draft>, is_known: bool) -> Html {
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
    let certainties = [Confirmed, Provisional, Unconfirmed, Differential, Refuted];
    let certainties = certainties
        .into_iter()
        .chain(is_known.then_some(EnteredInError));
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
