//! The samples that were taken.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::orders::Specimen};
use openrunic_fhir::{specimen, system};
use serde_json::Value;

use crate::{
    parameter::{Parameter, System},
    resource::Resource,
};

impl Resource for Specimen {
    const KIND: &'static str = "Specimen";
    const PROFILE: Option<&'static str> = Some("us-core-specimen");
    const NEEDS: Permission = Permission::OrderRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        Parameter::token(
            "accession",
            "The lab's accession number.",
            &[("accessionNumber", System::Always(system::ACCESSION))],
        ),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("collectedAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(specimen(self))
    }
}
