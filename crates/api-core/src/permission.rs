//! What somebody may do, and which role may do what.
//!
//! There is one permission for looking at each kind of record and one for changing it. They follow the
//! records and not the screens: a permission to "open the billing screen" would have to be thought
//! over again the first time a charge appears anywhere else.
//!
//! Permissions follow from the roles in the token. The rows of `Role` and `RoleAssignment` are kept
//! for the day that decides otherwise, and [`ROLES_ARE_NOT_ENFORCED`] says so wherever they are
//! published.

use std::{collections::BTreeSet, fmt};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use Permission as P;

/// One thing that somebody may do.
#[derive(
    Clone, Copy, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize,
)]
pub enum Permission {
    /// Look at patients.
    #[serde(rename = "patient.read")]
    PatientRead,
    /// Register patients and change what is known about them.
    #[serde(rename = "patient.write")]
    PatientWrite,
    /// Open the chart of somebody one does not look after, in an emergency.
    ///
    /// It is not part of reading charts, because whoever may read some could then help themselves to
    /// all of them, and only the audit trail would know. Nor does its name end in `.read`, so nobody
    /// who may only look at things can decide what they may look at.
    #[serde(rename = "patient.breakGlass")]
    PatientBreakGlass,
    /// Look at the diary.
    #[serde(rename = "appointment.read")]
    AppointmentRead,
    /// Book, move and cancel.
    #[serde(rename = "appointment.write")]
    AppointmentWrite,
    /// Get into a video visit.
    ///
    /// Whoever writes the bills needs the diary and has no reason to be in the consultation. The front
    /// desk does: it lets people in from the waiting room.
    #[serde(rename = "telehealth.join")]
    TelehealthJoin,
    /// Look at visits, notes, problems, medicines and whatever else belongs to care.
    #[serde(rename = "encounter.read")]
    EncounterRead,
    /// Write them.
    #[serde(rename = "encounter.write")]
    EncounterWrite,
    /// Look at documents.
    #[serde(rename = "document.read")]
    DocumentRead,
    /// File documents.
    #[serde(rename = "document.write")]
    DocumentWrite,
    /// Look at orders and prescriptions.
    #[serde(rename = "order.read")]
    OrderRead,
    /// Order and prescribe.
    #[serde(rename = "order.write")]
    OrderWrite,
    /// Look at results.
    #[serde(rename = "result.read")]
    ResultRead,
    /// File and review results.
    #[serde(rename = "result.write")]
    ResultWrite,
    /// Read messages.
    #[serde(rename = "message.read")]
    MessageRead,
    /// Write messages.
    #[serde(rename = "message.write")]
    MessageWrite,
    /// Look at insurance.
    #[serde(rename = "coverage.read")]
    CoverageRead,
    /// Record insurance.
    #[serde(rename = "coverage.write")]
    CoverageWrite,
    /// Look at what is charged.
    #[serde(rename = "charge.read")]
    ChargeRead,
    /// Charge.
    #[serde(rename = "charge.write")]
    ChargeWrite,
    /// Look at claims.
    #[serde(rename = "claim.read")]
    ClaimRead,
    /// Assemble claims and move them along.
    #[serde(rename = "claim.write")]
    ClaimWrite,
    /// Look at payments, remittances and statements.
    #[serde(rename = "payment.read")]
    PaymentRead,
    /// Record them.
    #[serde(rename = "payment.write")]
    PaymentWrite,
    /// Look at tasks.
    #[serde(rename = "task.read")]
    TaskRead,
    /// Give, take and finish tasks.
    #[serde(rename = "task.write")]
    TaskWrite,
    /// Look at forms and at what was filled in.
    #[serde(rename = "form.read")]
    FormRead,
    /// Write forms and fill them in.
    #[serde(rename = "form.write")]
    FormWrite,
    /// Look at who works here.
    #[serde(rename = "user.read")]
    UserRead,
    /// Change who works here.
    #[serde(rename = "user.write")]
    UserWrite,
    /// Look at roles.
    #[serde(rename = "role.read")]
    RoleRead,
    /// Change roles and who has which.
    #[serde(rename = "role.write")]
    RoleWrite,
    /// Look at the sites.
    #[serde(rename = "facility.read")]
    FacilityRead,
    /// Change the sites.
    #[serde(rename = "facility.write")]
    FacilityWrite,
    /// Look up codes.
    #[serde(rename = "terminology.read")]
    TerminologyRead,
    /// Load codes.
    #[serde(rename = "terminology.write")]
    TerminologyWrite,
    /// Look at the stock and everything that was booked in it.
    #[serde(rename = "inventory.read")]
    InventoryRead,
    /// Book deliveries in, hand out, administer, and discard what is left of a drawn vial.
    ///
    /// Not part of ordering: whoever puts a box on a shelf would otherwise be able to prescribe.
    #[serde(rename = "inventory.write")]
    InventoryWrite,
    /// Bring the books into line with what was counted.
    ///
    /// Not part of booking: a stock ledger can be relied on because the person who hands out is not the
    /// one who reconciles the difference away.
    #[serde(rename = "inventory.adjust")]
    InventoryAdjust,
    /// Read the audit trail. That is itself written down.
    #[serde(rename = "audit.read")]
    AuditRead,
    /// See the rows of every site, not only of those that were granted.
    #[serde(rename = "facility.all")]
    FacilityAll,
}

impl Permission {
    /// All of them.
    pub const ALL: [Self; 41] = [
        Self::PatientRead,
        Self::PatientWrite,
        Self::PatientBreakGlass,
        Self::AppointmentRead,
        Self::AppointmentWrite,
        Self::TelehealthJoin,
        Self::EncounterRead,
        Self::EncounterWrite,
        Self::DocumentRead,
        Self::DocumentWrite,
        Self::OrderRead,
        Self::OrderWrite,
        Self::ResultRead,
        Self::ResultWrite,
        Self::MessageRead,
        Self::MessageWrite,
        Self::CoverageRead,
        Self::CoverageWrite,
        Self::ChargeRead,
        Self::ChargeWrite,
        Self::ClaimRead,
        Self::ClaimWrite,
        Self::PaymentRead,
        Self::PaymentWrite,
        Self::TaskRead,
        Self::TaskWrite,
        Self::FormRead,
        Self::FormWrite,
        Self::UserRead,
        Self::UserWrite,
        Self::RoleRead,
        Self::RoleWrite,
        Self::FacilityRead,
        Self::FacilityWrite,
        Self::TerminologyRead,
        Self::TerminologyWrite,
        Self::InventoryRead,
        Self::InventoryWrite,
        Self::InventoryAdjust,
        Self::AuditRead,
        Self::FacilityAll,
    ];

    /// The name it has in answers, in the audit trail and in the published document.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::PatientRead => "patient.read",
            Self::PatientWrite => "patient.write",
            Self::PatientBreakGlass => "patient.breakGlass",
            Self::AppointmentRead => "appointment.read",
            Self::AppointmentWrite => "appointment.write",
            Self::TelehealthJoin => "telehealth.join",
            Self::EncounterRead => "encounter.read",
            Self::EncounterWrite => "encounter.write",
            Self::DocumentRead => "document.read",
            Self::DocumentWrite => "document.write",
            Self::OrderRead => "order.read",
            Self::OrderWrite => "order.write",
            Self::ResultRead => "result.read",
            Self::ResultWrite => "result.write",
            Self::MessageRead => "message.read",
            Self::MessageWrite => "message.write",
            Self::CoverageRead => "coverage.read",
            Self::CoverageWrite => "coverage.write",
            Self::ChargeRead => "charge.read",
            Self::ChargeWrite => "charge.write",
            Self::ClaimRead => "claim.read",
            Self::ClaimWrite => "claim.write",
            Self::PaymentRead => "payment.read",
            Self::PaymentWrite => "payment.write",
            Self::TaskRead => "task.read",
            Self::TaskWrite => "task.write",
            Self::FormRead => "form.read",
            Self::FormWrite => "form.write",
            Self::UserRead => "user.read",
            Self::UserWrite => "user.write",
            Self::RoleRead => "role.read",
            Self::RoleWrite => "role.write",
            Self::FacilityRead => "facility.read",
            Self::FacilityWrite => "facility.write",
            Self::TerminologyRead => "terminology.read",
            Self::TerminologyWrite => "terminology.write",
            Self::InventoryRead => "inventory.read",
            Self::InventoryWrite => "inventory.write",
            Self::InventoryAdjust => "inventory.adjust",
            Self::AuditRead => "audit.read",
            Self::FacilityAll => "facility.all",
        }
    }
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The roles there are.
pub const ROLES: [&str; 8] = [
    "admin",
    "clinician",
    "front-desk",
    "biller",
    "patient-portal",
    "stock-keeper",
    "auditor",
    "read-only",
];

const CLINICIAN: [P; 28] = [
    P::PatientRead,
    P::PatientWrite,
    P::PatientBreakGlass,
    P::AppointmentRead,
    P::AppointmentWrite,
    P::TelehealthJoin,
    P::EncounterRead,
    P::EncounterWrite,
    P::DocumentRead,
    P::DocumentWrite,
    P::OrderRead,
    P::OrderWrite,
    P::ResultRead,
    P::ResultWrite,
    P::MessageRead,
    P::MessageWrite,
    P::CoverageRead,
    P::ChargeRead,
    P::ChargeWrite,
    P::TaskRead,
    P::TaskWrite,
    P::FormRead,
    P::FormWrite,
    P::UserRead,
    P::FacilityRead,
    P::TerminologyRead,
    P::InventoryRead,
    P::InventoryWrite,
];

/// They meet the collapse in the waiting room before any clinician does, so they may declare an
/// emergency.
const FRONT_DESK: [P; 21] = [
    P::PatientRead,
    P::PatientWrite,
    P::PatientBreakGlass,
    P::AppointmentRead,
    P::AppointmentWrite,
    P::TelehealthJoin,
    P::EncounterRead,
    P::DocumentRead,
    P::DocumentWrite,
    P::MessageRead,
    P::MessageWrite,
    P::CoverageRead,
    P::CoverageWrite,
    P::TaskRead,
    P::TaskWrite,
    P::FormRead,
    P::PaymentRead,
    P::UserRead,
    P::FacilityRead,
    P::TerminologyRead,
    P::InventoryRead,
];

const BILLER: [P; 17] = [
    P::PatientRead,
    P::AppointmentRead,
    P::EncounterRead,
    P::DocumentRead,
    P::CoverageRead,
    P::CoverageWrite,
    P::ChargeRead,
    P::ChargeWrite,
    P::ClaimRead,
    P::ClaimWrite,
    P::PaymentRead,
    P::PaymentWrite,
    P::TaskRead,
    P::TaskWrite,
    P::UserRead,
    P::FacilityRead,
    P::TerminologyRead,
];

/// It looks like a small role at the practice. What makes it safe is not this list but the one chart
/// that the token is confined to.
const PATIENT_PORTAL: [P; 12] = [
    P::PatientRead,
    P::AppointmentRead,
    P::AppointmentWrite,
    P::EncounterRead,
    P::DocumentRead,
    P::ResultRead,
    P::MessageRead,
    P::MessageWrite,
    P::CoverageRead,
    P::FormRead,
    P::FormWrite,
    P::PaymentRead,
];

/// Without this role only an administrator could count the shelves.
const STOCK_KEEPER: [P; 4] = [
    P::InventoryRead,
    P::InventoryWrite,
    P::InventoryAdjust,
    P::FacilityRead,
];

/// Without this role only an administrator could read the audit trail. It does not include every
/// site, so somebody can review a single one.
const AUDITOR: [P; 2] = [P::AuditRead, P::FacilityRead];

/// What these roles together let somebody do.
///
/// A role that nobody knows lets them do nothing. A practice that renames one loses what it allowed,
/// which shows in the refusals, and nobody is locked out of everything else.
#[must_use]
pub fn of_roles<S: AsRef<str>>(roles: &[S]) -> BTreeSet<Permission> {
    // Reading the audit trail says who opened which chart and when. That is supervising the practice
    // and not looking at a record, so it is not something that somebody who may read everything gets
    // along with the rest.
    let reads = |p: &P| p.name().ends_with(".read") && *p != P::AuditRead;
    let of = |role: &S| match role.as_ref() {
        "admin" => P::ALL.to_vec(),
        "clinician" => CLINICIAN.to_vec(),
        "front-desk" => FRONT_DESK.to_vec(),
        "biller" => BILLER.to_vec(),
        "patient-portal" => PATIENT_PORTAL.to_vec(),
        "stock-keeper" => STOCK_KEEPER.to_vec(),
        "auditor" => AUDITOR.to_vec(),
        "read-only" => P::ALL.into_iter().filter(reads).collect(),
        _ => Vec::new(),
    };
    roles.iter().flat_map(of).collect()
}

/// What every description of a role, or of somebody having one, has to say.
///
/// Whoever writes such a row would otherwise believe that they changed what somebody may do.
pub const ROLES_ARE_NOT_ENFORCED: &str = "Authorisation is resolved from the roles on the caller's \
    token, not from these rows: recording a grant here does not change what any user may do. The \
    tenant role model is stored and not yet enforced.";
