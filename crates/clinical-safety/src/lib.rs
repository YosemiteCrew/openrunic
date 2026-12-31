//! Screening at the point of prescribing.
//!
//! The practice already records what a patient reacts to, with codes, and it already records what is
//! being prescribed, with codes. A prescriber who signs a penicillin for a patient whose chart says
//! anaphylaxis to penicillin is the single most common preventable prescribing harm, and it is the
//! one an EMR exists to catch.
//!
//! # What this is not
//!
//! It is not a drug interaction database. Drug-drug interaction content is commercially licensed and
//! cannot ship in an AGPL repository, so nothing here pretends to know that ibuprofen interacts with
//! warfarin. [`MedicationSafetyPort`] is the seam a deployer plugs a licensed service into; this
//! crate is what works with no licence at all, because it only compares the patient's own record
//! against the order in front of it.
//!
//! That distinction is worth keeping sharp. A screener that quietly did half of interaction checking
//! would be worse than one that does none, because a prescriber would reasonably assume the other
//! half had been done too.
//!
//! # Why it warns rather than blocks
//!
//! A prescriber may knowingly prescribe against a recorded allergy: the record may be wrong, the
//! reaction may have been intolerance rather than allergy, or the drug may be worth the risk under
//! supervision. Refusing outright would be clinically wrong and would train people to record
//! allergies less carefully so the software stops arguing.
//!
//! So a finding is surfaced, and a high-criticality allergy, or the same medicine twice, additionally
//! requires the prescriber to say they mean it. Keeping that answer and its reason belongs to the
//! caller, and is worth doing: "who overrode what, and why" is the question asked after harm, and it
//! is not answerable from a prescription alone.

mod medicine;
mod port;
mod screen;

pub use medicine::is_same_medicine;
pub use port::{BuiltInSafety, MedicationSafetyPort, SafetyCapability, ScreenRequest, Screening};
pub use screen::{
    Criticality, DuplicateFinding, MatchKind, ProposedMedication, RecordedAllergy, SafetyAction,
    SafetyFinding, ScreenResult, screen_against_allergies, screen_for_duplicates,
};
