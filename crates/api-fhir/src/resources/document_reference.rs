//! The papers in a chart.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::registration::Document};
use openrunic_fhir::{document_reference, system};
use serde_json::Value;

use crate::{
    parameter::{Parameter, System},
    resource::Resource,
};

impl Resource for Document {
    const KIND: &'static str = "DocumentReference";
    const PROFILE: Option<&'static str> = Some("us-core-documentreference");
    const NEEDS: Permission = Permission::DocumentRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        // The resource has it as its `type`, and says there which list it is from.
        Parameter::token(
            "category",
            "Document category.",
            &[("category", System::Always(system::LOINC))],
        ),
        Parameter::date("date", "When the document was received.", "receivedAt"),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("receivedAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(document_reference(self))
    }
}
