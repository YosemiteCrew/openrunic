//! HL7 v2, in the four message types a practice's interfaces actually carry.
//!
//! ADT tells this practice a patient was registered, admitted, discharged or updated. ORU brings a
//! result back from a laboratory. ORM sends an order out. VXU reports an immunisation to a registry.
//! Every one of them is answered with an acknowledgement, because an interface that accepts silently
//! is one where a laboratory believes a result was filed that never was.
//!
//! Each type has a `decode` and an `encode`. A message this crate does not model can still be read,
//! looked at and written back unchanged, as a [`Message`].
//!
//! What each partner requires - which fields they populate, which identifiers they match on - is
//! configuration and lives with the interface rather than here.

mod domain;
mod encoding;
mod error;
mod message;
mod messages;
mod segments;
mod time;

pub use domain::{
    Acknowledgement, AcknowledgementCode, Address, AdtEvent, AdtMessage, CodedValue, Completion,
    Death, Immunisation, MessageHeader, ObservationRequest, ObservationResult, OrmMessage,
    OrmOrder, OruMessage, Patient, ProcessingId, Provider, Sex, Visit, VxuMessage,
};
pub use encoding::Delimiters;
pub use error::Error;
pub use message::{Message, Segment};
pub use time::Timestamp;
