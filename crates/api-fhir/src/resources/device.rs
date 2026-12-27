//! What a patient has in or on them.

use openrunic_api_core::Permission;
use openrunic_database::{
    Order,
    tables::care::{Device, DeviceStatus},
};
use openrunic_fhir::device;
use serde_json::Value;

use crate::{
    parameter::{Parameter, System},
    resource::Resource,
};

impl Resource for Device {
    const KIND: &'static str = "Device";
    const PROFILE: Option<&'static str> = Some("us-core-implantable-device");
    const NEEDS: Permission = Permission::EncounterRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        // Whoever recalls a device names this number, and the practice has to know who has one. It is
        // never looked for in what was scanned: the lot and the serial number are in there too, and
        // people who have something else would be called in.
        Parameter::token(
            "identifier",
            "The UDI device identifier, as a recall names it.",
            &[
                ("deviceIdentifier", System::Always("")),
                ("deviceIdentifier", System::Always(GS1)),
                ("deviceIdentifier", System::Always(HIBCC)),
                ("deviceIdentifier", System::Always(ICCBBA)),
                ("deviceIdentifier", System::Always(ICCBBA_BLOOD)),
            ],
        ),
        Parameter::status::<DeviceStatus>("Whether the record is in force."),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("createdAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(device(self))
    }
}

// Who gives out these numbers, by the names that FHIR has for them. The practice has not written down
// whose number it is, so one that is equal is taken for the same. A recall that says whose it is must not
// hear that nobody has the device.
const GS1: &str = "http://hl7.org/fhir/NamingSystem/gs1-di";
const HIBCC: &str = "http://hl7.org/fhir/NamingSystem/hibcc-dI";
const ICCBBA: &str = "http://hl7.org/fhir/NamingSystem/iccbba-other-di";
const ICCBBA_BLOOD: &str = "http://hl7.org/fhir/NamingSystem/iccbba-blood-di";
