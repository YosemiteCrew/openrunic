//! What was measured, asked or found.

use openrunic_api_core::Permission;
use openrunic_database::{
    Order,
    tables::clinical::{Observation, ObservationStatus},
};
use openrunic_fhir::observation;
use serde_json::Value;

use crate::{
    parameter::{Parameter, System},
    resource::Resource,
};

impl Resource for Observation {
    const KIND: &'static str = "Observation";
    const PROFILE: Option<&'static str> = Some("us-core-observation-lab");
    const NEEDS: Permission = Permission::EncounterRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        Parameter::token("code", "LOINC code.", &[("code", System::In("codeSystem"))]),
        Parameter::date("date", "Clinically effective instant.", "effectiveAt"),
        Parameter::status::<ObservationStatus>("Observation status."),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("effectiveAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(observation(self))
    }
}
