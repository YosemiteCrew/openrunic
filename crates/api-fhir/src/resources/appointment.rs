//! Who is expected when, and by whom.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::scheduling::Appointment};
use openrunic_fhir::appointment;
use serde_json::Value;

use crate::{parameter::Parameter, resource::Resource};

impl Resource for Appointment {
    const KIND: &'static str = "Appointment";
    const PROFILE: Option<&'static str> = None;
    const NEEDS: Permission = Permission::AppointmentRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::id(),
        Parameter::patient(),
        Parameter::date("date", "Appointment start.", "start"),
        Parameter::reference(
            "practitioner",
            "The provider the slot belongs to.",
            "providerId",
            "Practitioner",
        ),
        Parameter::reference(
            "location",
            "The facility the appointment is at.",
            "facilityId",
            "Location",
        ),
    ];
    const ORDER: &'static [Order] = &[Order::Rising("start")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(appointment(self))
    }
}
