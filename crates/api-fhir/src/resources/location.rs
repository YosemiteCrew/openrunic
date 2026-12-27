//! The sites of the practice.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::practice::Facility};
use openrunic_fhir::location;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for Facility {
    const KIND: &str = "Location";
    const PROFILE: Option<&str> = Some("us-core-location");
    const NEEDS: Permission = Permission::FacilityRead;
    const PARAMETERS: &[Parameter] = &[Parameter::contains(
        "name",
        "Facility name.",
        &["name", "code"],
    )];
    const ORDER: &[Order] = &[Order::Rising("name")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(location(self))
    }
}
