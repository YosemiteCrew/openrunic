//! The claim codec.
//!
//! A pure, IO-free ASC X12 5010 codec covering the transactions a practice actually exchanges: 837P
//! out, 835 back, 277 and 999 to drive the claim lifecycle, 270 and 271 for the eligibility check
//! that prevents claims rather than fixing them, and 278 for prior authorisation. It reads and
//! writes strings. It opens no sockets, touches no database and reads no clock, which is what makes
//! every behaviour in it reproducible from a golden file.
//!
//! The crate is two layers, and the separation is load-bearing:
//!
//! - The envelope layer (this module's own types) knows about ISA, GS and ST, delimiters, control
//!   numbers and the three self-check counts. It knows nothing about claims.
//! - The transaction modules know about claims, remittances and benefits. They only ever see
//!   already-reconciled segment lists and they never write an envelope.
//!
//! An envelope bug therefore cannot corrupt mapping logic, and a mapping bug cannot produce a
//! structurally invalid document.

pub mod acknowledgement;
pub mod authorisation;
pub mod claim;
pub mod claim_status;
pub mod eligibility;
pub mod remittance;

mod delimiters;
mod domain;
mod error;
mod format;
mod reader;
mod segment;
mod writer;

pub use delimiters::{Delimiters, ISA_SEGMENT_LENGTH};
pub use domain::{
    Adjustment, AdjustmentDetail, AdministrativeGender, ClaimFrequency, Gender, NamedParty,
    PayerResponsibility, PersonName, PostalAddress, ServiceDates, SubscriberRelationship,
};
pub use error::{EnvelopeLevel, Error, Location};
pub use format::{Cents, format_amount, parse_amount, parse_date, parse_number};
pub use reader::{ControlNumberEcho, FunctionalGroup, Interchange, Transaction, read_interchange};
pub use segment::{Element, Segment, read_segments, write_segment};
pub use writer::{
    ControlNumbers, EnvelopeOptions, FunctionalGroupDraft, InterchangeDraft, TradingPartner,
    TransactionDraft, UsageIndicator, write_interchange,
};
