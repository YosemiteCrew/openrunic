//! Who pays for a patient.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::registration::Coverage};
use openrunic_fhir::coverage;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for Coverage {
    const KIND: &str = "Coverage";
    const PROFILE: Option<&str> = Some("us-core-coverage");
    const NEEDS: Permission = Permission::CoverageRead;
    const PARAMETERS: &[Parameter] = &[Parameter::patient()];
    // The one that pays first comes first.
    const ORDER: &[Order] = &[Order::Rising("rank")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(coverage(self))
    }
}
