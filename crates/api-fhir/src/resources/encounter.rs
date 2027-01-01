//! The visits of the patients.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::clinical::Encounter};
use openrunic_fhir::encounter;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for Encounter {
    const KIND: &str = "Encounter";
    const PROFILE: Option<&str> = Some("us-core-encounter");
    const NEEDS: Permission = Permission::EncounterRead;
    const ORDER: &[Order] = &[Order::Falling("startedAt")];
    /// The day of a visit is the one it began on. Many are never closed, and one without an end would be
    /// found on every day since.
    const PARAMETERS: &[Parameter] = &[
        Parameter::patient(),
        Parameter::date("date", "When the encounter began.", "startedAt"),
    ];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(encounter(self))
    }
}
