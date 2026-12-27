//! The problems and diagnoses of the patients.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::clinical::Condition};
use openrunic_fhir::{condition, system};
use serde_json::Value;

use crate::{
    parameter::{Parameter, System},
    resource::Resource,
};

impl Resource for Condition {
    const KIND: &'static str = "Condition";
    const PROFILE: Option<&'static str> = Some("us-core-condition-problems-health-concerns");
    const NEEDS: Permission = Permission::EncounterRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        Parameter::token(
            "code",
            "ICD-10-CM or SNOMED CT code.",
            &[
                ("code", System::In("codeSystem")),
                ("snomedCode", System::Always(system::SNOMED)),
            ],
        ),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("recordedAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(condition(self))
    }
}
