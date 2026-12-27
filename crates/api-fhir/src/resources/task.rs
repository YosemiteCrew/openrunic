//! What is still to be done.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::inbox::Task};
use openrunic_fhir::task;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for Task {
    const KIND: &str = "Task";
    const PROFILE: Option<&str> = None;
    const NEEDS: Permission = Permission::TaskRead;
    const PARAMETERS: &[Parameter] = &[Parameter::patient()];
    const ORDER: &[Order] = &[Order::Rising("dueAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(task(self))
    }
}
