//! What the tests know of the practice they walk through: its names, its numbers and where they are.
//!
//! Whatever else a step needs it takes from the screen, such as the first patient who can be checked in.
//! A name written into a step asks a question about the practice instead of the app, and gets a wrong
//! answer as soon as somebody changes the practice.

/// The patient whose day it is, as a chart calls her. It goes by the name she prefers.
pub const PATIENT: &str = "Tess Patientsson";
/// The part of her name that a button carries.
pub const GIVEN_NAME: &str = "Tess";
/// Her name in a list, which puts something after it: a number in one and a balance in another.
pub const IN_A_LIST: &str = "Patientsson, Tess";
/// The same where an appointment is booked. Two patients can have one name, so the number of the record
/// has to be there for whoever chooses.
pub const TO_BOOK_FOR: &str = "Patientsson, Tess (OR-100482)";
/// Where her chart is.
pub const CHART: &str = "/patients/0192f1a0-0000-7000-8000-00000000p001";

/// A visit whose note nobody has signed.
pub const UNSIGNED_VISIT: &str = "/encounters/0192f1a0-0000-7000-8000-00000000e001";
/// A result nobody has signed.
pub const RESULT: &str = "Lipid panel";
/// The diagnosis that is missing on the only charge nothing justifies yet.
pub const DIAGNOSIS_FOR_A_CHARGE: &str = "Link I10 Essential hypertension to 93000";
/// A claim that can be sent.
pub const CLAIM: &str = "CLM-24112";
/// A payment of an insurer that was posted, and a line of it that did not fit.
pub const REMITTANCE: &str = "EFT-8841207";
pub const LINE_THAT_DID_NOT_FIT: &str = "Transferred to patient for CLM-24045 99213";
