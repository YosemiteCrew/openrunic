//! What was prescribed.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::clinical::MedicationRequest};
use openrunic_fhir::medication_request;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for MedicationRequest {
    const KIND: &'static str = "MedicationRequest";
    const PROFILE: Option<&'static str> = Some("us-core-medicationrequest");
    const NEEDS: Permission = Permission::EncounterRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        Parameter::reference(
            "encounter",
            "The visit it was written at.",
            "encounterId",
            "Encounter",
        ),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("writtenAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(medication_request(self))
    }
}
