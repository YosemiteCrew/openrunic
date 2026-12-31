//! A prescription network in memory.
//!
//! It has the one thing that makes prescribing hard to test with a real network: a transmission is
//! not over when the call returns. Whenever somebody asks about it, it gets one step further on the
//! way that a network takes. The queue of refills, the column with the status and the cancellation
//! that comes too late can all be tried like that, and nothing that is controlled leaves the
//! building.

use std::collections::HashMap;

use openrunic_schema::Instant;

use super::{Answers, Simulation, World, unknown_reference};
use crate::{
    Failure,
    erx::{
        CancelPrescription, CancelPrescriptionResult, CheckFormulary, Erx, FormularyAlternative,
        FormularyResult, FormularyStatus, GetTransmissionStatus,
        PrescriptionTransmissionStatus as Status, TransmissionEvent, TransmissionReceipt,
        TransmissionStatusReport, TransmitPrescription,
    },
};

/// Every prescription that was sent, by the reference of its transmission.
#[derive(Default)]
pub struct Transmissions(HashMap<String, TransmissionStatusReport>);

impl Transmissions {
    fn find(&mut self, reference: &str) -> Result<&mut TransmissionStatusReport, Failure> {
        self.0.get_mut(reference).ok_or_else(unknown_reference)
    }
}

impl TransmissionStatusReport {
    /// Takes the prescription to a status, and into the history when that is a new one.
    fn move_to(&mut self, status: Status, at: Instant) {
        if status != self.status {
            self.history.push(TransmissionEvent { status, at });
        }
        self.status = status;
        self.updated_at = at;
    }
}

impl Simulation for Transmissions {
    type Seam = dyn Erx;
}

impl Answers<TransmitPrescription> for Transmissions {
    fn items(&mut self, operation: &TransmitPrescription, _: &mut World) -> Vec<String> {
        vec![operation.prescription_id.clone()]
    }

    fn answer(
        &mut self,
        _: TransmitPrescription,
        world: &mut World,
    ) -> Result<TransmissionReceipt, Failure> {
        let transmission_ref = world.reference("rx");
        let (status, at) = (Status::Queued, world.now());
        let report = TransmissionStatusReport {
            transmission_ref: transmission_ref.clone(),
            status,
            updated_at: at,
            history: vec![TransmissionEvent { status, at }],
        };
        self.0.insert(transmission_ref.clone(), report);
        Ok(TransmissionReceipt {
            transmission_ref,
            status,
            accepted_at: at,
        })
    }
}

impl Answers<CheckFormulary> for Transmissions {
    fn items(&mut self, operation: &CheckFormulary, _: &mut World) -> Vec<String> {
        vec![operation.drug_code.clone()]
    }

    fn answer(
        &mut self,
        operation: CheckFormulary,
        world: &mut World,
    ) -> Result<FormularyResult, Failure> {
        let status = match world.number(3) {
            0 => FormularyStatus::OnFormulary,
            1 => FormularyStatus::OffFormulary,
            _ => FormularyStatus::Unknown,
        };
        let alternatives = world.number(3);
        let alternative = |number| FormularyAlternative {
            drug_code: format!("ALT-{number}"),
            drug_code_system: operation.drug_code_system.clone(),
            display: format!("Synthetic alternative {number}"),
            tier: Some(number),
        };
        Ok(FormularyResult {
            status,
            tier: Some(world.number(4) + 1),
            prior_auth_required: status == FormularyStatus::OffFormulary,
            copay_minor_units: Some(i64::from(world.number(40)) * 100),
            alternatives: (1..=alternatives).map(alternative).collect(),
        })
    }
}

impl Answers<GetTransmissionStatus> for Transmissions {
    fn items(&mut self, operation: &GetTransmissionStatus, _: &mut World) -> Vec<String> {
        vec![operation.transmission_ref.clone()]
    }

    fn answer(
        &mut self,
        operation: GetTransmissionStatus,
        world: &mut World,
    ) -> Result<TransmissionStatusReport, Failure> {
        let report = self.find(&operation.transmission_ref)?;
        let next = match report.status {
            Status::Queued => Status::Transmitted,
            Status::Transmitted => Status::Filled,
            Status::CancelRequested => Status::Cancelled,
            last => last,
        };
        report.move_to(next, world.now());
        Ok(report.clone())
    }
}

impl Answers<CancelPrescription> for Transmissions {
    fn items(&mut self, operation: &CancelPrescription, _: &mut World) -> Vec<String> {
        vec![operation.transmission_ref.clone()]
    }

    fn answer(
        &mut self,
        operation: CancelPrescription,
        world: &mut World,
    ) -> Result<CancelPrescriptionResult, Failure> {
        let report = self.find(&operation.transmission_ref)?;
        let status = match report.status {
            // It has been dispensed, so taking it back is a telephone call now. To accept this
            // would keep that from the prescriber.
            Status::Filled => return Err(Failure::rejected("already_dispensed")),
            Status::Queued | Status::Cancelled => Status::Cancelled,
            _ => Status::CancelRequested,
        };
        let requested_at = world.now();
        report.move_to(status, requested_at);
        Ok(CancelPrescriptionResult {
            transmission_ref: operation.transmission_ref,
            status,
            requested_at,
        })
    }
}
