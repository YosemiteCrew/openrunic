//! What is still to be done.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::inbox::Task};
use openrunic_fhir::task;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for Task {
    const KIND: &'static str = "Task";
    const PROFILE: Option<&'static str> = None;
    const NEEDS: Permission = Permission::TaskRead;
    const PARAMETERS: &'static [Parameter] = &[Parameter::patient()];
    const ORDER: &'static [Order] = &[Order::Rising("dueAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(task(self))
    }
}
