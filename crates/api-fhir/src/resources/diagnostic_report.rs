//! What a lab or an imaging centre reported.

use openrunic_api_core::{Permission, Problem};
use openrunic_database::{
    Order,
    tables::orders::{DiagnosticReport, ImagingStudy, ResultObservation},
};
use openrunic_fhir::diagnostic_report;
use serde_json::Value;

use crate::{
    parameter::Parameter,
    resource::{Parts, Records, Resource},
};

impl Resource for DiagnosticReport {
    const KIND: &'static str = "DiagnosticReport";
    const PROFILE: Option<&'static str> = Some("us-core-diagnosticreport-lab");
    const NEEDS: Permission = Permission::ResultRead;
    /// Not every report says when it is about. The others are found by when they were issued, or nobody who
    /// looks for the results of a day would hear of them.
    const PARAMETERS: &'static [Parameter] = &[
        Parameter::patient(),
        Parameter::date_or(
            "date",
            "Report effective instant.",
            "effectiveAt",
            "issuedAt",
        ),
    ];
    const ORDER: &'static [Order] = &[Order::Falling("issuedAt")];
    type Parts = Reported;

    fn write(&self, reported: &Reported) -> Result<Value, String> {
        let results = reported.results.iter();
        let results = results.filter(|result| result.diagnostic_report_id == self.id);
        let results: Vec<ResultObservation> = results.cloned().collect();
        let studies = reported.studies.iter().filter(|study| {
            study.diagnostic_report_id == Some(self.id) && study.patient_id == self.patient_id
        });
        let studies: Vec<ImagingStudy> = studies.cloned().collect();
        Ok(diagnostic_report(self, &results, &studies))
    }
}

/// What the reports on a page are made of.
pub struct Reported {
    /// Every result in each of them. A report that is one short looks like one of a smaller panel.
    results: Vec<ResultObservation>,
    /// The studies they are about.
    studies: Vec<ImagingStudy>,
}

impl Parts<DiagnosticReport> for Reported {
    async fn of(reports: &[DiagnosticReport], records: &mut Records<'_>) -> Result<Self, Problem> {
        let these = reports.iter().map(|report| (report.id, report.patient_id));
        let by_start = [Order::Rising("startedAt")];
        let studies = records.about_the_same("diagnosticReportId", these, &by_start);
        Ok(Self {
            studies: studies.await?,
            results: records.parts(reports, &[Order::Rising("sequence")]).await?,
        })
    }
}
