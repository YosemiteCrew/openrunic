//! The seam a licensed safety service plugs into.
//!
//! Allergy screening works with no licence because it only compares the patient's own record against
//! the order. Everything else a prescriber expects - drug-drug interactions, dose range by weight
//! and renal function, pregnancy category - needs licensed clinical content that cannot ship in this
//! repository.
//!
//! Pretending otherwise would be the dangerous option. A prescriber who sees a safety panel
//! reasonably assumes it covers what safety panels usually cover, so a system that screens allergies
//! and silently skips interactions is more misleading than one that screens nothing. This trait
//! exists so the gap is a named, fillable hole rather than an unstated absence.

use std::{future::Future, pin::Pin};

use serde::Serialize;

use crate::screen::{
    Criticality, ProposedMedication, RecordedAllergy, SafetyFinding, ScreenResult,
    screen_against_allergies, screen_for_duplicates,
};

/// Something a screening implementation can check. Surfaced to the prescriber.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SafetyCapability {
    /// The order against the patient's recorded allergies.
    Allergy,
    /// The order against the other medicines the patient takes, for interactions.
    DrugDrug,
    /// The order against the other medicines the patient takes, for the same medicine twice.
    DuplicateTherapy,
    /// The dose against the patient's weight and renal function.
    DoseRange,
    /// The order against a pregnancy.
    Pregnancy,
}

impl SafetyCapability {
    /// Everything a prescriber expects a safety panel to cover.
    pub const ALL: [Self; 5] = [
        Self::Allergy,
        Self::DrugDrug,
        Self::DuplicateTherapy,
        Self::DoseRange,
        Self::Pregnancy,
    ];

    /// The name shown to the prescriber, which is also the one on the wire.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Allergy => "allergy",
            Self::DrugDrug => "drug-drug",
            Self::DuplicateTherapy => "duplicate-therapy",
            Self::DoseRange => "dose-range",
            Self::Pregnancy => "pregnancy",
        }
    }
}

/// One order, and what it is to be screened against.
#[derive(Debug, Clone, Copy)]
pub struct ScreenRequest<'a> {
    /// The order.
    pub medication: &'a ProposedMedication,
    /// Active medication allergies only; the caller filters in the query.
    pub allergies: &'a [RecordedAllergy],
    /// Everything the patient is already on, for implementations that use it.
    pub current_medications: &'a [ProposedMedication],
}

/// The answer to a [`ScreenRequest`], which a licensed service may need the network for.
pub type Screening<'a> = Pin<Box<dyn Future<Output = ScreenResult> + Send + 'a>>;

/// A screening implementation.
pub trait MedicationSafetyPort: Send + Sync {
    /// What this implementation checks.
    ///
    /// A caller renders this beside the result, so an empty finding list reads as "nothing found in
    /// these checks" rather than as "nothing to find".
    fn capabilities(&self) -> &[SafetyCapability];

    /// Screens one order.
    fn screen<'a>(&'a self, request: ScreenRequest<'a>) -> Screening<'a>;

    /// Everything this implementation does not check, for the panel to say so plainly.
    fn missing_capabilities(&self) -> Vec<SafetyCapability> {
        SafetyCapability::ALL
            .into_iter()
            .filter(|capability| !self.capabilities().contains(capability))
            .collect()
    }
}

/// The implementation that needs no licence and no network.
///
/// Declares allergy and duplicate therapy: both are answerable from the practice's own records. It
/// still cannot see a pharmacological interaction between two different medicines, which is what the
/// remaining capabilities name, and it does not claim to.
#[derive(Debug, Clone, Copy, Default)]
pub struct BuiltInSafety;

impl MedicationSafetyPort for BuiltInSafety {
    fn capabilities(&self) -> &[SafetyCapability] {
        &[
            SafetyCapability::Allergy,
            SafetyCapability::DuplicateTherapy,
        ]
    }

    fn screen<'a>(&'a self, request: ScreenRequest<'a>) -> Screening<'a> {
        Box::pin(async move {
            let mut result = screen_against_allergies(request.medication, request.allergies);
            // Duplicates are reported as findings of the same shape, so a caller renders one list. A
            // prescriber does not care which check noticed.
            result.findings.extend(
                screen_for_duplicates(request.medication, request.current_medications)
                    .into_iter()
                    .map(|duplicate| SafetyFinding {
                        allergy_id: String::new(),
                        kind: duplicate.kind,
                        criticality: Criticality::UnableToAssess,
                        action: duplicate.action,
                        message: duplicate.message,
                    }),
            );
            result
        })
    }
}
