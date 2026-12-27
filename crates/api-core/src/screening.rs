//! What a medicine is checked against before somebody orders it.
//!
//! Our own screen asks for this before a prescription, and by CDS Hooks the program of somebody else does.
//! Both have to look at the same part of the chart, and no group of routes depends on another, so it is
//! said here.
//!
//! That nothing was found says something about the patient as well. So whoever answers with it reads the
//! [`Patient`](openrunic_database::tables::registration::Patient) first, which refuses somebody who does not
//! look after them.

use openrunic_clinical_safety::{Criticality, ProposedMedication, RecordedAllergy};
use openrunic_database::{
    Filter, Order,
    tables::clinical::{
        AllergyCategory, AllergyClinicalStatus, AllergyCriticality, AllergyIntolerance,
        MedicationStatement, MedicationStatementStatus,
    },
};
use uuid::Uuid;

use crate::{Caller, Problem};

/// The allergies that can speak against a medicine, the latest first.
///
/// # Errors
///
/// When the caller does not look after this patient.
pub async fn medicine_allergies(
    caller: &mut Caller,
    patient: Uuid,
) -> Result<Vec<RecordedAllergy>, Problem> {
    // What was resolved or refuted is no reason to warn. Whoever is warned of it all the same learns not
    // to read the warnings.
    let active = Filter::default()
        .is("patientId", patient)
        .is("clinicalStatus", AllergyClinicalStatus::Active);
    let mut allergies: Vec<AllergyIntolerance> =
        caller.all(&active, &[Order::Falling("recordedAt")]).await?;
    // An allergy to latex or to nuts is real, and no reason to warn of an antibiotic. An antibody, an insulin or a vaccine
    // is a medicine that is recorded as a biologic.
    allergies.retain(|allergy| {
        matches!(
            allergy.category,
            AllergyCategory::Medication | AllergyCategory::Biologic
        )
    });
    let recorded = |allergy: AllergyIntolerance| RecordedAllergy {
        id: allergy.id.to_string(),
        substance_code: allergy.substance_code,
        substance_display: allergy.substance_display,
        criticality: match allergy.criticality {
            AllergyCriticality::Low => Criticality::Low,
            AllergyCriticality::High => Criticality::High,
            AllergyCriticality::UnableToAssess => Criticality::UnableToAssess,
        },
        reaction_text: allergy.reaction_text,
    };
    Ok(allergies.into_iter().map(recorded).collect())
}

/// The medicines that the patient takes now, the latest first, without the entry that the question is about. It would be a
/// duplicate of itself.
///
/// # Errors
///
/// When the caller does not look after this patient.
pub async fn current_medicines(
    caller: &mut Caller,
    patient: Uuid,
    but: Option<Uuid>,
) -> Result<Vec<ProposedMedication>, Problem> {
    let active = Filter::default()
        .is("patientId", patient)
        .is("status", MedicationStatementStatus::Active);
    let mut taken: Vec<MedicationStatement> =
        caller.all(&active, &[Order::Falling("reportedAt")]).await?;
    taken.retain(|taken| Some(taken.id) != but);
    let medicine = |taken: MedicationStatement| ProposedMedication {
        rxnorm_code: taken.rxnorm_code,
        display: taken.display,
    };
    Ok(taken.into_iter().map(medicine).collect())
}
