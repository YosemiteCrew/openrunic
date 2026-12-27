//! What the tests know of the practice they walk through: its names and its numbers.
//!
//! Whatever else a step needs it takes from the screen, such as the first patient who can be checked in.
//! A name written into a step asks a question about the practice instead of the app, and gets a wrong
//! answer as soon as somebody changes the practice.

/// The patient whose day it is, as a chart calls her. It goes by the name she prefers.
pub const PATIENT: &str = "Tess Patientsson";
/// Her name in a list, which puts something after it: a number in one and a balance in another.
pub const IN_A_LIST: &str = "Patientsson, Tess";
/// What her visit of this morning is about. Nobody has signed its note.
pub const REASON_OF_THE_VISIT: &str = "Blood pressure review";

/// A result nobody has signed.
pub const RESULT: &str = "Lipid panel";
/// The diagnosis that is missing on the only charge nothing justifies yet.
pub const DIAGNOSIS_FOR_A_CHARGE: &str =
    "Link Z00.00 General adult medical examination to DEMO-ECG-1";
/// A claim that can be sent.
pub const CLAIM: &str = "CLM-24112";
/// What an insurer paid, and nobody has posted.
pub const REMITTANCE: &str = "Remittance EFT-8841207";
