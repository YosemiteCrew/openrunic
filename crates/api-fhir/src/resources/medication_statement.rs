//! What a patient says they take.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::clinical::MedicationStatement};
use openrunic_fhir::medication_statement;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for MedicationStatement {
    const KIND: &str = "MedicationStatement";
    const PROFILE: Option<&str> = None;
    const NEEDS: Permission = Permission::EncounterRead;
    const PARAMETERS: &[Parameter] = &[Parameter::patient()];
    const ORDER: &[Order] = &[Order::Falling("reportedAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(medication_statement(self))
    }
}
