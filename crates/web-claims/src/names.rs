//! The names that belong to the identifiers on a charge, a claim or a remittance.

use openrunic_api_claims::path::PAYERS;
use openrunic_api_claims::payers::PayerAnswer;
use openrunic_api_patients::path::PATIENTS;
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_app_core::Visit;
use openrunic_i18n::{Language, say};
use uuid::Uuid;

/// The patients and the payers that a page names.
#[derive(Default)]
pub(crate) struct Names {
    patients: Vec<PatientAnswer>,
    payers: Vec<PayerAnswer>,
}

impl Names {
    /// Asks for these. Whoever is out of reach, or did not come, is missing, and the page says so in their place.
    pub(crate) async fn of(
        visit: &Visit,
        patients: impl IntoIterator<Item = Uuid>,
        payers: impl IntoIterator<Item = Uuid>,
    ) -> Self {
        Self {
            patients: visit.named(PATIENTS, patients).await,
            payers: visit.named(PAYERS, payers).await,
        }
    }

    pub(crate) fn patient(&self, id: Uuid) -> Option<&PatientAnswer> {
        self.patients.iter().find(|patient| patient.id == id)
    }

    /// What a payer is called.
    pub(crate) fn payer(&self, t: Language, id: Uuid) -> &str {
        self.known(id)
            .map_or(say!(t, "common.notRecorded"), |payer| &payer.name)
    }

    /// The number that a payer has in the messages about claims.
    pub(crate) fn x12(&self, id: Uuid) -> Option<&str> {
        self.known(id)?.x12_payer_id.as_deref()
    }

    fn known(&self, id: Uuid) -> Option<&PayerAnswer> {
        self.payers.iter().find(|payer| payer.id == id)
    }
}
