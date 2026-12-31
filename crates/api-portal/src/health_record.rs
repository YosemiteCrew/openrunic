//! What is in a patient's chart, as far as they are shown it here.
//!
//! Nobody is beside a patient who reads this. So it holds facts and no judgement: no criticality, no
//! remark of a clinician, and no explanation that nobody has written.

use std::{borrow::Cow, cmp::Ordering};

use openrunic_api_core::{
    About, Caller, Json, Method, Permission, Problem, Route, needs, screening,
};
use openrunic_database::{
    Filter, Order,
    tables::{
        clinical::{
            AllergyClinicalStatus, AllergyIntolerance, Condition, ConditionClinicalStatus,
            ConditionVerificationStatus, Immunization, ImmunizationStatus, MedicationRequest,
            MedicationStatement, MedicationStatementStatus, Observation, ReactionSeverity,
        },
        orders::AbnormalFlag,
        registration::Document,
    },
};
use openrunic_schema::{Day, Instant};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{TAG, path, patient::signed_in};

/// The health record of a patient, each list with the latest first.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthRecordAnswer {
    /// Their problems.
    pub problems: Vec<ProblemAnswer>,
    /// Their medicines.
    pub medications: Vec<MedicationAnswer>,
    /// What they are allergic to.
    pub allergies: Vec<AllergyAnswer>,
    /// What they were vaccinated with.
    pub immunisations: Vec<ImmunisationAnswer>,
    /// Their documents.
    pub documents: Vec<DocumentAnswer>,
    /// What was measured.
    pub results: Vec<ResultAnswer>,
}

/// Something that is wrong with the patient, or was.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemAnswer {
    /// Which one.
    pub id: Uuid,
    /// What it means in everyday words. Nobody has written that for any yet.
    pub plain: Option<String>,
    /// What a clinician calls it.
    pub term: String,
    /// Its code.
    pub code: String,
    /// When it was written down.
    pub recorded_on: Instant,
    /// Whether they still have it.
    pub status: ProblemStatus,
    /// Whether it is certain that they have it, or had it. What is only suspected stands on the record as well.
    pub is_confirmed: bool,
}

/// Whether somebody still has a problem.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProblemStatus {
    /// They do.
    Active,
    /// It was over and has come back.
    Recurrence,
    /// It was getting better and is worse again.
    Relapse,
    /// They have no symptoms of it at the moment.
    Inactive,
    /// They have no symptoms, and it may come back.
    Remission,
    /// It is over.
    Resolved,
}

impl From<ConditionClinicalStatus> for ProblemStatus {
    fn from(status: ConditionClinicalStatus) -> Self {
        match status {
            ConditionClinicalStatus::Active => Self::Active,
            ConditionClinicalStatus::Recurrence => Self::Recurrence,
            ConditionClinicalStatus::Relapse => Self::Relapse,
            ConditionClinicalStatus::Inactive => Self::Inactive,
            ConditionClinicalStatus::Remission => Self::Remission,
            ConditionClinicalStatus::Resolved => Self::Resolved,
        }
    }
}

/// A medicine the patient takes or has taken.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicationAnswer {
    /// Which one.
    pub id: Uuid,
    /// What it is for in everyday words. Nobody has written that for any yet.
    pub plain: Option<String>,
    /// What it is called, with its strength as it is written there.
    pub name: String,
    /// How strong it is. The record does not have that as a number.
    pub strength: Option<f64>,
    /// What the strength is measured in.
    pub unit: Option<String>,
    /// How to take it. When it was prescribed again, it is what the latest prescription says.
    pub instruction: Option<String>,
    /// Who has prescribed it. The record does not say.
    pub prescribed_by: Option<String>,
    /// Since when, or when the practice was told of it. When it was prescribed again, it is when.
    pub started_on: Instant,
    /// Whether they are to take it now.
    pub status: MedicationStatus,
    /// The last day on which they are to take it, when one was set. Of a medicine that has ended before that day it is not
    /// said.
    pub ends_on: Option<Day>,
}

/// Whether somebody is to take a medicine now.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MedicationStatus {
    /// They are.
    Active,
    /// They have taken all of it, or the last day is over.
    Finished,
    /// Somebody has stopped it.
    Stopped,
    /// Not for the time being.
    OnHold,
    /// The record does not say. It has them stop, or it says that it is over, and the practice has prescribed it again since.
    Unknown,
}

/// Something the patient is allergic to.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllergyAnswer {
    /// Which one.
    pub id: Uuid,
    /// What it means in everyday words. Nobody has written that for any yet.
    pub plain: Option<String>,
    /// What they are allergic to.
    pub substance: String,
    /// Whether they still are. One that is over stays on the record.
    pub is_current: bool,
    /// What happens then.
    pub reaction: Option<String>,
    /// How bad it was.
    pub severity: Option<AllergySeverity>,
    /// When it was written down.
    pub recorded_on: Instant,
}

/// How bad a reaction was.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AllergySeverity {
    /// It was mild.
    Mild,
    /// It was in between.
    Moderate,
    /// It was severe.
    Severe,
}

impl From<ReactionSeverity> for AllergySeverity {
    fn from(severity: ReactionSeverity) -> Self {
        match severity {
            ReactionSeverity::Mild => Self::Mild,
            ReactionSeverity::Moderate => Self::Moderate,
            ReactionSeverity::Severe => Self::Severe,
        }
    }
}

/// A vaccine that was given.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImmunisationAnswer {
    /// Which one.
    pub id: Uuid,
    /// What it is for in everyday words. Nobody has written that for any yet.
    pub plain: Option<String>,
    /// The vaccine.
    pub vaccine: String,
    /// When it was given.
    pub given_on: Instant,
    /// How much. It is there together with its unit or not at all: a number without one says nothing.
    /// How it is written depends on the language of whoever reads it, so it is no text.
    pub dose_quantity: Option<f64>,
    /// What that is measured in.
    pub dose_unit: Option<String>,
}

/// A document in the chart.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentAnswer {
    /// Which one.
    pub id: Uuid,
    /// What it is about in everyday words. Nobody has written that for any yet.
    pub plain: Option<String>,
    /// What it is called.
    pub title: String,
    /// When it was filed.
    pub added_on: Instant,
    /// What kind of file it is, as it is stored. What a patient reads there is up to the app: this is a
    /// word for programs, and some of them are longer than a line.
    pub content_type: String,
    /// How large it is, in bytes.
    pub byte_size: i32,
}

/// Something that was measured.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultAnswer {
    /// Which one.
    pub id: Uuid,
    /// What it means in everyday words. Nobody has written that for any yet.
    pub plain: Option<String>,
    /// What was measured.
    pub name: String,
    /// What came out.
    pub value: f64,
    /// What was written beside that number, when it says something else: `<20` beside 20, where nobody could measure
    /// less. It can come from the code of the laboratory as well.
    pub written: Option<String>,
    /// What that is measured in.
    pub unit: String,
    /// What the laboratory expects, such as `12 to 16`, and empty when it did not say.
    pub reference_range: String,
    /// Where the value is in relation to that. It is no diagnosis.
    pub range: RangeState,
    /// When it was measured.
    pub taken_on: Instant,
}

/// Whether a value is what the laboratory expects.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RangeState {
    /// It is.
    InRange,
    /// It is not.
    OutOfRange,
    /// Nobody can tell. The laboratory has not said what it expects, or what is written beside the number leaves it open.
    Unknown,
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::GET,
        path::HEALTH_RECORD,
        needs(Permission::PatientRead, read)
            .and(Permission::EncounterRead)
            .and(Permission::DocumentRead)
            .and(Permission::ResultRead),
        About {
            operation: "readPortalHealthRecord",
            tag: TAG,
            summary: "Read the signed-in patient's portal-safe clinical record.",
            description: "",
            answers: &[(200, "The portal health record.")],
        },
    )
}

/// A row that is not true is not asked for: something entered in error, a diagnosis that was ruled out, a
/// medicine that nobody took, and a vaccine that was not given. There is no word here that says so, and a
/// patient would read it as something they have.
async fn read(caller: &mut Caller) -> Result<Json<HealthRecordAnswer>, Problem> {
    let patient = signed_in(caller).await?.id;
    let any = Filter::default;

    let untrue = [
        ConditionVerificationStatus::EnteredInError,
        ConditionVerificationStatus::Refuted,
    ];
    let real = any().is_none_of("verificationStatus", untrue);
    let problems: Vec<Condition> = caller.all(&real, &[Order::Falling("recordedAt")]).await?;

    let untrue = [
        MedicationStatementStatus::EnteredInError,
        MedicationStatementStatus::NotTaken,
        MedicationStatementStatus::Intended,
    ];
    let real = any().is_none_of("status", untrue);
    let medicines: Vec<MedicationStatement> =
        caller.all(&real, &[Order::Falling("reportedAt")]).await?;

    let latest = [Order::Falling("recordedAt")];
    let allergies: Vec<AllergyIntolerance> = caller.all(&any(), &latest).await?;

    let given = any().is("status", ImmunizationStatus::Completed);
    let latest = [Order::Falling("administeredAt")];
    let vaccines: Vec<Immunization> = caller.all(&given, &latest).await?;

    let latest = [Order::Falling("receivedAt")];
    let documents: Vec<Document> = caller.all(&any(), &latest).await?;

    let measured = any().is_set("valueNumber", true).is_set("unit", true);
    let results: Vec<Observation> = caller
        .all(&measured, &[Order::Falling("effectiveAt")])
        .await?;

    let now = caller.now();
    let mut prescribed = screening::beside_what_they_take(&mut caller.unseen(), patient).await?;
    let medicine = |row| {
        let again = prescribed
            .iter()
            .position(|one| screening::is_about(&row, one));
        medicine(row, again.map(|place| prescribed.remove(place)), now)
    };
    Ok(Json(HealthRecordAnswer {
        problems: problems.into_iter().map(ProblemAnswer::from).collect(),
        medications: medicines.into_iter().map(medicine).collect(),
        allergies: allergies.into_iter().map(AllergyAnswer::from).collect(),
        immunisations: vaccines.into_iter().map(ImmunisationAnswer::from).collect(),
        documents: documents.into_iter().map(DocumentAnswer::from).collect(),
        results: results.into_iter().filter_map(result).collect(),
    }))
}

impl From<Condition> for ProblemAnswer {
    fn from(row: Condition) -> Self {
        Self {
            id: row.id,
            plain: None,
            term: row.display,
            code: row.code,
            recorded_on: row.recorded_at,
            status: row.clinical_status.into(),
            is_confirmed: row.verification_status == ConditionVerificationStatus::Confirmed,
        }
    }
}

/// A medicine as the patient is shown it. Many a list says of a course that is over that they take it, because nobody has
/// written down that it was. And it can say so of one that the practice has prescribed `again` since: nobody knows then
/// whether the list is out of date or the prescription is over as well, so they are to ask.
fn medicine(
    row: MedicationStatement,
    again: Option<MedicationRequest>,
    now: Instant,
) -> MedicationAnswer {
    use MedicationStatementStatus::{
        Active, Completed, EnteredInError, Intended, NotTaken, OnHold, Stopped, Unknown,
    };
    let status = match row.status {
        Active | Unknown if row.effective_end.is_some_and(|last| last.is_over(now)) => {
            MedicationStatus::Finished
        }
        Active => MedicationStatus::Active,
        Completed => MedicationStatus::Finished,
        Stopped => MedicationStatus::Stopped,
        OnHold => MedicationStatus::OnHold,
        // Those that are not true are not asked for.
        Unknown | EnteredInError | Intended | NotTaken => MedicationStatus::Unknown,
    };
    let has_ended = matches!(
        status,
        MedicationStatus::Finished | MedicationStatus::Stopped
    );
    let listed = MedicationAnswer {
        id: row.id,
        plain: None,
        name: row.display,
        strength: None,
        unit: None,
        instruction: row.sig_text,
        prescribed_by: None,
        started_on: row.effective_start.map_or(row.reported_at, Day::begins),
        status,
        // It would read as if they were to take it until then.
        ends_on: row
            .effective_end
            .filter(|last| !has_ended || *last <= now.day()),
    };
    match again.filter(|_| status != MedicationStatus::Active) {
        Some(again) => MedicationAnswer {
            instruction: Some(again.sig_text),
            started_on: again.written_at,
            status: MedicationStatus::Unknown,
            ends_on: None,
            ..listed
        },
        None => listed,
    }
}

impl From<AllergyIntolerance> for AllergyAnswer {
    fn from(row: AllergyIntolerance) -> Self {
        Self {
            id: row.id,
            plain: None,
            substance: row.substance_display,
            is_current: row.clinical_status == AllergyClinicalStatus::Active,
            reaction: row.reaction_text,
            severity: row.severity.map(AllergySeverity::from),
            recorded_on: row.recorded_at,
        }
    }
}

impl From<Immunization> for ImmunisationAnswer {
    fn from(row: Immunization) -> Self {
        let dose = row.dose_quantity.zip(row.dose_unit);
        let (dose_quantity, dose_unit) = dose.unzip();
        Self {
            id: row.id,
            plain: None,
            vaccine: row.display,
            given_on: row.administered_at,
            dose_quantity,
            dose_unit,
        }
    }
}

impl From<Document> for DocumentAnswer {
    fn from(row: Document) -> Self {
        Self {
            id: row.id,
            plain: None,
            title: row.title,
            added_on: row.filed_at.unwrap_or(row.received_at),
            content_type: row.content_type,
            byte_size: row.byte_size,
        }
    }
}

/// A measurement with its unit. Without either there is nothing to show.
fn result(row: Observation) -> Option<ResultAnswer> {
    let measured = row.measured()?;
    let (value, unit) = (measured.number, measured.unit?.to_owned());
    let expected = (row.reference_low, row.reference_high);
    let written = measured.beside().map(Cow::into_owned);
    let place = measured.place(expected);
    Some(ResultAnswer {
        id: row.id,
        plain: None,
        name: row.display,
        value,
        written,
        unit,
        reference_range: match expected {
            (Some(low), Some(high)) => format!("{low} to {high}"),
            (Some(low), None) => format!("at least {low}"),
            (None, Some(high)) => format!("up to {high}"),
            (None, None) => String::new(),
        },
        range: range(
            row.interpretation_code
                .as_deref()
                .and_then(AbnormalFlag::by_code),
            place,
        ),
        taken_on: row.effective_at,
    })
}

/// What the laboratory said about a value counts, and where the value is beside what it expects only when it said nothing.
fn range(said: Option<AbnormalFlag>, place: Option<Ordering>) -> RangeState {
    use AbnormalFlag::{Abnormal, Critical, Normal};
    match (said, place) {
        (Some(Abnormal | Critical), _) => RangeState::OutOfRange,
        (Some(Normal), _) | (_, Some(Ordering::Equal)) => RangeState::InRange,
        (_, Some(Ordering::Less | Ordering::Greater)) => RangeState::OutOfRange,
        (_, None) => RangeState::Unknown,
    }
}
