//! A practice's rows as FHIR R4 resources, and a FHIR patient as a row.
//!
//! What the practice keeps is relational, and FHIR is how others read it. Each function here takes the
//! rows a resource is made of and gives the resource as JSON, so there is one place that says which
//! column goes into which element. What a resource leaves out is said where it is written, and why.
//!
//! See `README.md` for the rules they all follow.

mod bundle;
mod care;
mod clinical;
mod code;
mod element;
mod financial;
mod forms;
mod inbox;
mod incoming;
mod kind;
mod orders;
mod outcome;
mod patient;
mod practice;
mod records;
mod registration;
mod scheduling;
mod stock;
pub mod system;

pub use bundle::searchset;
pub use care::{care_plan, care_team, device, goal};
pub use clinical::{
    allergy_intolerance, condition, encounter, immunization, medication_request,
    medication_statement, observation, procedure,
};
pub use code::Coded;
pub use financial::claim;
pub use forms::{FormError, Gap, form, questionnaire, questionnaire_response};
pub use inbox::task;
pub use incoming::{PatientError, read_patient};
pub use kind::{kind_of, tables_of};
pub use orders::{diagnostic_report, imaging_study, service_request, specimen};
pub use outcome::{Issue, IssueCode, Severity, operation_outcome};
pub use patient::patient;
pub use practice::{location, organization, practitioner, practitioner_role};
pub use records::provenance;
pub use registration::{coverage, document_reference, related_person};
pub use scheduling::appointment;
pub use stock::medication_dispense;

/// The version of FHIR that is written and read here.
pub const FHIR_VERSION: &str = "4.0.1";
