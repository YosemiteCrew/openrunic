//! What a patient cannot tolerate.

use maud::{Html, html};
use openrunic_api_clinical::allergies::{AllergyAnswer, AllergyChange, NewAllergy};
use openrunic_api_clinical::path;
use openrunic_app_core::{
    Answer, Change, Form, Id, Message, Mistakes, Reply, Visit, field, format, name,
};
use openrunic_database::tables::clinical::{
    AllergyCategory, AllergyClinicalStatus, AllergyCriticality, AllergyType, ReactionSeverity,
};
use openrunic_i18n::{Language, say};
use openrunic_schema::Instant;
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, Column, EmptyState, Icon, Input, InputKind,
    Press, Select, Table,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::chart::{Tab, add, at, change as link_to, changeable, of};
use crate::record::Record;
use crate::sheet::{self, Reader, buttons, choices, ended, typed};
use crate::words;

/// The id of the form, and the beginning of the ids in it.
const FORM: &str = "allergy";

pub(crate) fn new(patient: Uuid) -> String {
    format!("{}/allergies/new", of(patient))
}

fn one(patient: Uuid, allergy: Uuid) -> String {
    format!("{}/allergies/{allergy}", of(patient))
}

/// Those that still hold, the most dangerous first.
pub(crate) fn active(known: &[AllergyAnswer]) -> Vec<&AllergyAnswer> {
    let active = known
        .iter()
        .filter(|allergy| allergy.clinical_status == AllergyClinicalStatus::Active);
    let mut active: Vec<_> = active.collect();
    active.sort_by_key(|allergy| {
        let severity = match allergy.severity {
            Some(ReactionSeverity::Severe) => 0,
            // One that nobody has judged may be any of them, so it does not go to the end.
            None => 1,
            Some(ReactionSeverity::Moderate) => 2,
            Some(ReactionSeverity::Mild) => 3,
        };
        (allergy.criticality != AllergyCriticality::High, severity)
    });
    active
}

/// "Penicillin - Severe". It is red when the last reaction was severe or the next one could be.
pub(crate) fn badge(t: Language, allergy: &AllergyAnswer) -> Html {
    let severity = allergy
        .severity
        .map(|severity| t.text(words::severity(severity)));
    let severity = severity.unwrap_or(say!(t, "chart.allergySeverity.notRecorded"));
    let is_dangerous = allergy.severity == Some(ReactionSeverity::Severe)
        || allergy.criticality == AllergyCriticality::High;
    let tone = if is_dangerous {
        BadgeTone::Danger
    } else {
        BadgeTone::Neutral
    };
    html! {
        (Badge { label: &format!("{} - {severity}", allergy.substance_display), tone, ..Badge::default() })
    }
}

/// What happened, and how dangerous the next time could be when that is more than the last one says.
pub(crate) fn reaction(t: Language, allergy: &AllergyAnswer) -> String {
    let codes = || {
        let codes = allergy.reaction_codes.join(", ");
        (!codes.is_empty()).then(|| say!(t, "chart.allergies.reactionCode", code = codes))
    };
    let reaction = allergy
        .reaction_text
        .clone()
        .filter(|text| !text.trim().is_empty());
    let reaction = reaction.or_else(codes);
    let reaction =
        reaction.unwrap_or_else(|| say!(t, "chart.allergies.reactionNotRecorded").to_owned());
    match allergy.criticality {
        AllergyCriticality::High => {
            format!("{reaction}, {}", say!(t, "chart.criticality.inline.high"))
        }
        AllergyCriticality::Low | AllergyCriticality::UnableToAssess => reaction,
    }
}

pub(crate) fn panel(t: Language, record: &Record, known: &[AllergyAnswer]) -> Html {
    let patient = record.patient.id;
    if known.is_empty() {
        return html! {
            (EmptyState {
                icon: Some(Icon::ShieldAlert),
                title: say!(t, "chart.rail.allergies.notRecorded"),
                message: say!(t, "chart.rail.allergies.prompt"),
                action: record.is_open().then(|| html! {
                    (Button {
                        label: say!(t, "chart.allergies.add"),
                        icon: Some(Icon::Plus),
                        variant: ButtonVariant::Secondary,
                        press: Press::Open(&new(patient)),
                        ..Button::default()
                    })
                }),
            })
        };
    }
    let active = active(known);
    let over = known
        .iter()
        .filter(|allergy| allergy.clinical_status != AllergyClinicalStatus::Active);
    let over: Vec<_> = over.collect();
    html! {
        (add(record, say!(t, "chart.allergies.add"), &new(patient)))
        (Card {
            title: say!(t, "chart.allergies.title"),
            body: html! {
                @if active.is_empty() {
                    p class="or-body" { (say!(t, "chart.rail.allergies.noneActive")) }
                } @else {
                    (table(t, "allergies", say!(t, "chart.allergies.caption"), &active, record.is_open()))
                }
            },
            ..Card::default()
        })
        @if !over.is_empty() {
            (Card {
                title: say!(t, "chart.allergies.over.title"),
                body: table(t, "allergies-over", say!(t, "chart.allergies.over.caption"), &over, record.is_open()),
                ..Card::default()
            })
        }
    }
}

fn table(t: Language, id: &str, caption: &str, rows: &[&AllergyAnswer], can_change: bool) -> Html {
    let not_recorded = say!(t, "common.notRecorded");
    let columns = [
        Column {
            header: say!(t, "chart.allergies.column.substance"),
            cell: &|allergy: &&AllergyAnswer| {
                html! {
                    span class="or-chart-cell__text" { (allergy.substance_display) }
                    @if let Some(note) = &allergy.note { span class="or-caption or-chart-cell__sub" { (note) } }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.allergies.column.category"),
            cell: &|allergy| {
                html! {
                    (t.text(words::allergy_category(allergy.category)))
                    @if allergy.kind == AllergyType::Intolerance {
                        span class="or-caption or-chart-cell__sub" { (t.text(words::allergy_type(allergy.kind))) }
                    }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.allergies.column.reaction"),
            cell: &|allergy| {
                html! {
                    @let codes = allergy.reaction_codes.join(", ");
                    span class="or-chart-cell__text" { (allergy.reaction_text.as_deref().unwrap_or(not_recorded)) }
                    @if !codes.is_empty() { span class="or-mono or-chart-cell__sub" { (codes) } }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.allergies.column.severity"),
            cell: &|allergy| {
                html! {
                    @match allergy.severity {
                        Some(severity) => {
                            @let is_severe = severity == ReactionSeverity::Severe;
                            @let tone = if is_severe { BadgeTone::Danger } else { BadgeTone::Neutral };
                            (Badge { label: t.text(words::severity(severity)), tone, ..Badge::default() })
                        },
                        None => (not_recorded),
                    }
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.allergies.column.criticality"),
            cell: &|allergy| {
                html! {
                    @let is_high = allergy.criticality == AllergyCriticality::High;
                    @let tone = if is_high { BadgeTone::Danger } else { BadgeTone::Neutral };
                    (Badge { label: t.text(words::criticality(allergy.criticality)), tone, ..Badge::default() })
                }
            },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.allergies.column.status"),
            cell: &|allergy| html! { (t.text(words::allergy_status(allergy.clinical_status))) },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.allergies.field.onset"),
            cell: &|allergy| html! { (format::date(t, allergy.onset_date)) },
            ..Column::default()
        },
        Column {
            header: say!(t, "chart.allergies.column.recorded"),
            cell: &|allergy| html! { (format::date(t, allergy.recorded_at.day())) },
            ..Column::default()
        },
    ];
    let link = |allergy: &&AllergyAnswer| {
        link_to(
            t,
            &allergy.substance_display,
            &one(allergy.patient_id, allergy.id),
        )
    };
    let columns = changeable(t, columns, can_change.then_some(&link));
    html! {
        (Table {
            caption,
            id,
            rows,
            row_id: &|allergy| format!("allergy-{}", allergy.id),
            columns: &columns,
        })
    }
}

/// What somebody types into the form. The names are those of the API, so what it has against one of them stands at the
/// right field.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Draft {
    substance_display: String,
    r#type: Option<AllergyType>,
    category: Option<AllergyCategory>,
    reaction_text: String,
    severity: Option<ReactionSeverity>,
    criticality: Option<AllergyCriticality>,
    clinical_status: Option<AllergyClinicalStatus>,
    onset_date: String,
    note: String,
    /// When the row that is on the page was changed last.
    seen: Option<Instant>,
}

impl Draft {
    /// The kind of substance is not filled in. Whoever forgets it would record peanuts as a medicine.
    fn blank() -> Self {
        Self {
            r#type: Some(AllergyType::Allergy),
            criticality: Some(AllergyCriticality::UnableToAssess),
            ..Self::default()
        }
    }

    fn of(known: &AllergyAnswer) -> Self {
        Self {
            category: Some(known.category),
            reaction_text: known.reaction_text.clone().unwrap_or_default(),
            severity: known.severity,
            criticality: Some(known.criticality),
            clinical_status: Some(known.clinical_status),
            note: known.note.clone().unwrap_or_default(),
            ..Self::default()
        }
    }

    fn to_record(&self, visit: &Visit, record: &Record) -> Result<NewAllergy, Mistakes> {
        let t = visit.t;
        let mut read = Reader::new(visit, record);
        let substance = say!(t, "chart.allergies.mistake.substance");
        let substance = read.text(
            name!(self.substance_display),
            &self.substance_display,
            substance,
        );
        let known = read.known(&record.allergies, say!(t, "chart.subject.allergies"));
        let is_known = |known: &&AllergyAnswer| {
            known.substance_display.trim().to_lowercase() == substance.to_lowercase()
        };
        if active(known).iter().any(is_known) {
            let mistake = say!(t, "chart.allergies.mistake.known");
            read.mistakes.at(name!(self.substance_display), mistake);
        }
        if self.category.is_none() {
            let mistake = say!(t, "chart.allergies.mistake.category");
            read.mistakes.at(name!(self.category), mistake);
        }
        let new = NewAllergy {
            patient_id: record.patient.id,
            kind: self.r#type,
            category: self.category,
            criticality: self.criticality,
            clinical_status: Some(AllergyClinicalStatus::Active),
            substance_code: None,
            substance_code_system: None,
            substance_display: substance,
            reaction_codes: None,
            reaction_text: typed(&self.reaction_text),
            severity: self.severity,
            onset_date: read.day(name!(self.onset_date), &self.onset_date),
            note: typed(&self.note),
        };
        read.read(new)
    }

    fn to_change(
        &self,
        visit: &Visit,
        record: &Record,
        known: &AllergyAnswer,
    ) -> Result<AllergyChange, Mistakes> {
        let mut read = Reader::new(visit, record);
        read.seen(self.seen, known.updated_at);
        let reaction = known.reaction_text.as_deref();
        let change = AllergyChange {
            clinical_status: self
                .clinical_status
                .filter(|new| *new != known.clinical_status),
            criticality: self.criticality.filter(|new| *new != known.criticality),
            category: self.category.filter(|new| *new != known.category),
            severity: read.new_value(name!(self.severity), self.severity, known.severity),
            reaction_codes: None,
            reaction_text: read.new_text(name!(self.reaction_text), &self.reaction_text, reaction),
            note: read.new_text(name!(self.note), &self.note, known.note.as_deref()),
        };
        read.change(change)
    }
}

pub(crate) async fn blank(visit: Visit, Id(patient): Id) -> Answer {
    let record = Record::read(&visit, patient).await?.writable(visit.t)?;
    let draft = Draft::blank();
    page(&visit, &record, &Form::new(&draft).named(FORM), None)
}

pub(crate) async fn record(Id(patient): Id, change: Change<Draft>) -> Answer<Reply> {
    let t = change.t;
    let record = Record::read(&change, patient).await?.writable(t)?;
    let answer = match change.values.to_record(&change, &record) {
        Ok(new) => change.post::<AllergyAnswer>(path::ALLERGIES, &new).await,
        Err(mistakes) => Err(mistakes),
    };
    let said = |saved: AllergyAnswer| {
        Message::done(say!(t, "chart.allergies.recorded"), saved.substance_display)
    };
    ended(
        &change,
        FORM,
        answer,
        &at(patient, Tab::Allergies),
        said,
        |form| page(&change, &record, form, None),
    )
}

pub(crate) async fn show(visit: Visit, Id((patient, id)): Id<(Uuid, Uuid)>) -> Answer {
    let record = Record::read(&visit, patient).await?.writable(visit.t)?;
    let known = known(&visit, &record, id).await?;
    let draft = Draft::of(&known);
    page(
        &visit,
        &record,
        &Form::new(&draft).named(FORM),
        Some(&known),
    )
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
                .patch::<AllergyAnswer>(&path::allergy(id), &new)
                .await
        }
        Err(mistakes) => Err(mistakes),
    };
    let said = |saved: AllergyAnswer| {
        let status = t.text(words::allergy_status(saved.clinical_status));
        Message::done(
            say!(t, "chart.form.changed"),
            say!(
                t,
                "chart.form.changedTo",
                name = saved.substance_display.as_str(),
                status = status
            ),
        )
    };
    ended(
        &change,
        FORM,
        answer,
        &at(patient, Tab::Allergies),
        said,
        |form| page(&change, &record, form, Some(&known)),
    )
}

async fn known(visit: &Visit, record: &Record, id: Uuid) -> Answer<AllergyAnswer> {
    sheet::row(
        visit,
        &path::allergy(id),
        record,
        |known: &AllergyAnswer| known.patient_id,
    )
    .await
}

fn page(
    visit: &Visit,
    record: &Record,
    form: &Form<'_, Draft>,
    known: Option<&AllergyAnswer>,
) -> Answer {
    let t = visit.t;
    let patient = record.patient.id;
    let back = at(patient, Tab::Allergies);
    let not_recorded = say!(t, "common.notRecorded");
    let severities = [
        ReactionSeverity::Mild,
        ReactionSeverity::Moderate,
        ReactionSeverity::Severe,
    ];
    let is_open = known.is_none_or(|known| known.severity.is_none());
    let risks = [
        AllergyCriticality::UnableToAssess,
        AllergyCriticality::Low,
        AllergyCriticality::High,
    ];
    let states = [
        AllergyClinicalStatus::Active,
        AllergyClinicalStatus::Inactive,
        AllergyClinicalStatus::Resolved,
    ];
    let categories = [
        AllergyCategory::Medication,
        AllergyCategory::Food,
        AllergyCategory::Environment,
        AllergyCategory::Biologic,
    ];
    let choose = known.is_none().then_some(say!(t, "chart.form.choose"));
    let fields = html! {
        @if known.is_none() {
            (Input {
                required: true,
                autofocus: true,
                ..field!(form.substance_display).input(say!(t, "chart.allergies.column.substance"))
            })
            (field!(form.r#type).select(
                say!(t, "chart.allergies.field.type"),
                choices(t, None, [AllergyType::Allergy, AllergyType::Intolerance], words::allergy_type),
            ))
        } @else {
            (field!(form.clinical_status).select(
                say!(t, "chart.allergies.column.status"),
                choices(t, None, states, words::allergy_status),
            ))
        }
        @let category = field!(form.category);
        @let kinds = choices(t, choose, categories, words::allergy_category);
        (Select { required: true, ..category.select(say!(t, "chart.allergies.column.category"), kinds) })
        (field!(form.reaction_text).input(say!(t, "chart.allergies.column.reaction")))
        (field!(form.severity).select(
            say!(t, "chart.allergies.field.severity"),
            choices(t, is_open.then_some(not_recorded), severities, words::severity),
        ))
        (field!(form.criticality).select(
            say!(t, "chart.allergies.field.criticality"),
            choices(t, None, risks, words::criticality),
        ))
        @if known.is_none() {
            (Input {
                kind: InputKind::Date,
                ..field!(form.onset_date).input(say!(t, "chart.allergies.field.onset"))
            })
        }
        (field!(form.note).textarea(say!(t, "chart.form.note")))
    };
    let (title, action, label) = match known {
        None => (
            say!(t, "chart.allergies.add").to_owned(),
            new(patient),
            say!(t, "chart.form.record"),
        ),
        Some(known) => (
            say!(
                t,
                "chart.action.changeOf",
                name = known.substance_display.as_str()
            ),
            one(patient, known.id),
            say!(t, "chart.form.save"),
        ),
    };
    let now = known.map(|known| {
        let caption = say!(t, "chart.form.now");
        html! { (Card { body: table(t, "now", caption, &[known], false), ..Card::default() }) }
    });
    let body = html! {
        (Card {
            body: html! {
                @if let Some(known) = known { (sheet::seen(known.updated_at)) }
                div class="or-chart-form" { (fields) }
                (buttons(t, &back, label, Press::Submit))
            },
            ..Card::default()
        })
    };
    Ok(sheet::page(
        visit,
        record,
        &back,
        &title,
        html! {
            (now.unwrap_or_default())
            (sheet::form(t, form, &action, body))
        },
    ))
}
