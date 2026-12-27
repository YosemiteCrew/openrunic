//! The people who work at the practice.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::practice::User};
use openrunic_fhir::{practitioner, system};
use serde_json::Value;

use crate::{
    parameter::{Parameter, System},
    resource::Resource,
};

impl Resource for User {
    const KIND: &'static str = "Practitioner";
    const PROFILE: Option<&'static str> = Some("us-core-practitioner");
    const NEEDS: Permission = Permission::UserRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::token(
            "identifier",
            "NPI, DEA or any other practitioner identifier.",
            &[
                ("npi", System::Always(system::NPI)),
                ("dea", System::Always(system::DEA)),
            ],
        ),
        Parameter::contains(
            "name",
            "Any part of the practitioner name.",
            &["givenName", "familyName", "email"],
        ),
    ];
    const ORDER: &'static [Order] = &[Order::Rising("familyName")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(practitioner(self))
    }
}
