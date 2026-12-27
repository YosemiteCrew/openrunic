//! The people around a patient.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::registration::RelatedPerson};
use openrunic_fhir::related_person;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for RelatedPerson {
    const KIND: &'static str = "RelatedPerson";
    const PROFILE: Option<&'static str> = Some("us-core-relatedperson");
    /// Whoever may open a chart has to see whom to call in an emergency.
    const NEEDS: Permission = Permission::PatientRead;
    const PARAMETERS: &'static [Parameter] = &[Parameter::patient()];
    const ORDER: &'static [Order] = &[Order::Rising("familyName")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(related_person(self))
    }
}
