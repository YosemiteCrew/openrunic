//! Chart summaries as C-CDA R2.1 documents, which is how a chart gets from one practice to another.
//!
//! [`Document::write`] makes a document and [`read`] takes one apart. Both work on text only: fetching
//! the chart is up to the caller, and so is what to do with one that arrived, which is a decision for a
//! person.

mod datatypes;
mod domain;
mod error;
mod header;
mod import;
mod narrative;
mod oids;
mod section;
mod sections;
mod xml;

pub use domain::{
    Address, Allergy, Author, Code, CodedValue, Criticality, Document, Encounter, Gender, Id,
    Immunisation, Medication, Observation, Organisation, Panel, Patient, Period, PlannedActivity,
    Problem, SocialObservation, Status,
};
pub use error::Error;
pub use import::{
    Import, Rejection, RejectionKind, RejectionReason, SectionAccount, SectionStatus, Totals,
    Unidentified, read,
};
pub use oids::{CPT, CVX, CodeSystem, ICD_10_CM, LOINC, RXNORM, SNOMED_CT};
pub use openrunic_hl7v2::Timestamp;
pub use section::SectionName;
pub use xml::MAX_LENGTH;

use crate::sections::{
    ALLERGIES, ENCOUNTERS, IMMUNISATIONS, MEDICATIONS, PLAN, PROBLEMS, RESULTS, SOCIAL_HISTORY,
    VITALS,
};
use crate::xml::Element;

impl Document {
    /// Writes the document.
    ///
    /// `not_included` names the sections it leaves out on purpose, because the person asking may not see
    /// them or because the chart has them somewhere else. Each says so where it would have been. Without
    /// that it would read as if nothing were recorded.
    #[must_use]
    pub fn write(&self, not_included: &[SectionName]) -> String {
        let body = Element::new("structuredBody").with([
            section::write(&ALLERGIES, &self.allergies, not_included),
            section::write(&MEDICATIONS, &self.medications, not_included),
            section::write(&PROBLEMS, &self.problems, not_included),
            section::write(&RESULTS, &self.results, not_included),
            section::write(&VITALS, &self.vitals, not_included),
            section::write(&IMMUNISATIONS, &self.immunisations, not_included),
            section::write(&ENCOUNTERS, &self.encounters, not_included),
            section::write(&PLAN, &self.plan, not_included),
            section::write(&SOCIAL_HISTORY, &self.social_history, not_included),
        ]);
        xml::write(&header::write(self).with([Element::new("component").with([body])]))
    }
}
