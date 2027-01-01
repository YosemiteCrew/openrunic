//! The names of the lists that codes and numbers come from.
//!
//! They say which list a code belongs to and nothing more. What a code means is looked up in whatever
//! the practice has loaded, because no terminology comes with openrunic.

/// Who may write a prescription for a controlled medicine.
pub const DEA: &str = "urn:oid:2.16.840.1.113883.4.814";
/// Diagnoses.
pub const ICD_10_CM: &str = "http://hl7.org/fhir/sid/icd-10-cm";
/// Laboratory tests, measurements and kinds of document.
pub const LOINC: &str = "http://loinc.org";
/// A medical record number, which this practice gives out itself.
pub const MRN: &str = "https://openrunic.org/fhir/sid/mrn";
/// Packages of a medicine.
pub const NDC: &str = "http://hl7.org/fhir/sid/ndc";
/// Clinicians and organisations in the United States.
pub const NPI: &str = "http://hl7.org/fhir/sid/us-npi";
/// Medicines.
pub const RXNORM: &str = "http://www.nlm.nih.gov/research/umls/rxnorm";
/// Clinical terms of every kind.
pub const SNOMED: &str = "http://snomed.info/sct";
/// Vaccines.
pub const CVX: &str = "http://hl7.org/fhir/sid/cvx";
/// What a clinician is trained in.
pub const NUCC: &str = "http://nucc.org/provider-taxonomy";
/// Kinds of care plan, of which US Core has one: assessment and plan.
pub const CARE_PLAN_CATEGORY: &str = "http://hl7.org/fhir/us/core/CodeSystem/careplan-category";
/// A practice's own kinds of appointment.
pub const APPOINTMENT_TYPE: &str = "https://openrunic.org/fhir/CodeSystem/appointment-type";
/// What can be ordered from the list of the staff app.
pub const ORDER_CATALOGUE: &str = "https://openrunic.org/fhir/CodeSystem/order-catalogue";
/// What a laboratory calls a specimen.
pub const ACCESSION: &str = "https://openrunic.org/fhir/sid/accession";

pub(crate) const ACT_CODE: &str = "http://terminology.hl7.org/CodeSystem/v3-ActCode";
pub(crate) const ACT_REASON: &str = "http://terminology.hl7.org/CodeSystem/v3-ActReason";
pub(crate) const ACT_SITE: &str = "http://terminology.hl7.org/CodeSystem/v3-ActSite";
pub(crate) const ACTOR: &str = "https://openrunic.org/fhir/sid/actor";
pub(crate) const ACTOR_TYPE: &str = "https://openrunic.org/fhir/CodeSystem/actor-type";
pub(crate) const ALLERGY_CLINICAL: &str =
    "http://terminology.hl7.org/CodeSystem/allergyintolerance-clinical";
pub(crate) const AUDIT_ACTION: &str = "https://openrunic.org/fhir/CodeSystem/audit-action";
pub(crate) const CLAIM_TYPE: &str = "http://terminology.hl7.org/CodeSystem/claim-type";
pub(crate) const CONDITION_CATEGORY: &str =
    "http://terminology.hl7.org/CodeSystem/condition-category";
pub(crate) const CONDITION_CLINICAL: &str =
    "http://terminology.hl7.org/CodeSystem/condition-clinical";
pub(crate) const CONDITION_VERIFICATION: &str =
    "http://terminology.hl7.org/CodeSystem/condition-ver-status";
pub(crate) const CONFIDENTIALITY: &str = "http://terminology.hl7.org/CodeSystem/v3-Confidentiality";
pub(crate) const COPAY_TYPE: &str = "http://terminology.hl7.org/CodeSystem/coverage-copay-type";
pub(crate) const COVERAGE_CLASS: &str = "http://terminology.hl7.org/CodeSystem/coverage-class";
pub(crate) const CPT: &str = "http://www.ama-assn.org/go/cpt";
pub(crate) const DATA_ABSENT_REASON: &str =
    "http://terminology.hl7.org/CodeSystem/data-absent-reason";
pub(crate) const DIAGNOSTIC_SERVICE: &str = "http://terminology.hl7.org/CodeSystem/v2-0074";
pub(crate) const DICOM_MODALITY: &str = "http://dicom.nema.org/resources/ontology/DCM";
pub(crate) const DICOM_UID: &str = "urn:dicom:uid";
pub(crate) const FACILITY_CODE: &str = "https://openrunic.org/fhir/sid/facility-code";
pub(crate) const GOAL_ACHIEVEMENT: &str = "http://terminology.hl7.org/CodeSystem/goal-achievement";
pub(crate) const GOAL_PRIORITY: &str = "http://terminology.hl7.org/CodeSystem/goal-priority";
pub(crate) const IDENTIFIER_TYPE: &str = "http://terminology.hl7.org/CodeSystem/v2-0203";
pub(crate) const INTERPRETATION: &str =
    "http://terminology.hl7.org/CodeSystem/v3-ObservationInterpretation";
pub(crate) const LANGUAGE: &str = "urn:ietf:bcp:47";
pub(crate) const LOCAL_CONDITION_CATEGORY: &str =
    "https://openrunic.org/fhir/CodeSystem/condition-category";
pub(crate) const LOCAL_REPORT_CATEGORY: &str =
    "https://openrunic.org/fhir/CodeSystem/report-category";
pub(crate) const LOCAL_SERVICE_CATEGORY: &str =
    "https://openrunic.org/fhir/CodeSystem/service-category";
pub(crate) const MARITAL_STATUS: &str = "http://terminology.hl7.org/CodeSystem/v3-MaritalStatus";
pub(crate) const MVX: &str = "http://terminology.hl7.org/CodeSystem/v2-0227";
pub(crate) const NCPDP: &str =
    "http://terminology.hl7.org/NamingSystem/NCPDPProviderIdentificationNumber";
pub(crate) const OBSERVATION_CATEGORY: &str =
    "http://terminology.hl7.org/CodeSystem/observation-category";
pub(crate) const OMB_RACE_ETHNICITY: &str = "urn:oid:2.16.840.1.113883.6.238";
pub(crate) const ORGANIZATION_TYPE: &str =
    "http://terminology.hl7.org/CodeSystem/organization-type";
pub(crate) const PLACE_OF_SERVICE: &str =
    "https://www.cms.gov/Medicare/Coding/place-of-service-codes/Place_of_Service_Code_Set";
pub(crate) const PRACTITIONER_ROLE: &str =
    "https://openrunic.org/fhir/CodeSystem/practitioner-role";
pub(crate) const PROCESS_PRIORITY: &str = "http://terminology.hl7.org/CodeSystem/processpriority";
/// A row of ours that is not a resource, by its table and its id.
pub(crate) const RECORD: &str = "https://openrunic.org/fhir/sid/record";
pub(crate) const RELATIONSHIP: &str = "http://terminology.hl7.org/CodeSystem/v3-RoleCode";
pub(crate) const REQUISITION: &str = "https://openrunic.org/fhir/sid/requisition";
pub(crate) const ROUTE: &str = "http://terminology.hl7.org/CodeSystem/v3-RouteOfAdministration";
pub(crate) const SUBSCRIBER_RELATIONSHIP: &str =
    "http://terminology.hl7.org/CodeSystem/subscriber-relationship";
pub(crate) const TASK_TYPE: &str = "https://openrunic.org/fhir/CodeSystem/task-type";
pub(crate) const TEAM: &str = "https://openrunic.org/fhir/sid/team";
pub(crate) const UCUM: &str = "http://unitsofmeasure.org";
pub(crate) const US_CORE_CATEGORY: &str = "http://hl7.org/fhir/us/core/CodeSystem/us-core-category";

/// Where a fact goes that FHIR has no element for.
pub(crate) mod extension {
    pub(crate) const ABNORMAL_FLAG: &str =
        "https://openrunic.org/fhir/StructureDefinition/abnormal-flag";
    pub(crate) const AUDIT_OUTCOME: &str =
        "https://openrunic.org/fhir/StructureDefinition/audit-outcome";
    pub(crate) const BIRTH_SEX: &str =
        "http://hl7.org/fhir/us/core/StructureDefinition/us-core-birthsex";
    pub(crate) const BREAKGLASS: &str = "https://openrunic.org/fhir/StructureDefinition/breakglass";
    pub(crate) const CLAIM_FREQUENCY: &str =
        "https://openrunic.org/fhir/StructureDefinition/claim-frequency";
    pub(crate) const DISPENSE_LOT: &str =
        "https://openrunic.org/fhir/StructureDefinition/dispense-lot-number";
    pub(crate) const DOCUMENT_DIGEST: &str =
        "https://openrunic.org/fhir/StructureDefinition/document-sha256";
    pub(crate) const DOCUMENT_SOURCE: &str =
        "https://openrunic.org/fhir/StructureDefinition/document-source";
    pub(crate) const ETHNICITY: &str =
        "http://hl7.org/fhir/us/core/StructureDefinition/us-core-ethnicity";
    pub(crate) const FORM_GAP: &str = "https://openrunic.org/fhir/StructureDefinition/form-gap";
    pub(crate) const GENDER_IDENTITY: &str =
        "http://hl7.org/fhir/us/core/StructureDefinition/us-core-genderIdentity";
    pub(crate) const LOCAL_PRIORITY: &str =
        "https://openrunic.org/fhir/StructureDefinition/local-priority";
    pub(crate) const LOCAL_STATUS: &str =
        "https://openrunic.org/fhir/StructureDefinition/local-status";
    pub(crate) const MEDICATION_SOURCE: &str =
        "https://openrunic.org/fhir/StructureDefinition/medication-source";
    pub(crate) const PORTAL_PROXY: &str =
        "https://openrunic.org/fhir/StructureDefinition/related-person-portal-proxy";
    pub(crate) const RACE: &str = "http://hl7.org/fhir/us/core/StructureDefinition/us-core-race";
    pub(crate) const REVIEW_NOTE: &str =
        "https://openrunic.org/fhir/StructureDefinition/review-note";
    pub(crate) const SPECIMEN_TYPE: &str =
        "https://openrunic.org/fhir/StructureDefinition/specimen-type";
}
