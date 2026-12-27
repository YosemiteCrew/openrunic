//! The rows, one struct for each table and one enum for each closed list of values.
//!
//! What holds for all of them, unless the comment on one says otherwise:
//!
//! - **`id`** is a version 7 UUID made here and not by the database, unless it was a migration that
//!   added the row. Those are ordered by time, so a table grows at one end and sorting by `id` is
//!   roughly sorting by age.
//! - **`tenant_id`** is the practice the row belongs to. Deleting a practice deletes them all.
//! - **`created_at` and `updated_at`** are on every table, the ones that are only added to included.
//! - **Money is whole cents.** Amounts that really have fractions, such as a laboratory value or a
//!   dispensed quantity, have a fixed number of decimals in the database.
//! - **Nothing clinical is deleted.** A mistake is corrected by a change of status and an entry in
//!   the audit log.
//! - **An enum is a list that is closed**, by us or by a frozen HL7 or FHIR value set. A code from a
//!   terminology that somebody else keeps, such as ICD-10-CM, CPT, LOINC or SNOMED CT, is text next
//!   to the name of its system. Terminologies are brought by whoever runs this, so the tables never
//!   depend on one.
//! - **Who did something is an id without a foreign key.** A signature has to outlast the account
//!   that gave it.
//!
//! A row is read from the JSON that Postgres makes of it, so a field has the name and the kind of
//! its column. A test compares the two for every table.

#![allow(
    missing_docs,
    reason = "a column whose name says what it holds has nothing to add"
)]

use serde::{Deserialize, Deserializer, de::DeserializeOwned};

pub mod care;
pub mod clinical;
pub mod financial;
pub mod forms;
pub mod inbox;
pub mod orders;
pub mod practice;
pub mod records;
pub mod registration;
pub mod scheduling;
pub mod stock;

/// A row of one table.
pub trait Table: DeserializeOwned {
    /// What the table is called.
    const NAME: &'static str;
    /// The column that says which practice a row belongs to.
    const PRACTICE: &'static str = "tenantId";
}

/// The columns, each after its table, that get the time at which a row is written when nothing is said
/// about them. On every table, `createdAt` and `updatedAt` do so too.
pub const STAMPED: [(&str, &str); 19] = [
    ("AllergyIntolerance", "recordedAt"),
    ("AppointmentStatusHistory", "occurredAt"),
    ("AuditEvent", "occurredAt"),
    ("BreakGlassGrant", "grantedAt"),
    ("ClaimStatusHistory", "occurredAt"),
    ("Condition", "recordedAt"),
    ("ConsentGrant", "effectiveFrom"),
    ("DiagnosticReport", "issuedAt"),
    ("Document", "receivedAt"),
    ("FormSubmission", "effectiveAt"),
    ("MedicationRequest", "writtenAt"),
    ("MedicationStatement", "reportedAt"),
    ("Message", "sentAt"),
    ("Payment", "receivedAt"),
    ("PaymentAllocation", "appliedAt"),
    ("Procedure", "recordedAt"),
    ("Remittance", "receivedAt"),
    ("ServiceRequest", "requestedAt"),
    ("Statement", "generatedAt"),
];

/// Reads a list. One that was never filled in is stored as nothing at all, and is an empty list.
fn list<'de, D: Deserializer<'de>, T: Deserialize<'de>>(column: D) -> Result<Vec<T>, D::Error> {
    Ok(Option::deserialize(column)?.unwrap_or_default())
}

/// A practice belongs to itself.
impl Table for practice::Organisation {
    const NAME: &'static str = "Organisation";
    const PRACTICE: &'static str = "id";
}

/// Names each table after the struct that describes its rows.
macro_rules! tables {
    ($($module:ident: $($row:ident),+;)+) => {
        $($(impl Table for $module::$row {
            const NAME: &'static str = stringify!($row);
        })+)+
    };
}

tables! {
    care: CarePlan, CareTeam, CareTeamParticipant, Device, Goal;
    clinical: AllergyIntolerance, ClinicalNote, Condition, Encounter, Immunization, MedicationRequest, MedicationStatement, NoteAddendum, Observation, PrescriptionFill, Procedure;
    financial: ChargeItem, Claim, ClaimLine, ClaimStatusHistory, Payment, PaymentAllocation, Remittance, RemittanceLine, Statement;
    forms: FormDefinition, FormPromotedValue, FormSubmission;
    inbox: Message, MessageThread, Task;
    orders: DiagnosticReport, ImagingStudy, Referral, ResultObservation, ServiceRequest, Specimen;
    practice: Facility, Permission, Role, RoleAssignment, RolePermission, User, UserFacility;
    records: AuditEvent, BreakGlassGrant, ConsentGrant, TerminologyCode, ValueSet;
    registration: Coverage, Document, Patient, PatientIdentifier, Payer, RelatedPerson;
    scheduling: Appointment, AppointmentStatusHistory, TelehealthVisit;
    stock: StockItem, StockLot, StockLotStatusChange, StockMovement, StockPosting;
}
