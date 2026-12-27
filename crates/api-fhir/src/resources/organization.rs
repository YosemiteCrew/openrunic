//! The practice itself, for the resources that name it.
//!
//! A search finds one at most: the practice of whoever asks. Its address and its number with the insurers
//! stand with its sites, see [`Location`](super::location).

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::practice::Organisation};
use openrunic_fhir::organization;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for Organisation {
    const KIND: &str = "Organization";
    const PROFILE: Option<&str> = Some("us-core-organization");
    const NEEDS: Permission = Permission::FacilityRead;
    const PARAMETERS: &[Parameter] =
        &[Parameter::contains("name", "Organisation name.", &["name"])];
    const ORDER: &[Order] = &[Order::Rising("name")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(organization(self))
    }
}
