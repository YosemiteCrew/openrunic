//! The vaccines that were given, and those that were not.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::clinical::Immunization};
use openrunic_fhir::immunization;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for Immunization {
    const KIND: &str = "Immunization";
    const PROFILE: Option<&str> = Some("us-core-immunization");
    const NEEDS: Permission = Permission::EncounterRead;
    const PARAMETERS: &[Parameter] = &[
        Parameter::patient(),
        Parameter::date("date", "When the dose was administered.", "administeredAt"),
    ];
    const ORDER: &[Order] = &[Order::Falling("administeredAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(immunization(self))
    }
}
