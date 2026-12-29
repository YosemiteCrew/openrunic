//! What the messages carry, independent of their punctuation.
//!
//! It is neither a database row nor a FHIR resource: it sits between them and the pipes, so the codec
//! can be tested without a database and the mapping from the practice's tables is one readable
//! function rather than field arithmetic interleaved with queries.
//!
//! Everything optional here is optional in real traffic. A registration without a middle name, a
//! result without a reference range, a message that does not say when it was sent - all of them are
//! ordinary, and requiring any of them would mean inventing a value that another clinician then reads.

use jiff::civil::Date;

use crate::Timestamp;

/// An enum the standard writes as a short code, with the code beside each value.
macro_rules! codes {
    ($(#[$about:meta])* $name:ident { $($(#[$means:meta])* $value:ident = $code:literal,)+ }) => {
        $(#[$about])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($(#[$means])* $value,)+
        }

        impl $name {
            /// What the standard writes for it.
            #[must_use]
            pub const fn code(self) -> &'static str {
                match self {
                    $(Self::$value => $code,)+
                }
            }

            /// The value a code stands for, or nothing when it stands for none of them.
            #[must_use]
            pub fn read(code: &str) -> Option<Self> {
                match code {
                    $($code => Some(Self::$value),)+
                    _ => None,
                }
            }
        }
    };
}

codes! {
    /// Whether the traffic is real.
    ProcessingId {
        /// It is.
        Production = "P",
        /// It is for people learning the system.
        Training = "T",
        /// It is for finding out what is wrong with the interface.
        Debugging = "D",
    }
}

codes! {
    /// Administrative sex.
    Sex {
        /// Male.
        Male = "M",
        /// Female.
        Female = "F",
        /// Neither.
        Other = "O",
        /// Not known to the sender.
        Unknown = "U",
    }
}

codes! {
    /// The four ADT events that actually change a chart.
    AdtEvent {
        /// Admitted, or arrived for a visit.
        Admitted = "A01",
        /// Discharged, or the visit ended.
        Discharged = "A03",
        /// Registered.
        Registered = "A04",
        /// Something about the patient was updated.
        Updated = "A08",
    }
}

codes! {
    /// What became of a dose.
    Completion {
        /// All of it was given.
        Complete = "CP",
        /// Some of it was given.
        Partial = "PA",
        /// It was refused.
        Refused = "RE",
        /// It was not given, for some other reason.
        NotAdministered = "NA",
    }
}

codes! {
    /// What an acknowledgement says about the message it answers.
    AcknowledgementCode {
        /// Accepted.
        Accepted = "AA",
        /// Something in it is wrong.
        Error = "AE",
        /// It was refused outright.
        Rejected = "AR",
    }
}

/// Who sent it, who it is for, and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageHeader {
    /// The system it came from.
    pub sending_application: String,
    /// The place that system belongs to.
    pub sending_facility: String,
    /// The system it is for.
    pub receiving_application: String,
    /// The place that system belongs to.
    pub receiving_facility: String,
    /// When it was sent.
    pub sent_at: Option<Timestamp>,
    /// Unique per sender, and what an acknowledgement quotes back.
    pub control_id: String,
    /// Whether to act on it.
    pub processing_id: ProcessingId,
    /// The version the sender claims to speak, such as `2.5.1`.
    pub version: String,
}

/// The person a message is about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Patient {
    /// The medical record number. Of several numbers in a message that is read it is the first that is
    /// marked as one, or the first of all when none is. Whoever connects a partner has to find out
    /// whether that is the number this practice gave out.
    pub mrn: String,
    /// Family name.
    pub family_name: String,
    /// Given name.
    pub given_name: String,
    /// Middle name.
    pub middle_name: Option<String>,
    /// A date and never an instant. See [`Timestamp`].
    pub birth_date: Option<Date>,
    /// Administrative sex.
    pub sex: Option<Sex>,
    /// Where they live.
    pub address: Address,
    /// A number to reach them on.
    pub phone: Option<String>,
    /// Present only when the sender says they have died. Its absence is not a claim.
    pub death: Option<Death>,
}

/// Where somebody lives, as much of it as was sent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Address {
    /// Street and number.
    pub line1: Option<String>,
    /// Town.
    pub city: Option<String>,
    /// State or province.
    pub state: Option<String>,
    /// Postal code.
    pub postal_code: Option<String>,
    /// Country.
    pub country: Option<String>,
}

/// That a patient has died, and when if that is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Death {
    /// When.
    pub at: Option<Timestamp>,
}

/// Somebody a message names by their number, their name, or both.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Provider {
    /// The number a receiver matches on.
    pub id: Option<String>,
    /// Family name.
    pub name: Option<String>,
}

/// The visit a message is about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Visit {
    /// The practice's visit number, which is what a downstream system reconciles on.
    pub visit_number: String,
    /// `I` inpatient, `O` outpatient, `E` emergency, `P` preadmit, `R` recurring.
    pub patient_class: String,
    /// Where in the building.
    pub location: Option<String>,
    /// Who is looking after them.
    pub attending_provider: Provider,
    /// When it began.
    pub admitted_at: Option<Timestamp>,
    /// When it ended.
    pub discharged_at: Option<Timestamp>,
}

/// A code from a named system.
///
/// A sender with no code for something sends only its name, so the code can be empty. Everything can,
/// when a field that has to be there was not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodedValue {
    /// The code.
    pub code: String,
    /// What a person calls it.
    pub display: Option<String>,
    /// `LN` for LOINC, `SCT` for SNOMED, `CVX` for vaccines, and so on.
    pub system: Option<String>,
}

/// ADT: something happened to a patient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdtMessage {
    /// Who sent it.
    pub header: MessageHeader,
    /// What happened.
    pub event: AdtEvent,
    /// When it happened, which is not when the message was sent.
    pub occurred_at: Option<Timestamp>,
    /// To whom.
    pub patient: Patient,
    /// During which visit.
    pub visit: Option<Visit>,
}

/// ORU: results came back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OruMessage {
    /// Who sent it.
    pub header: MessageHeader,
    /// Whose results they are.
    pub patient: Patient,
    /// The visit they were ordered in.
    pub visit: Option<Visit>,
    /// Each order, with its results.
    pub orders: Vec<ObservationRequest>,
}

/// One order in an ORU, and what came back for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObservationRequest {
    /// The order number given by whoever placed it.
    pub placer_order_number: String,
    /// The order number given by whoever carried it out.
    pub filler_order_number: Option<String>,
    /// What was ordered.
    pub service: CodedValue,
    /// When it was ordered.
    pub requested_at: Option<Timestamp>,
    /// When the specimen was taken.
    pub observed_at: Option<Timestamp>,
    /// Who ordered it.
    pub ordering_provider: Provider,
    /// What came back.
    pub results: Vec<ObservationResult>,
}

/// One result.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObservationResult {
    /// `NM` numeric, `ST` string, `TX` text, `CE` coded, and the rest.
    pub value_type: String,
    /// What was measured.
    pub identifier: CodedValue,
    /// The value, as text.
    pub value: String,
    /// What it is measured in.
    pub units: Option<String>,
    /// What is normal, as the laboratory wrote it.
    pub reference_range: Option<String>,
    /// `N`, `H`, `L`, `A`, `AA`, and the rest of that vocabulary.
    pub abnormal_flag: Option<String>,
    /// `F` final, `P` preliminary, `C` corrected.
    pub status: String,
    /// When it was measured.
    pub observed_at: Option<Timestamp>,
    /// What the laboratory wrote about this result.
    pub notes: Vec<String>,
}

/// ORM: orders went out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrmMessage {
    /// Who sent it.
    pub header: MessageHeader,
    /// Whose orders they are.
    pub patient: Patient,
    /// The visit they were ordered in.
    pub visit: Option<Visit>,
    /// Each order.
    pub orders: Vec<OrmOrder>,
}

/// One order in an ORM.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrmOrder {
    /// The order number given by whoever placed it.
    pub placer_order_number: String,
    /// The order number given by whoever will carry it out.
    pub filler_order_number: Option<String>,
    /// `NW` new, `CA` cancel, `XO` change, `OK` accepted.
    pub order_control: String,
    /// What is ordered.
    pub service: CodedValue,
    /// When it was ordered.
    pub requested_at: Option<Timestamp>,
    /// Who ordered it.
    pub ordering_provider: Provider,
    /// `R` routine, `A` as soon as possible, `S` immediately.
    pub priority: Option<String>,
    /// Instructions for whoever carries it out.
    pub notes: Vec<String>,
}

/// VXU: doses were given, or were not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VxuMessage {
    /// Who sent it.
    pub header: MessageHeader,
    /// Whose doses they are.
    pub patient: Patient,
    /// Each dose.
    pub immunisations: Vec<Immunisation>,
}

/// One dose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Immunisation {
    /// The sender's own identifier for it, which no other dose in its records has. A registry files
    /// the dose under this, and a later correction finds it again by this. A dose that was not given
    /// is not filed, and is sent without one.
    pub id: Option<String>,
    /// Which vaccine.
    pub vaccine: CodedValue,
    /// When it was given, or when it was recorded that it was not.
    ///
    /// A registry files it under the day that is written, and is told to pay no heed to an offset. An
    /// instant is written in UTC, where an evening in the Americas is already the next day. A
    /// [`Timestamp::Date`] is the day it says.
    pub administered_at: Option<Timestamp>,
    /// How much, when that was recorded. It is not sent for a dose that was not given.
    pub amount: Option<String>,
    /// What the amount is measured in, by its UCUM code, such as `mL`.
    pub units: Option<String>,
    /// The lot printed on the vial.
    pub lot_number: Option<String>,
    /// The day until which that lot is good.
    pub lot_expires: Option<Date>,
    /// Who made it.
    pub manufacturer: Option<CodedValue>,
    /// How it was given, such as into a muscle.
    pub route: Option<CodedValue>,
    /// Where on the body. It is sent only along with a route, without which a registry reads neither.
    pub site: Option<CodedValue>,
    /// What became of it.
    pub completion: Completion,
    /// Why it was refused. It is sent only for a dose that was.
    pub refusal: Option<CodedValue>,
    /// Whether it was reported by mistake. A registry deletes what it has under this `id` then.
    pub withdrawn: bool,
    /// Who gave it.
    pub administering_provider: Provider,
}

/// The answer to a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acknowledgement {
    /// Who is answering.
    pub header: MessageHeader,
    /// The event of the message it answers, such as `V04`.
    pub event: String,
    /// What became of that message.
    pub code: AcknowledgementCode,
    /// The control id of that message.
    pub control_id: String,
    /// Why, for a person. Each reason has a line to itself.
    pub text: Option<String>,
}
