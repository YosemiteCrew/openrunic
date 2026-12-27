//! What was done to a patient, whether it was billed or not.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::clinical::Procedure};
use openrunic_fhir::procedure;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for Procedure {
    const KIND: &'static str = "Procedure";
    const PROFILE: Option<&'static str> = Some("us-core-procedure");
    const NEEDS: Permission = Permission::EncounterRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        Parameter::date(
            "date",
            "When the procedure was performed.",
            "performedStart",
        ),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("performedStart")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(procedure(self))
    }
}
