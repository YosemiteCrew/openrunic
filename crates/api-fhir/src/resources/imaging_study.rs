//! That there are pictures, and where a viewer finds them.

use openrunic_api_core::Permission;
use openrunic_database::{Order, tables::orders::ImagingStudy};
use openrunic_fhir::imaging_study;
use serde_json::Value;

use crate::{
    parameter::{Parameter, System},
    resource::Resource,
};

impl Resource for ImagingStudy {
    const KIND: &'static str = "ImagingStudy";
    const PROFILE: Option<&'static str> = None;
    const NEEDS: Permission = Permission::ResultRead;
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        Parameter::token(
            "accession",
            "The accession number the order, the modality worklist and the PACS all carry.",
            // Whoever made the pictures gave it out, and the resource cannot say who that was.
            &[("accessionNumber", System::Always(""))],
        ),
        Parameter::date("date", "When the study was started.", "startedAt"),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("startedAt")];
    type Parts = ();

    fn write(&self, (): &()) -> Result<Value, String> {
        Ok(imaging_study(self))
    }
}
