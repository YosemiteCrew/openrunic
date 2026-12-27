//! Whether something in the chart speaks against a medicine, which is asked before it is prescribed.

use openrunic_api_core::{
    About, Body, Caller, Json, Method, Permission, Problem, Route, needs,
    screening::{current_medicines, medicine_allergies},
};
use openrunic_clinical_safety::{
    BuiltInSafety, Criticality, MatchKind, MedicationSafetyPort, ProposedMedication, SafetyAction,
    SafetyCapability, SafetyFinding, ScreenRequest,
};
use openrunic_database::tables::{
    clinical::{AllergyCriticality, MedicationStatement},
    registration::Patient,
};
use openrunic_schema::Rules;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::path;

/// A medicine that somebody thinks of prescribing.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MedicationToScreen {
    /// Who it would be for.
    pub patient_id: Uuid,
    /// Its RxNorm code.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1, max = 32))]
    pub rxnorm_code: Option<String>,
    /// What it is called.
    #[schemars(length(min = 1, max = 300))]
    pub display: String,
    /// Which medication statement of the patient this is, when it is one of them already. It is not reported as a
    /// duplicate of itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub statement_id: Option<Uuid>,
}

impl Rules for MedicationToScreen {}

/// What was found, and what was looked for.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreeningAnswer {
    /// What speaks against it. An empty list means that nothing was found in `checked`, and nothing
    /// more.
    pub findings: Vec<Finding>,
    /// Whether the prescriber has to say that they mean it.
    pub requires_acknowledgement: bool,
    /// What was looked for.
    pub checked: Vec<String>,
    /// What was not, although one would expect it of a check like this.
    pub not_checked: Vec<String>,
}

/// Something that speaks against a medicine.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// The allergy in the chart. It is empty when it was a medicine they take already.
    pub allergy_id: String,
    /// What the two have in common.
    pub kind: FindingKind,
    /// How bad a reaction is expected to be.
    pub criticality: AllergyCriticality,
    /// What the prescriber has to do about it.
    pub action: FindingAction,
    /// What to show to the prescriber.
    pub message: String,
}

/// What a medicine and something in the chart have in common.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FindingKind {
    /// The code.
    Code,
    /// The name, or part of it.
    Name,
    /// The class of substances.
    CrossSensitivity,
}

/// What a prescriber has to do about a finding.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FindingAction {
    /// Read it.
    Inform,
    /// Say that they mean it.
    Acknowledge,
}

impl From<SafetyFinding> for Finding {
    fn from(found: SafetyFinding) -> Self {
        Self {
            allergy_id: found.allergy_id,
            kind: match found.kind {
                MatchKind::Code => FindingKind::Code,
                MatchKind::Name => FindingKind::Name,
                MatchKind::CrossSensitivity => FindingKind::CrossSensitivity,
            },
            criticality: match found.criticality {
                Criticality::Low => AllergyCriticality::Low,
                Criticality::High => AllergyCriticality::High,
                Criticality::UnableToAssess => AllergyCriticality::UnableToAssess,
            },
            action: match found.action {
                SafetyAction::Inform => FindingAction::Inform,
                SafetyAction::Acknowledge => FindingAction::Acknowledge,
            },
            message: found.message,
        }
    }
}

pub(crate) fn route() -> Route {
    Route::new(
        Method::POST,
        path::SCREEN,
        needs(Permission::EncounterWrite, screen),
        About {
            operation: "screenMedication",
            tag: "medications",
            summary: "Screen a proposed medication before prescribing it.",
            description: "Compares a proposed medication against the patient's `ACTIVE` medication \
                allergies and against the medicines on their `ACTIVE` medication list. Returns findings \
                rather than refusing: a prescriber may knowingly prescribe against a recorded allergy, \
                and refusing outright would be clinically wrong. `checked` and `notChecked` name the \
                screens this build performs and the ones it does not, so an empty finding list reads as \
                \"nothing found in these checks\" rather than as a clean bill.",
            answers: &[(
                200,
                "The findings, and what was and was not checked to produce them.",
            )],
        },
    )
    .says(400, "The request body is not valid.")
    .says(
        404,
        "No such patient, or medication statement, in this organisation.",
    )
}

async fn screen(
    caller: &mut Caller,
    Body(medicine): Body<MedicationToScreen>,
) -> Result<Json<ScreeningAnswer>, Problem> {
    // That nothing was found says something about the patient as well. So whoever asks has to look after
    // them, also when there is nothing in the chart to show.
    let patient = caller.read::<Patient>(medicine.patient_id).await?;
    if let Some(entry) = medicine.statement_id {
        let entry = caller.read::<MedicationStatement>(entry).await?;
        if entry.patient_id != patient.id {
            return Err(Problem::invalid(
                "statementId",
                "belongs to another patient",
            ));
        }
    }
    let allergies = medicine_allergies(caller, patient.id).await?;
    // The list is read here and not sent along. Otherwise the answer would say that this was checked,
    // whether or not there had been anything to check it against.
    let taken = current_medicines(caller, patient.id, medicine.statement_id).await?;

    let medicine = ProposedMedication {
        rxnorm_code: medicine.rxnorm_code,
        display: medicine.display,
    };
    let screened = BuiltInSafety.screen(ScreenRequest {
        medication: &medicine,
        allergies: &allergies,
        current_medications: &taken,
    });
    let screened = screened.await;
    let names =
        |checks: &[SafetyCapability]| checks.iter().map(|check| check.name().to_owned()).collect();
    Ok(Json(ScreeningAnswer {
        requires_acknowledgement: screened.requires_acknowledgement(),
        findings: screened.findings.into_iter().map(Finding::from).collect(),
        checked: names(BuiltInSafety.capabilities()),
        not_checked: names(&BuiltInSafety.missing_capabilities()),
    }))
}
