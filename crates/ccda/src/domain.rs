//! What a chart summary carries, apart from how it is written.
//!
//! Much of it is optional because it is optional on real charts: an allergy with no reaction recorded, a
//! medication nobody knows the start of, a result with no flag. What is not there is left out or marked
//! unknown in the document, never filled in.

use std::fmt;

use jiff::civil::Date;
use openrunic_hl7v2::Timestamp;
use serde::Serialize;

/// A Continuity of Care Document: a summary of one person's chart.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Document {
    /// This document, as opposed to the next one made from the same chart.
    pub id: Option<Id>,
    /// Its title, for a person.
    pub title: String,
    /// When it was put together.
    pub effective_at: Option<Timestamp>,
    /// How confidential it is, when that is known.
    pub confidentiality: Option<Confidentiality>,
    /// Whose chart it summarises.
    pub patient: Patient,
    /// Who keeps the record and answers for it.
    pub custodian: Organisation,
    /// Who put the document together.
    pub author: Author,
    /// The stretch of care it summarises.
    pub covering_period: Option<Period>,
    /// Allergies and intolerances.
    pub allergies: Vec<Allergy>,
    /// Medicines the person takes or took.
    pub medications: Vec<Medication>,
    /// The problem list.
    pub problems: Vec<Problem>,
    /// Laboratory and diagnostic results.
    pub results: Vec<Panel>,
    /// Vital signs, one panel for each time they were taken. The standard has one code for all of
    /// them, so what the practice calls a panel is in the table only.
    pub vitals: Vec<Panel>,
    /// Vaccines given.
    pub immunisations: Vec<Immunisation>,
    /// Visits and stays.
    pub encounters: Vec<Encounter>,
    /// What is planned and has not happened.
    pub plan: Vec<PlannedActivity>,
    /// Smoking, alcohol and the like.
    pub social_history: Vec<SocialObservation>,
}

/// How confidential a document is, for whoever it is sent to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidentiality {
    /// No more than what is on a chart always is.
    Normal,
    /// Only for those who need it to look after the person.
    Restricted,
    /// Only for the few who are allowed to see it, and not for everybody who looks after the person.
    VeryRestricted,
}

/// An identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Id {
    /// Something unique by itself, such as a UUID, or whoever gave the number out.
    pub root: String,
    /// The number, when the root only says whose it is.
    pub extension: Option<String>,
}

impl Id {
    /// Something unique by itself: a UUID or an OID.
    pub fn unique(root: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            extension: None,
        }
    }

    /// A number that is unique among those `issuer` gives out.
    pub fn issued(issuer: impl Into<String>, number: impl Into<String>) -> Self {
        Self {
            root: issuer.into(),
            extension: Some(number.into()),
        }
    }
}

impl fmt::Display for Id {
    /// `root`, or `root^extension`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.root)?;
        match &self.extension {
            Some(extension) => write!(f, "^{extension}"),
            None => Ok(()),
        }
    }
}

/// Something with a name, and with a code when the practice recorded one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CodedValue {
    /// The code and where it comes from. One without the other means nothing.
    #[serde(flatten)]
    pub code: Option<Code>,
    /// What a person reads.
    pub display: String,
}

impl CodedValue {
    /// A value from a code system, which is named by its OID.
    pub fn coded(
        code: impl Into<String>,
        system: impl Into<String>,
        display: impl Into<String>,
    ) -> Self {
        Self {
            code: Some(Code {
                code: code.into(),
                system: system.into(),
            }),
            display: display.into(),
        }
    }

    /// A value somebody only wrote down.
    pub fn named(display: impl Into<String>) -> Self {
        Self {
            code: None,
            display: display.into(),
        }
    }
}

/// A code, and the OID of the system it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Code {
    /// The code.
    pub code: String,
    /// The OID of its code system.
    #[serde(rename = "codeSystem")]
    pub system: String,
}

/// A postal address, as much of it as is known.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Address {
    /// Street and number.
    pub line1: Option<String>,
    /// Apartment, floor or building.
    pub line2: Option<String>,
    /// City.
    pub city: Option<String>,
    /// State.
    pub state: Option<String>,
    /// Postal code.
    pub postal_code: Option<String>,
    /// Country.
    pub country: Option<String>,
}

/// Sex as the chart records it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gender {
    /// Male.
    Male,
    /// Female.
    Female,
    /// Recorded, and neither of the two.
    Other,
    /// Not recorded. The next practice may ask again, which it should not do about [`Gender::Other`].
    #[default]
    Unknown,
}

/// Whose chart it is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Patient {
    /// The person in the system that wrote the document.
    pub id: Option<Id>,
    /// The medical record number, which is what somebody at the other end will search for, and the
    /// practice that gave it out.
    pub mrn: Option<Id>,
    /// Given name.
    pub given_name: String,
    /// Family name.
    pub family_name: String,
    /// Date of birth.
    pub birth_date: Option<Date>,
    /// Sex.
    pub gender: Gender,
    /// The language they prefer, such as `es`.
    pub language: Option<String>,
    /// Where they live.
    pub address: Option<Address>,
    /// Telephone number.
    pub phone: Option<String>,
    /// Email address.
    pub email: Option<String>,
}

/// A practice.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Organisation {
    /// Its identifier.
    pub id: Option<Id>,
    /// Its name.
    pub name: String,
    /// Telephone number.
    pub phone: Option<String>,
    /// Where it is.
    pub address: Option<Address>,
}

/// Who put a document together.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Author {
    /// Their identifier.
    pub id: Option<Id>,
    /// Given name.
    pub given_name: String,
    /// Family name.
    pub family_name: String,
    /// National Provider Identifier.
    pub npi: Option<String>,
}

/// A stretch of time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    /// When it began.
    pub start: Timestamp,
    /// When it ended, if it has.
    pub end: Option<Timestamp>,
}

/// Where something on the chart stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// It goes on.
    Active,
    /// It is over.
    Completed,
    /// It was broken off, which makes it over too.
    Aborted,
    /// It is on hold.
    Suspended,
}

impl Status {
    pub(crate) const ALL: [Self; 4] = [
        Self::Active,
        Self::Completed,
        Self::Aborted,
        Self::Suspended,
    ];

    /// The word for it, which the standard and the chart share.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Aborted => "aborted",
            Self::Suspended => "suspended",
        }
    }

    pub(crate) fn is_over(self) -> bool {
        matches!(self, Self::Completed | Self::Aborted)
    }
}

/// How bad a reaction could get.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Criticality {
    /// Not dangerous.
    Low,
    /// It could be life threatening.
    High,
    /// Somebody considered it and could not tell.
    UnableToAssess,
}

/// An allergy or intolerance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allergy {
    /// Its identifier.
    pub id: Option<Id>,
    /// What the person reacts to.
    pub substance: CodedValue,
    /// What happens.
    pub reaction: Option<String>,
    /// How bad it could get.
    pub criticality: Option<Criticality>,
    /// Whether they still have it.
    pub status: Status,
    /// The day it began.
    pub onset: Option<Date>,
}

/// A medicine somebody takes or took.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Medication {
    /// Its identifier.
    pub id: Option<Id>,
    /// The medicine.
    pub medication: CodedValue,
    /// The instructions, as they were written for the patient.
    pub sig: Option<String>,
    /// Whether they still take it.
    pub status: Status,
    /// The day they started.
    pub start: Option<Date>,
    /// The day they stopped.
    pub end: Option<Date>,
}

/// An entry on the problem list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Its identifier.
    pub id: Option<Id>,
    /// The problem.
    pub problem: CodedValue,
    /// Whether the person still has it.
    pub status: Status,
    /// The day it began.
    pub onset: Option<Date>,
    /// The day it was over.
    pub resolved: Option<Date>,
}

/// A set of measurements taken together: a laboratory panel, or one round of vital signs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    /// Its identifier.
    pub id: Option<Id>,
    /// What the set is called.
    pub panel: CodedValue,
    /// When it was taken.
    pub effective_at: Option<Timestamp>,
    /// What was measured.
    pub observations: Vec<Observation>,
}

/// One measurement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    /// Its identifier.
    pub id: Option<Id>,
    /// What was measured.
    pub code: CodedValue,
    /// The value as it was recorded, whether a number or a word.
    pub value: Option<String>,
    /// Its unit, in UCUM.
    pub unit: Option<String>,
    /// When it was measured.
    pub effective_at: Option<Timestamp>,
    /// The laboratory's flag: `N`, `H`, `L` and the rest of HL7's interpretation codes.
    pub interpretation: Option<String>,
    /// What is normal, as the laboratory put it.
    pub reference_range: Option<String>,
}

/// A vaccine that was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Immunisation {
    /// Its identifier.
    pub id: Option<Id>,
    /// The vaccine.
    pub vaccine: CodedValue,
    /// When it was given.
    pub administered_at: Option<Timestamp>,
    /// Whether it was completed.
    pub status: Status,
    /// The lot it came from.
    pub lot_number: Option<String>,
}

/// A visit or a stay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encounter {
    /// Its identifier.
    pub id: Option<Id>,
    /// What kind it was, or what it was for.
    pub kind: CodedValue,
    /// When it began.
    pub started_at: Option<Timestamp>,
    /// When it ended, if it has.
    pub ended_at: Option<Timestamp>,
    /// Where it was.
    pub facility: Option<String>,
}

/// Something planned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedActivity {
    /// Its identifier.
    pub id: Option<Id>,
    /// What is planned.
    pub activity: CodedValue,
    /// When it is planned for.
    pub scheduled_for: Option<Timestamp>,
    /// Where the plan stands.
    pub status: Status,
}

/// Something about how a person lives, such as whether they smoke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialObservation {
    /// Its identifier.
    pub id: Option<Id>,
    /// The question.
    pub observation: CodedValue,
    /// The answer.
    pub value: CodedValue,
    /// When it was asked.
    pub effective_at: Option<Timestamp>,
}
