//! What a patient cannot take, eat or be near.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::clinical::AllergyIntolerance};
use openrunic_fhir::allergy_intolerance;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for AllergyIntolerance {
    const KIND: &'static str = "AllergyIntolerance";
    const PROFILE: Option<&'static str> = Some("us-core-allergyintolerance");
    const NEEDS: Permission = Permission::EncounterRead;
    const PARAMETERS: &'static [Parameter] = &[Parameter::patient()];
    const ORDER: &'static [Order] = &[Order::Falling("recordedAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(allergy_intolerance(self))
    }
}
