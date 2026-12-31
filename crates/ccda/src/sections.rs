//! The nine sections.

mod allergies;
mod events;
mod medications;
mod problems;
mod results;

pub(crate) use allergies::ALLERGIES;
pub(crate) use events::{ENCOUNTERS, IMMUNISATIONS, PLAN, SOCIAL_HISTORY};
pub(crate) use medications::MEDICATIONS;
pub(crate) use problems::PROBLEMS;
pub(crate) use results::{RESULTS, VITALS};

use crate::section::About;

/// Every section, in the order they are written.
pub(crate) static ALL: [&About; 9] = [
    &ALLERGIES.about,
    &MEDICATIONS.about,
    &PROBLEMS.about,
    &RESULTS.about,
    &VITALS.about,
    &IMMUNISATIONS.about,
    &ENCOUNTERS.about,
    &PLAN.about,
    &SOCIAL_HISTORY.about,
];

/// A cell for something that may not be there.
fn cell(value: Option<impl ToString>) -> String {
    value.map(|value| value.to_string()).unwrap_or_default()
}
