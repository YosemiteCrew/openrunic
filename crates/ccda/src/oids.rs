//! Every identifier the codec writes, in one place.
//!
//! A document is held together by these. One wrong digit gives a document that opens without complaint
//! and means something else, so they are kept together, where they can be read against the published
//! tables in one go.

/// A code system: the OID a document names it by, and its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeSystem {
    /// The OID.
    pub oid: &'static str,
    /// The name, for a person.
    pub name: &'static str,
}

const fn system(oid: &'static str, name: &'static str) -> CodeSystem {
    CodeSystem { oid, name }
}

/// LOINC, for observations and for sections of a document.
pub const LOINC: CodeSystem = system("2.16.840.1.113883.6.1", "LOINC");
/// SNOMED CT.
pub const SNOMED_CT: CodeSystem = system("2.16.840.1.113883.6.96", "SNOMED CT");
/// RxNorm, for medicines.
pub const RXNORM: CodeSystem = system("2.16.840.1.113883.6.88", "RxNorm");
/// ICD-10-CM, for diagnoses.
pub const ICD_10_CM: CodeSystem = system("2.16.840.1.113883.6.90", "ICD-10-CM");
/// CVX, for vaccines.
pub const CVX: CodeSystem = system("2.16.840.1.113883.12.292", "CVX");
/// CPT, for procedures and visits.
pub const CPT: CodeSystem = system("2.16.840.1.113883.6.12", "CPT");
pub(crate) const ACT_CLASS: CodeSystem = system("2.16.840.1.113883.5.6", "HL7ActClass");
pub(crate) const ACT_CODE: CodeSystem = system("2.16.840.1.113883.5.4", "HL7ActCode");
pub(crate) const ADMIN_GENDER: CodeSystem = system("2.16.840.1.113883.5.1", "AdministrativeGender");
pub(crate) const CONFIDENTIALITY: CodeSystem = system("2.16.840.1.113883.5.25", "Confidentiality");
pub(crate) const INTERPRETATION: CodeSystem =
    system("2.16.840.1.113883.5.83", "ObservationInterpretation");
pub(crate) const OBSERVATION_VALUE: CodeSystem =
    system("2.16.840.1.113883.5.1063", "ObservationValue");

/// The name of a system a coded value on a chart may come from.
pub(crate) fn system_name(oid: &str) -> Option<&'static str> {
    [LOINC, SNOMED_CT, RXNORM, ICD_10_CM, CVX, CPT]
        .iter()
        .find(|system| system.oid == oid)
        .map(|system| system.name)
}

/// National Provider Identifiers.
pub(crate) const NPI: &str = "2.16.840.1.113883.4.6";
/// Social security numbers.
pub(crate) const SSN: &str = "2.16.840.1.113883.4.1";
/// What every CDA release 2 document says it is.
pub(crate) const CDA: (&str, &str) = ("2.16.840.1.113883.1.3", "POCD_HD000040");

/// A template: the promise an element makes about what is in it, which is what a receiver goes by.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Template {
    pub root: &'static str,
    /// The version, which a template has from its second one on.
    pub version: Option<&'static str>,
}

const fn template(root: &'static str, version: &'static str) -> Template {
    Template {
        root,
        version: Some(version),
    }
}

pub(crate) const US_REALM_HEADER: Template =
    template("2.16.840.1.113883.10.20.22.1.1", "2015-08-01");
pub(crate) const CCD: Template = template("2.16.840.1.113883.10.20.22.1.2", "2015-08-01");

// The sections that have entries say so where the standard has a template for it. A receiver that
// chooses between the entries and the text by the template would otherwise take the text.
pub(crate) const ALLERGIES: Template = template("2.16.840.1.113883.10.20.22.2.6.1", "2015-08-01");
pub(crate) const MEDICATIONS: Template = template("2.16.840.1.113883.10.20.22.2.1.1", "2014-06-09");
pub(crate) const PROBLEMS: Template = template("2.16.840.1.113883.10.20.22.2.5.1", "2015-08-01");
pub(crate) const RESULTS: Template = template("2.16.840.1.113883.10.20.22.2.3.1", "2015-08-01");
pub(crate) const VITALS: Template = template("2.16.840.1.113883.10.20.22.2.4.1", "2015-08-01");
pub(crate) const IMMUNISATIONS: Template =
    template("2.16.840.1.113883.10.20.22.2.2.1", "2015-08-01");
pub(crate) const ENCOUNTERS: Template = template("2.16.840.1.113883.10.20.22.2.22.1", "2015-08-01");
pub(crate) const PLAN: Template = template("2.16.840.1.113883.10.20.22.2.10", "2014-06-09");
pub(crate) const SOCIAL_HISTORY: Template =
    template("2.16.840.1.113883.10.20.22.2.17", "2015-08-01");

pub(crate) const ALLERGY_CONCERN: Template =
    template("2.16.840.1.113883.10.20.22.4.30", "2015-08-01");
pub(crate) const ALLERGY_OBSERVATION: Template =
    template("2.16.840.1.113883.10.20.22.4.7", "2014-06-09");
pub(crate) const REACTION_OBSERVATION: Template =
    template("2.16.840.1.113883.10.20.22.4.9", "2014-06-09");
pub(crate) const CRITICALITY_OBSERVATION: Template = Template {
    root: "2.16.840.1.113883.10.20.22.4.145",
    version: None,
};
pub(crate) const MEDICATION_ACTIVITY: Template =
    template("2.16.840.1.113883.10.20.22.4.16", "2014-06-09");
pub(crate) const MEDICATION_INFORMATION: Template =
    template("2.16.840.1.113883.10.20.22.4.23", "2014-06-09");
pub(crate) const PROBLEM_CONCERN: Template =
    template("2.16.840.1.113883.10.20.22.4.3", "2015-08-01");
pub(crate) const PROBLEM_OBSERVATION: Template =
    template("2.16.840.1.113883.10.20.22.4.4", "2015-08-01");
pub(crate) const RESULT_ORGANISER: Template =
    template("2.16.840.1.113883.10.20.22.4.1", "2015-08-01");
pub(crate) const RESULT_OBSERVATION: Template =
    template("2.16.840.1.113883.10.20.22.4.2", "2015-08-01");
pub(crate) const VITALS_ORGANISER: Template =
    template("2.16.840.1.113883.10.20.22.4.26", "2015-08-01");
pub(crate) const VITALS_OBSERVATION: Template =
    template("2.16.840.1.113883.10.20.22.4.27", "2014-06-09");
pub(crate) const IMMUNISATION_ACTIVITY: Template =
    template("2.16.840.1.113883.10.20.22.4.52", "2015-08-01");
pub(crate) const VACCINE_INFORMATION: Template =
    template("2.16.840.1.113883.10.20.22.4.54", "2014-06-09");
pub(crate) const ENCOUNTER_ACTIVITY: Template =
    template("2.16.840.1.113883.10.20.22.4.49", "2015-08-01");
pub(crate) const PLANNED_ACT: Template = template("2.16.840.1.113883.10.20.22.4.39", "2014-06-09");
pub(crate) const SOCIAL_OBSERVATION: Template =
    template("2.16.840.1.113883.10.20.22.4.38", "2015-08-01");
