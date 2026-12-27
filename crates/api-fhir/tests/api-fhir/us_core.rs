//! What US Core wants a server to be searched by, and what of that this one is not.
//!
//! A program that reads the profile and not the capability statement expects all of it. What is missing is
//! refused and stands here, so that nothing goes missing without somebody noticing, and what is added does not
//! stay listed as missing.

use openrunic_api_fhir::RESOURCES;

/// A kind of resource, what US Core asks for, and what of that is missing.
///
/// Where a state is missing, ours are finer than those of FHIR in a way that nobody has written down as a list
/// of codes yet. The practice itself has neither an address nor a number: its sites have them.
const ASKED: [(&str, &[&str], &[&str]); 31] = [
    (
        "Patient",
        &[
            "identifier",
            "name",
            "family",
            "given",
            "birthdate",
            "gender",
        ],
        &[],
    ),
    ("Practitioner", &["identifier", "name"], &[]),
    ("PractitionerRole", &["practitioner", "specialty"], &[]),
    (
        "Organization",
        &["name", "address", "identifier"],
        &["address", "identifier"],
    ),
    ("Location", &["name", "address"], &["address"]),
    ("Coverage", &["patient"], &[]),
    ("RelatedPerson", &["patient"], &[]),
    ("MedicationDispense", &["patient"], &[]),
    ("Procedure", &["patient", "date"], &[]),
    ("CarePlan", &["patient", "category", "status"], &[]),
    ("Goal", &["patient", "target-date", "lifecycle-status"], &[]),
    ("Device", &["patient", "identifier", "status"], &[]),
    ("CareTeam", &["patient", "status"], &[]),
    ("Questionnaire", &[], &[]),
    ("QuestionnaireResponse", &["patient"], &[]),
    ("Appointment", &["patient", "date", "status"], &["status"]),
    (
        "Encounter",
        &["patient", "date", "status", "class"],
        &["status", "class"],
    ),
    (
        "Condition",
        &["patient", "category", "code", "clinical-status"],
        &["category", "clinical-status"],
    ),
    (
        "MedicationRequest",
        &["patient", "status", "intent"],
        &["status", "intent"],
    ),
    ("MedicationStatement", &["patient", "status"], &["status"]),
    (
        "AllergyIntolerance",
        &["patient", "clinical-status"],
        &["clinical-status"],
    ),
    ("Immunization", &["patient", "date", "status"], &["status"]),
    (
        "Observation",
        &["patient", "category", "code", "date"],
        &["category"],
    ),
    (
        "DiagnosticReport",
        &["patient", "category", "code", "date"],
        &["category", "code"],
    ),
    (
        "ServiceRequest",
        &["patient", "category", "code", "authored", "status"],
        &["category", "code", "status"],
    ),
    ("ImagingStudy", &["patient"], &[]),
    ("Specimen", &["patient"], &[]),
    (
        "DocumentReference",
        &["patient", "category", "type", "date", "status"],
        &["type", "status"],
    ),
    ("Task", &["patient", "status", "code"], &["status", "code"]),
    ("Provenance", &["target"], &[]),
    ("Claim", &["patient", "status"], &[]),
];

#[test]
fn what_us_core_asks_for_and_is_missing_is_known() {
    for served in RESOURCES {
        let of_this = ASKED.iter().find(|(kind, ..)| *kind == served.kind);
        let (kind, asked, missing) = of_this.unwrap();
        let has = |name: &&&str| served.parameters.iter().any(|own| own.name == **name);
        let found: Vec<_> = asked.iter().filter(|name| !has(name)).copied().collect();
        assert_eq!(found, *missing, "{kind}");
    }
}
