//! The prescribing network: what it is told about a prescription, and what its answers mean.
//!
//! Whoever reads the chart relies on it that a prescription which was sent is at the pharmacy. So what
//! the network did not say is never made up here, neither that it has a prescription nor that it has not.
//! Where nobody knows, whoever asked is told so, because the pharmacy does.

use openrunic_adapters::{
    AdapterError, Erx, Failure, Feature, Partner,
    erx::{
        CancelPrescription, GetTransmissionStatus, PrescriptionTransmissionStatus as Status,
        TransmitPrescription,
    },
};
use openrunic_api_core::Problem;
use openrunic_database::tables::clinical::MedicationRequest;
use openrunic_fhir::system;
use openrunic_schema::Instant;

/// The prescribing network of an installation.
///
/// Whoever starts the server puts it there with [`Server::with`](openrunic_api_core::Server::with). An
/// installation without one prints its prescriptions.
pub struct Network(Partner<dyn Erx>);

impl From<Partner<dyn Erx>> for Network {
    fn from(partner: Partner<dyn Erx>) -> Self {
        Self(partner)
    }
}

/// What the log says when the network was asked about one prescription and speaks of another. Nobody else
/// knows then what to call that one when they telephone the pharmacy.
pub(crate) fn another(reference: &str) -> String {
    format!("the network speaks of {reference}")
}

/// What the network says about a prescription.
pub(crate) struct Said {
    /// What it calls it. Whatever is asked about it later is asked by this name.
    pub reference: String,
    /// How far it has got.
    pub status: Status,
    /// Since when.
    pub at: Instant,
}

impl Network {
    /// Sends a prescription. Whoever asks for this has made sure that it was not sent before.
    pub(crate) async fn send(&self, prescription: &MedicationRequest) -> Result<Said, Problem> {
        let receipt = self.0.perform(self.complete(prescription)?).await;
        let receipt = receipt.map_err(not_sent)?;
        if receipt.status == Status::Rejected {
            // What the network calls it is not kept. With that, the next attempt would only ask about
            // this one again, after the prescriber has corrected what the network objected to.
            let detail = "The prescribing network rejected this prescription. It has not been sent, and \
                the record is unchanged.";
            return Err(Problem::upstream(
                detail,
                "the network rejected what it was sent",
            ));
        }
        Ok(Said {
            reference: receipt.transmission_ref,
            status: receipt.status,
            at: receipt.accepted_at,
        })
    }

    /// Asks what became of a prescription that was sent.
    pub(crate) async fn ask(&self, reference: &str) -> Result<Said, Problem> {
        let transmission_ref = reference.to_owned();
        let report = self
            .0
            .perform(GetTransmissionStatus { transmission_ref })
            .await;
        let report = report.map_err(|error| {
            let detail = "The prescribing network did not say what became of this prescription. It was \
                sent, and the record is unchanged; ask again later.";
            Problem::upstream(detail, error)
        })?;
        Ok(Said {
            reference: report.transmission_ref,
            status: report.status,
            at: report.updated_at,
        })
    }

    /// Takes back a prescription that was sent, where the network can do that. Where it cannot, somebody
    /// has to telephone the pharmacy.
    pub(crate) async fn recall(&self, reference: &str) -> Result<(), Problem> {
        if !self.0.descriptor().supports(Feature::Cancel) {
            return Ok(());
        }
        let recalled = self.0.perform(CancelPrescription {
            transmission_ref: reference.to_owned(),
            reason_code: "prescriber_request".to_owned(),
        });
        let not_confirmed = "The prescribing network did not confirm that it has cancelled this \
            prescription. The record is unchanged; try again, or telephone the pharmacy.";
        let recalled = recalled
            .await
            .map_err(|error| Problem::upstream(not_confirmed, error))?;
        if recalled.transmission_ref != reference {
            let cause = another(&recalled.transmission_ref);
            return Err(Problem::upstream(not_confirmed, cause));
        }
        // That it was asked to is not enough: until it has, the pharmacy hands the medicine out.
        if recalled.status != Status::Cancelled {
            return Err(Problem::conflict(
                "The prescribing network has asked the pharmacy to cancel this prescription and has not \
                 confirmed it. The record is unchanged; try again, or telephone the pharmacy.",
            ));
        }
        Ok(())
    }

    /// The prescription as the network wants it, if there is nothing missing.
    fn complete(&self, prescription: &MedicationRequest) -> Result<TransmitPrescription, Problem> {
        // That the network can carry a controlled substance and that the practice is enrolled to
        // prescribe one this way are two things. Which of them is missing decides whom to talk to.
        if prescription.controlled_schedule.is_some() {
            if !self.0.descriptor().supports(Feature::Epcs) {
                return Err(Problem::conflict(
                    "This prescribing network does not carry controlled substances, so this \
                     prescription cannot be sent electronically. Print it or telephone the pharmacy.",
                ));
            }
            if !self.0.is_enrolled_for_epcs() {
                return Err(Problem::conflict(
                    "This practice is not enrolled for electronic prescribing of controlled \
                     substances, so this prescription cannot be sent electronically. Print it or \
                     telephone the pharmacy.",
                ));
            }
        }
        // RxNorm names the medicine and NDC one package of it, so the first says better what was
        // prescribed.
        let rxnorm = prescription
            .rxnorm_code
            .clone()
            .map(|code| (code, system::RXNORM));
        let ndc = || {
            prescription
                .ndc_code
                .clone()
                .map(|code| (code, system::NDC))
        };
        let Some((drug_code, drug_code_system)) = rxnorm.or_else(ndc) else {
            return Err(Problem::conflict(
                "This prescription carries no coded drug, so it cannot be transmitted. Choose a \
                 medicine from the catalogue.",
            ));
        };
        let Some(pharmacy_ref) = prescription.pharmacy_ncpdp_id.clone() else {
            return Err(Problem::conflict(
                "This prescription names no pharmacy, so there is nowhere to transmit it to.",
            ));
        };
        Ok(TransmitPrescription {
            prescription_id: prescription.id.to_string(),
            patient_ref: prescription.patient_id.to_string(),
            prescriber_ref: prescription.prescriber_id.to_string(),
            pharmacy_ref,
            drug_code,
            drug_code_system: drug_code_system.to_owned(),
            display: prescription.display.clone(),
            sig_text: prescription.sig_text.clone(),
            quantity: prescription.quantity,
            quantity_unit: prescription.quantity_unit.clone(),
            refills: prescription.refills,
            days_supply: prescription.days_supply,
            dispense_as_written: prescription.dispense_as_written,
            controlled_schedule: prescription.controlled_schedule.clone(),
            written_at: prescription.written_at,
        })
    }
}

/// What it means for a prescription that sending it has failed.
fn not_sent(error: AdapterError) -> Problem {
    let detail = match error.failure {
        Failure::Unavailable { .. } => {
            "The prescribing network did not answer. The prescription has not been sent; try again."
        }
        Failure::Misconfigured { .. } | Failure::Unauthorized { .. } => {
            "The prescribing network is not configured for this deployment. The prescription has not been \
             sent."
        }
        Failure::Rejected { .. }
        | Failure::InvalidRequest { .. }
        | Failure::UnsupportedOperation { .. } => {
            "The prescribing network refused the prescription. It has not been sent."
        }
        // The network may have it all the same. Whoever is told to try again gives the patient the
        // medicine twice, and whoever cancels it here has nothing to take it back with.
        Failure::Timeout { .. } | Failure::MalformedResponse { .. } | Failure::Partial { .. } => {
            "The prescribing network did not say whether it has this prescription. Ask the pharmacy \
             before you send it again or cancel it."
        }
    };
    Problem::upstream(detail, error)
}
