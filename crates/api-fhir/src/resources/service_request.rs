//! What was ordered for a patient: tests, pictures, treatments and visits to somebody else.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::orders::ServiceRequest};
use openrunic_fhir::service_request;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for ServiceRequest {
    const KIND: &'static str = "ServiceRequest";
    const PROFILE: Option<&'static str> = Some("us-core-servicerequest");
    const NEEDS: Permission = Permission::OrderRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        Parameter::date("authored", "When the order was placed.", "requestedAt"),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("requestedAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(service_request(self))
    }
}
