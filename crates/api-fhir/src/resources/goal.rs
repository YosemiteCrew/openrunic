//! What a patient wants to get to.

use openrunic_api_core::Permission;
use openrunic_database::{
    Order,
    tables::care::{Goal, GoalLifecycleStatus},
};
use openrunic_fhir::goal;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for Goal {
    const KIND: &'static str = "Goal";
    const PROFILE: Option<&'static str> = Some("us-core-goal");
    const NEEDS: Permission = Permission::EncounterRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        Parameter::date(
            "target-date",
            "When the goal is meant to be reached.",
            "dueDate",
        ),
        // FHIR has no `status` for a goal.
        Parameter::code::<GoalLifecycleStatus>(
            "lifecycle-status",
            "Where the goal is in its life.",
            "lifecycleStatus",
            "not a value from the resource status value set",
        ),
    ];
    /// Those without a day are first. At the end of the list nobody would ever give them one.
    const ORDER: &'static [Order] = &[Order::EmptyThenRising("dueDate")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(goal(self))
    }
}
