//! What FHIR calls the things we keep.

/// Our tables whose rows are resources in FHIR, and the kind of resource each one is.
///
/// The names are the ones a task and the audit log use to say what they are about.
const KINDS: [(&str, &str); 33] = [
    ("AllergyIntolerance", "AllergyIntolerance"),
    ("Appointment", "Appointment"),
    ("AuditEvent", "Provenance"),
    ("CarePlan", "CarePlan"),
    ("CareTeam", "CareTeam"),
    ("ChargeItem", "ChargeItem"),
    ("Claim", "Claim"),
    ("Condition", "Condition"),
    ("Coverage", "Coverage"),
    ("Device", "Device"),
    ("DiagnosticReport", "DiagnosticReport"),
    ("Document", "DocumentReference"),
    ("Encounter", "Encounter"),
    ("Facility", "Location"),
    ("FormDefinition", "Questionnaire"),
    ("FormSubmission", "QuestionnaireResponse"),
    ("Goal", "Goal"),
    ("ImagingStudy", "ImagingStudy"),
    ("Immunization", "Immunization"),
    ("MedicationRequest", "MedicationRequest"),
    ("MedicationStatement", "MedicationStatement"),
    ("Observation", "Observation"),
    ("Organisation", "Organization"),
    ("Patient", "Patient"),
    ("Procedure", "Procedure"),
    ("RelatedPerson", "RelatedPerson"),
    ("ResultObservation", "Observation"),
    ("RoleAssignment", "PractitionerRole"),
    ("ServiceRequest", "ServiceRequest"),
    ("Specimen", "Specimen"),
    ("Task", "Task"),
    ("User", "Practitioner"),
    ("ValueSet", "ValueSet"),
];

/// The kind of resource that a row of this table is, if FHIR has one for it.
#[must_use]
pub fn kind_of(table: &str) -> Option<&'static str> {
    KINDS
        .iter()
        .find(|(name, _)| *name == table)
        .map(|(_, kind)| *kind)
}

/// The tables whose rows are this kind of resource, which is where a search for one has to look.
pub fn tables_of(kind: &str) -> impl Iterator<Item = &'static str> {
    KINDS
        .iter()
        .filter(move |(_, name)| *name == kind)
        .map(|(table, _)| *table)
}
