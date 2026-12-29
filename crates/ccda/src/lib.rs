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
    Address, Allergy, Author, Code, CodedValue, Confidentiality, Criticality, Document, Encounter,
    Gender, Id, Immunisation, Medication, Observation, Organisation, Panel, Patient, Period,
    PlannedActivity, Problem, SocialObservation, Status,
};
pub use error::Error;
pub use import::{
    Import, Rejection, RejectionKind, RejectionReason, SectionAccount, SectionStatus, Totals,
    Unidentified, read,
};
pub use oids::{CPT, CVX, CodeSystem, ICD_10_CM, LOINC, RXNORM, SNOMED_CT};
pub use openrunic_hl7v2::Timestamp;
pub use section::{Gap, SectionName};
pub use xml::MAX_LENGTH;

use crate::sections::{
    ALLERGIES, ENCOUNTERS, IMMUNISATIONS, MEDICATIONS, PLAN, PROBLEMS, RESULTS, SOCIAL_HISTORY,
    VITALS,
};
use crate::xml::Element;

impl Document {
    /// Writes the document.
    ///
    /// `gaps` names the sections of which it leaves something out on purpose, because the person asking may not
    /// see it or because the chart has it somewhere else. Each says so where that would have been. Without it
    /// the section would read as if nothing were recorded, or no more than this.
    #[must_use]
    pub fn write(&self, gaps: &[(SectionName, Gap)]) -> String {
        let body = Element::new("structuredBody").with([
            section::write(&ALLERGIES, &self.allergies, gaps),
            section::write(&MEDICATIONS, &self.medications, gaps),
            section::write(&PROBLEMS, &self.problems, gaps),
            section::write(&RESULTS, &self.results, gaps),
            section::write(&VITALS, &self.vitals, gaps),
            section::write(&IMMUNISATIONS, &self.immunisations, gaps),
            section::write(&ENCOUNTERS, &self.encounters, gaps),
            section::write(&PLAN, &self.plan, gaps),
            section::write(&SOCIAL_HISTORY, &self.social_history, gaps),
        ]);
        xml::write(&header::write(self).with([Element::new("component").with([body])]))
    }
}
