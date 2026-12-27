//! Every kind of resource that is served, each in a file of its own.

mod allergy_intolerance;
mod appointment;
mod care_plan;
mod care_team;
mod claim;
mod condition;
mod coverage;
mod device;
mod diagnostic_report;
mod document_reference;
mod encounter;
mod goal;
mod imaging_study;
mod immunization;
mod location;
mod medication_dispense;
mod medication_request;
mod medication_statement;
mod observation;
mod organization;
mod patient;
mod practitioner;
mod practitioner_role;
mod procedure;
mod provenance;
mod questionnaire;
mod questionnaire_response;
mod related_person;
mod service_request;
mod specimen;
mod task;

use openrunic_database::tables;

use crate::resource::Served;

/// What is served, in the order the capability statement names it.
///
/// A kind of resource that is not here is not served, whatever stands in its file.
pub const RESOURCES: &[Served] = &[
    Served::of::<tables::registration::Patient>(),
    Served::of::<tables::practice::User>(),
    Served::of::<tables::practice::RoleAssignment>(),
    Served::of::<tables::practice::Organisation>(),
    Served::of::<tables::practice::Facility>(),
    Served::of::<tables::registration::Coverage>(),
    Served::of::<tables::registration::RelatedPerson>(),
    Served::of::<tables::stock::StockPosting>(),
    Served::of::<tables::clinical::Procedure>(),
    Served::of::<tables::care::CarePlan>(),
    Served::of::<tables::care::Goal>(),
    Served::of::<tables::care::Device>(),
    Served::of::<tables::care::CareTeam>(),
    Served::of::<tables::forms::FormDefinition>(),
    Served::of::<tables::forms::FormSubmission>(),
    Served::of::<tables::scheduling::Appointment>(),
    Served::of::<tables::clinical::Encounter>(),
    Served::of::<tables::clinical::Condition>(),
    Served::of::<tables::clinical::MedicationRequest>(),
    Served::of::<tables::clinical::MedicationStatement>(),
    Served::of::<tables::clinical::AllergyIntolerance>(),
    Served::of::<tables::clinical::Immunization>(),
    Served::of::<tables::clinical::Observation>(),
    Served::of::<tables::orders::DiagnosticReport>(),
    Served::of::<tables::orders::ServiceRequest>(),
    Served::of::<tables::orders::ImagingStudy>(),
    Served::of::<tables::orders::Specimen>(),
    Served::of::<tables::registration::Document>(),
    Served::of::<tables::inbox::Task>(),
    Served::of::<provenance::Entry>(),
    Served::of::<tables::financial::Claim>(),
];
