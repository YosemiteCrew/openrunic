//! The tools, each made by a function of its own.
//!
//! What a tool takes is a type, and what is declared on it is both what the model is told and what
//! is checked. A doc comment there would be read out to the model, so a remark for whoever reads the
//! code is an ordinary comment.

mod appointments;
mod audit;
mod authorisation;
mod cases;
mod chart;
mod coding;
mod denials;
mod documents;
mod encounters;
mod forms;
mod inbox;
mod patient;
mod priorauth;
mod providers;
mod referrals;
mod shared;

pub use appointments::{AppointmentRules, appointments_find_slots, appointments_propose};
pub use audit::audit_query;
pub use authorisation::authorisation_review_evidence;
pub use chart::chart_search;
pub use coding::{CodingCitation, CodingLevelRules, SupportedLevel, coding_suggest};
pub use denials::{denial_draft_appeal, denial_prepare_appeal_from_case, denial_triage};
pub use documents::documents_extract_candidates;
pub use encounters::encounters_prepare_brief;
pub use forms::forms_draft_definition;
pub use inbox::{inbox_classify, messages_draft_reply};
pub use patient::{bills_list, record_list, visits_list};
pub use priorauth::{priorauth_assemble_packet, priorauth_prepare_from_case};
pub use referrals::referrals_review_preparation;
