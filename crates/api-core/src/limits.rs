//! How far each table is within reach, and what its entries in the audit trail say.
//!
//! This is the one list of it. A table that is not here cannot be read or written by a route at all,
//! and a route has no way to say anything else about one that is.
//!
//! A new table needs an answer to four questions. Whose is a row: one patient's, everybody's who may
//! use the route, or only the staff's? Does it belong to a site? May the patient whose it is see every
//! one of them? And what does the audit trail say about it beyond which fields changed?

use openrunic_database::{
    Filter,
    tables::{
        Table,
        care::{CarePlan, CareTeam, CareTeamParticipant, Device, Goal},
        clinical::{
            AllergyIntolerance, ClinicalNote, Condition, Encounter, Immunization,
            MedicationRequest, MedicationStatement, NoteAddendum, NoteState, Observation,
            ObservationStatus, PrescriptionFill, Procedure,
        },
        financial::{
            ChargeItem, Claim, ClaimLine, ClaimStatusHistory, Payment, PaymentAllocation,
            Remittance, RemittanceLine, Statement, StatementStatus,
        },
        forms::{FormDefinition, FormPromotedValue, FormSubmission},
        inbox::{Message, MessageThread, Task, ThreadKind},
        orders::{
            DiagnosticReport, DiagnosticReportStatus, ImagingStudy, Referral, ResultObservation,
            ServiceRequest, Specimen,
        },
        practice::{
            Facility, Organisation, Permission, Role, RoleAssignment, RolePermission, User,
            UserFacility,
        },
        records::{BreakGlassGrant, ConsentGrant, TerminologyCode, ValueSet},
        registration::{
            Coverage, Document, DocumentStatus, Patient, PatientIdentifier, Payer, RelatedPerson,
            SensitivityClass,
        },
        scheduling::{Appointment, AppointmentStatusHistory, TelehealthVisit},
        stock::{StockItem, StockLot, StockLotStatusChange, StockMovement, StockPosting},
    },
};
use serde::Serialize;
use serde_json::{Value, json};

/// Whose a row is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chart {
    /// It is the patient.
    Itself,
    /// It belongs to the chart of the patient that this column names. A row that names nobody belongs
    /// to no chart.
    Of(&'static str),
    /// It has no patient of its own and belongs where the appointment belongs that this column names: to
    /// its patient, and to its site.
    OfAppointment(&'static str),
    /// It belongs to the practice, and somebody who may only see their own chart may see it too.
    Shared,
    /// It belongs to the practice, and somebody who may only see their own chart sees none of it.
    Staff,
}

/// Which site a row belongs to. One that names none is there for all of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Site {
    /// Rows of this table belong to no site.
    None,
    /// It happened at the site this column names, and nobody without a grant for that site sees it.
    At(&'static str),
    /// This column names the site that registered it. Lists stay with the sites of whoever asks. But somebody registered
    /// at one is often standing in front of another, so whoever names the ones they want by their `id` finds them
    /// anywhere, as long as they have a reason to open the chart, or the account when it is about names only. A record
    /// number is something to search for, like a name, and such a search stays with the sites.
    RegisteredAt(&'static str),
}

impl Site {
    /// The column that names it.
    #[must_use]
    pub const fn column(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::At(column) | Self::RegisteredAt(column) => Some(column),
        }
    }
}

/// What there is to know about a table before anybody may reach it.
pub struct Limits<T> {
    /// What one row is called, as in "No such appointment."
    pub one: &'static str,
    /// What its entries in the audit trail are called, as in `appointment.updated`.
    pub action: &'static str,
    /// Whose a row is.
    pub chart: Chart,
    /// Whether it is about what a patient owes and who pays it. A visit is a reason to open a chart for a year. A bill can
    /// still be paid after that, and an insurer can still ask, so it is a reason to open an account for good.
    pub is_account: bool,
    /// Which site it belongs to.
    pub site: Site,
    /// The columns that may name a row in the chart of another patient. In every other one that is a mistake, and
    /// it is refused as if there was no such row.
    pub elsewhere: &'static [&'static str],
    /// Which rows of their own chart a patient may see. The others are not finished yet, or are for the practice to
    /// talk about first. It holds for every way to them: the portal, its assistant, and a program the patient uses.
    pub for_patients: fn(Filter) -> Filter,
    /// What to say when there is one like it already. `{mrn}` stands for that field of the new row.
    pub taken: Option<&'static str>,
    /// What an entry about a row says besides the names of its fields, given the row and what it was
    /// before.
    pub noted: fn(&T, Option<&T>) -> Value,
}

impl<T> Limits<T> {
    /// Rows that belong to the chart of the patient whom `patientId` names.
    #[must_use]
    pub const fn of_a_patient(one: &'static str, action: &'static str) -> Self {
        Self {
            one,
            action,
            chart: Chart::Of("patientId"),
            is_account: false,
            site: Site::None,
            elsewhere: &[],
            for_patients: |filter| filter,
            taken: None,
            noted: |_, _| json!({}),
        }
    }

    /// Rows about what the patient whom `patientId` names owes, and who pays it.
    #[must_use]
    pub const fn of_an_account(one: &'static str, action: &'static str) -> Self {
        Self {
            is_account: true,
            ..Self::of_a_patient(one, action)
        }
    }

    /// Rows of the practice that a patient in the portal may see as well.
    #[must_use]
    pub const fn shared(one: &'static str, action: &'static str) -> Self {
        Self {
            chart: Chart::Shared,
            ..Self::of_a_patient(one, action)
        }
    }

    /// Rows of the practice that only its staff may see.
    #[must_use]
    pub const fn for_staff(one: &'static str, action: &'static str) -> Self {
        Self {
            chart: Chart::Staff,
            ..Self::of_a_patient(one, action)
        }
    }
}

/// A table that a route can reach, with how far.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be reached by itself",
    label = "its rows belong to rows of another table, or nobody has said how far it is within reach",
    note = "read the row it belongs to and ask for its parts with `caller.parts`; see `PartOf` in \
            crates/api-core/src/limits.rs"
)]
pub trait Kept: Table + Serialize + Send + Sync {
    /// How far it is within reach.
    const LIMITS: Limits<Self>;
}

/// A table whose rows belong to rows of another one: the lines of a claim.
///
/// Whoever may see the claim may see its lines, and nobody can ask for lines without a claim.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a part of `{Whole}`",
    note = "what belongs to what is written down in crates/api-core/src/limits.rs"
)]
pub trait PartOf<Whole: Kept>: Table + Serialize + Send + Sync {
    /// The column that names the row it belongs to.
    const COLUMN: &str;

    /// Columns that say the same in both. They are filled in from the row it belongs to, so the result
    /// of one patient cannot end up in the report of another.
    const COMMON: &[&str] = &[];

    /// What an entry in the audit trail is called that one of them has to itself, as in
    /// `note.addendum.created`.
    ///
    /// Only what is added later to something that is there already has one, such as the correction of a
    /// signed note. The entry about a new claim covers its lines.
    const ACTION: Option<&str> = None;

    /// What a request calls the list with these, when what stands in them can name something that is not there. The complaint
    /// about it then says which of them it is about, as in `lines.2.chargeItemId`.
    const LIST: Option<&str> = None;

    /// Which of them a patient may see, when they may see what these belong to. One that is [`Kept`] as well says the
    /// same as it does there.
    const FOR_PATIENTS: fn(Filter) -> Filter = |filter| filter;
}

/// A table with rows that rows of another one name, and that belong to what those say: the product and the
/// lot of a line in the stock ledger, and the line of a claim that a part of a payment is for.
///
/// What the practice has on its shelves is for its staff, and a lot belongs to a site. But whoever may see
/// that a medicine was handed to a patient may see which one it was, or a recall never reaches them.
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not belong to what a `{Row}` says",
    note = "what does is written down in crates/api-core/src/limits.rs"
)]
pub trait NamedBy<Row>: Table + Serialize + Send + Sync {
    /// The column of the other table that names it.
    const COLUMN: &str;
}

/// The status and more when a row is new, and from where to where when it moved.
fn status<S: PartialEq + Serialize>(now: S, before: Option<S>, when_new: Value) -> Value {
    match before {
        None => with(json!({ "status": now }), when_new),
        Some(before) if before == now => json!({}),
        Some(before) => json!({ "statusFrom": before, "statusTo": now }),
    }
}

/// Both objects as one.
fn with(mut first: Value, second: Value) -> Value {
    if let (Value::Object(first), Value::Object(second)) = (&mut first, second) {
        first.extend(second);
    }
    first
}

// Registration and scheduling.

impl Kept for Patient {
    const LIMITS: Limits<Self> = Limits {
        chart: Chart::Itself,
        site: Site::RegisteredAt("primaryFacilityId"),
        taken: Some("A patient with MRN {mrn} already exists."),
        noted: |row, _| json!({ "mrn": row.mrn }),
        ..Limits::of_a_patient("patient", "patient")
    };
}

impl PartOf<Patient> for PatientIdentifier {
    const COLUMN: &str = "patientId";
}

impl PartOf<Patient> for ConsentGrant {
    const COLUMN: &str = "patientId";
}

impl Kept for RelatedPerson {
    const LIMITS: Limits<Self> = Limits::of_a_patient("related person", "relatedPerson");
}

impl Kept for BreakGlassGrant {
    const LIMITS: Limits<Self> = Limits {
        noted: |row, _| json!({ "reason": row.reason, "grantedAt": row.granted_at, "expiresAt": row.expires_at }),
        ..Limits::of_a_patient("break-glass grant", "breakGlass")
    };
}

impl Kept for Appointment {
    const LIMITS: Limits<Self> = Limits {
        site: Site::At("facilityId"),
        noted: |row, before| {
            let start = json!({ "start": row.start });
            status(row.status, before.map(|before| before.status), start)
        },
        ..Limits::of_a_patient("appointment", "appointment")
    };
}

impl PartOf<Appointment> for AppointmentStatusHistory {
    const COLUMN: &str = "appointmentId";
}

impl Kept for TelehealthVisit {
    const LIMITS: Limits<Self> = Limits {
        chart: Chart::OfAppointment("appointmentId"),
        noted: |row, before| {
            let room = json!({ "roomRef": row.room_ref });
            status(row.status, before.map(|before| before.status), room)
        },
        ..Limits::of_a_patient("telehealth visit", "appointment")
    };
}

// Clinical.

impl Kept for Encounter {
    const LIMITS: Limits<Self> = Limits {
        site: Site::At("facilityId"),
        taken: Some("This appointment has a visit already."),
        noted: |row, before| match before {
            Some(before) if before.signed_at.is_none() && row.signed_at.is_some() => {
                json!({ "signed": true })
            }
            _ => {
                let class = json!({ "class": row.class });
                status(row.status, before.map(|before| before.status), class)
            }
        },
        ..Limits::of_a_patient("encounter", "encounter")
    };
}

impl Kept for ClinicalNote {
    const LIMITS: Limits<Self> = Limits {
        for_patients: |filter| filter.is_one_of("state", [NoteState::Signed, NoteState::Amended]),
        noted: |row, before| match before {
            None => json!({ "state": row.state }),
            Some(before) if before.state == row.state => json!({}),
            Some(before) => json!({ "stateFrom": before.state, "stateTo": row.state }),
        },
        ..Limits::of_a_patient("clinical note", "note")
    };
}

impl PartOf<ClinicalNote> for NoteAddendum {
    const COLUMN: &str = "noteId";
    const ACTION: Option<&str> = Some("note.addendum");
}

impl Kept for Condition {
    const LIMITS: Limits<Self> = Limits::of_a_patient("problem", "condition");
}

impl Kept for Procedure {
    const LIMITS: Limits<Self> = Limits::of_a_patient("procedure", "procedure");
}

impl Kept for MedicationStatement {
    const LIMITS: Limits<Self> =
        Limits::of_a_patient("medication statement", "medication.statement");
}

impl Kept for MedicationRequest {
    const LIMITS: Limits<Self> = Limits {
        noted: |row, before| {
            let intent = json!({ "intent": row.intent });
            status(row.status, before.map(|before| before.status), intent)
        },
        ..Limits::of_a_patient("prescription", "medication.request")
    };
}

impl Kept for PrescriptionFill {
    const LIMITS: Limits<Self> = Limits::of_a_patient("prescription fill", "prescription.fill");
}

impl Kept for AllergyIntolerance {
    const LIMITS: Limits<Self> = Limits::of_a_patient("allergy", "allergy");
}

impl Kept for Immunization {
    const LIMITS: Limits<Self> = Limits::of_a_patient("immunisation", "immunisation");
}

impl Kept for Observation {
    const LIMITS: Limits<Self> = Limits {
        for_patients: |filter| filter.is_one_of("status", SETTLED),
        ..Limits::of_a_patient("observation", "observation")
    };
}

/// A value that somebody stands by. Every other one may still change, or was taken back.
const SETTLED: [ObservationStatus; 3] = [
    ObservationStatus::Final,
    ObservationStatus::Amended,
    ObservationStatus::Corrected,
];

impl Kept for CareTeam {
    const LIMITS: Limits<Self> = Limits::of_a_patient("care team", "careTeam");
}

impl Kept for CareTeamParticipant {
    const LIMITS: Limits<Self> =
        Limits::of_a_patient("member of the care team", "careTeamParticipant");
}

impl Kept for CarePlan {
    const LIMITS: Limits<Self> = Limits::of_a_patient("care plan", "carePlan");
}

impl Kept for Goal {
    const LIMITS: Limits<Self> = Limits::of_a_patient("goal", "goal");
}

impl Kept for Device {
    const LIMITS: Limits<Self> = Limits::of_a_patient("device", "device");
}

// Orders, results and the inbox.

impl Kept for ServiceRequest {
    const LIMITS: Limits<Self> = Limits {
        noted: |row, before| {
            let before = before.map(|before| before.status);
            with(
                json!({ "code": row.code }),
                status(row.status, before, json!({})),
            )
        },
        ..Limits::of_a_patient("order", "order")
    };
}

impl Kept for Specimen {
    const LIMITS: Limits<Self> = Limits {
        taken: Some("A specimen with accession number {accessionNumber} already exists."),
        noted: |row, before| status(row.status, before.map(|before| before.status), json!({})),
        ..Limits::of_a_patient("specimen", "specimen")
    };
}

impl Kept for DiagnosticReport {
    const LIMITS: Limits<Self> = Limits {
        // A laboratory that gives the wrong number of an order still has the values of this patient, and without
        // them nobody could see that there is a mistake. The order of somebody else is left alone.
        elsewhere: &["serviceRequestId"],
        for_patients: |filter| {
            let settled = [
                DiagnosticReportStatus::Final,
                DiagnosticReportStatus::Amended,
                DiagnosticReportStatus::Corrected,
                DiagnosticReportStatus::Appended,
            ];
            filter.is_one_of("status", settled)
        },
        noted: |row, before| {
            let before = before.map(|before| before.status);
            let flag = json!({ "abnormalFlag": row.abnormal_flag });
            with(flag, status(row.status, before, json!({})))
        },
        ..Limits::of_a_patient("result report", "result")
    };
}

impl Kept for ResultObservation {
    const LIMITS: Limits<Self> = Limits {
        for_patients: |filter| filter.is_one_of("status", SETTLED),
        ..Limits::of_a_patient("analyte", "resultObservation")
    };
}

impl PartOf<DiagnosticReport> for ResultObservation {
    const COLUMN: &str = "diagnosticReportId";
    const COMMON: &[&str] = &["patientId"];
    const FOR_PATIENTS: fn(Filter) -> Filter = Self::LIMITS.for_patients;
}

impl Kept for ImagingStudy {
    const LIMITS: Limits<Self> = Limits {
        taken: Some("That study instance UID is already recorded."),
        ..Limits::of_a_patient("imaging study", "result")
    };
}

impl Kept for Referral {
    const LIMITS: Limits<Self> = Limits::of_a_patient("referral", "referral");
}

impl Kept for Document {
    const LIMITS: Limits<Self> = Limits {
        // It can have been sent again because the first one went into the wrong chart.
        elsewhere: &["supersededById"],
        // What is in the inbox was looked at by nobody, and it can belong to somebody else.
        for_patients: |filter| {
            filter
                .is("status", DocumentStatus::Filed)
                .is("sensitivityClass", SensitivityClass::Normal)
        },
        noted: |row, before| {
            let before = before.map(|before| before.status);
            let category = json!({ "category": row.category });
            with(category, status(row.status, before, json!({})))
        },
        ..Limits::of_a_patient("document", "document")
    };
}

impl Kept for Task {
    const LIMITS: Limits<Self> = Limits {
        taken: Some("A {type} task already exists for source event {sourceEventId}."),
        noted: |row, before| {
            let before = before.map(|before| before.status);
            with(
                json!({ "type": row.r#type }),
                status(row.status, before, json!({})),
            )
        },
        ..Limits::of_a_patient("task", "task")
    };
}

impl Kept for MessageThread {
    const LIMITS: Limits<Self> = Limits {
        for_patients: with_the_patient,
        noted: |row, _| json!({ "kind": row.kind }),
        ..Limits::of_a_patient("message thread", "messageThread")
    };
}

/// The staff talk about a patient among themselves as well.
fn with_the_patient(filter: Filter) -> Filter {
    filter.is("kind", ThreadKind::Patient)
}

impl Kept for Message {
    const LIMITS: Limits<Self> = Limits {
        for_patients: |filter| {
            filter.whose::<MessageThread>("threadId", with_the_patient(Filter::default()))
        },
        ..Limits::of_a_patient("message", "message")
    };
}

// Money.

impl Kept for Coverage {
    const LIMITS: Limits<Self> = Limits {
        noted: |row, before| {
            let rank = json!({ "rank": row.rank });
            status(row.status, before.map(|before| before.status), rank)
        },
        ..Limits::of_an_account("coverage record", "coverage")
    };
}

impl Kept for Payer {
    const LIMITS: Limits<Self> = Limits::for_staff("payer", "payer");
}

impl Kept for ChargeItem {
    const LIMITS: Limits<Self> = Limits {
        site: Site::At("facilityId"),
        noted: |row, before| {
            let price = json!({ "code": row.code, "totalPriceCents": row.total_price_cents });
            status(row.status, before.map(|before| before.status), price)
        },
        ..Limits::of_an_account("charge", "charge")
    };
}

impl Kept for Claim {
    const LIMITS: Limits<Self> = Limits {
        noted: |row, before| {
            let charged =
                json!({ "payerId": row.payer_id, "totalChargedCents": row.total_charged_cents });
            status(row.status, before.map(|before| before.status), charged)
        },
        ..Limits::of_an_account("claim", "claim")
    };
}

impl PartOf<Claim> for ClaimLine {
    const COLUMN: &str = "claimId";
    const LIST: Option<&str> = Some("lines");
}

impl PartOf<Claim> for ClaimStatusHistory {
    const COLUMN: &str = "claimId";
    const ACTION: Option<&str> = Some("claimStatus");
}

impl Kept for Payment {
    const LIMITS: Limits<Self> = Limits {
        noted: |row, before| {
            let amount = json!({ "amountCents": row.amount_cents, "source": row.source });
            status(row.status, before.map(|before| before.status), amount)
        },
        ..Limits::of_an_account("payment", "payment")
    };
}

impl Kept for PaymentAllocation {
    const LIMITS: Limits<Self> = Limits {
        // Written by itself, it takes back another one and names what that one names, or a payment from before
        // could not be given back. A new part is written with its payment, and then only that is excepted.
        elsewhere: &["paymentId", "claimId", "claimLineId", "chargeItemId"],
        noted: |row, _| json!({ "paymentId": row.payment_id, "amountCents": row.amount_cents }),
        ..Limits::of_an_account("payment allocation", "paymentAllocation")
    };
}

/// An insurer pays for many patients at once, so an allocation says itself whose it is.
impl PartOf<Payment> for PaymentAllocation {
    const COLUMN: &str = "paymentId";
    const LIST: Option<&str> = Some("allocations");
}

impl Kept for Remittance {
    const LIMITS: Limits<Self> = Limits {
        noted: |row, before| {
            let paid = json!({ "payerId": row.payer_id, "totalPaidCents": row.total_paid_cents });
            status(row.status, before.map(|before| before.status), paid)
        },
        ..Limits::for_staff("remittance", "remittance")
    };
}

impl PartOf<Remittance> for RemittanceLine {
    const COLUMN: &str = "remittanceId";
    const LIST: Option<&str> = Some("lines");
}

impl Kept for Statement {
    const LIMITS: Limits<Self> = Limits {
        // One that was not sent yet is the practice's own business, and so is one that was taken back or written off:
        // nobody has told the patient about it.
        for_patients: |filter| {
            filter.is_one_of("status", [StatementStatus::Sent, StatementStatus::Paid])
        },
        noted: |row, before| {
            let balance =
                json!({ "balanceCents": row.balance_cents, "dunningCycle": row.dunning_cycle });
            let hold = row.hold_until.map(|until| json!({ "holdUntil": until }));
            let closed = row.closed_reason.as_ref();
            let closed = closed.map(|reason| json!({ "closedReason": reason }));
            let balance = [hold, closed].into_iter().flatten().fold(balance, with);
            status(row.status, before.map(|before| before.status), balance)
        },
        ..Limits::of_an_account("statement", "statement")
    };
}

// Stock.

impl Kept for StockItem {
    const LIMITS: Limits<Self> = Limits {
        taken: Some("A stock item with sku {sku} already exists."),
        noted: |row, _| json!({ "sku": row.sku, "unit": row.unit }),
        ..Limits::for_staff("stock item", "stock.item")
    };
}

impl Kept for StockLot {
    const LIMITS: Limits<Self> = Limits {
        site: Site::At("facilityId"),
        noted: |row, _| json!({ "lotNumber": row.lot_number, "status": row.status }),
        ..Limits::for_staff("stock lot", "stock.lot")
    };
}

impl PartOf<StockLot> for StockLotStatusChange {
    const COLUMN: &str = "lotId";
}

impl Kept for StockPosting {
    const LIMITS: Limits<Self> = Limits {
        site: Site::At("facilityId"),
        noted: |row, _| json!({ "kind": row.kind }),
        ..Limits::of_a_patient("stock posting", "stock.posting")
    };
}

impl Kept for StockMovement {
    const LIMITS: Limits<Self> = Limits {
        site: Site::At("facilityId"),
        noted: |row, _| json!({ "kind": row.kind, "lotSeq": row.lot_seq }),
        ..Limits::for_staff("stock movement", "stock.movement")
    };
}

impl PartOf<StockPosting> for StockMovement {
    const COLUMN: &str = "postingId";
    const COMMON: &[&str] = &["facilityId"];
}

impl NamedBy<StockMovement> for StockItem {
    const COLUMN: &str = "itemId";
}

impl NamedBy<StockMovement> for StockLot {
    const COLUMN: &str = "lotId";
}

/// It says which claim that is. Whoever may not see that claim is told nothing about it, see [`Caller::unseen`].
///
/// [`Caller::unseen`]: crate::Caller::unseen
impl NamedBy<PaymentAllocation> for ClaimLine {
    const COLUMN: &str = "claimLineId";
}

impl PartOf<StockPosting> for PrescriptionFill {
    const COLUMN: &str = "stockPostingId";
    const COMMON: &[&str] = &["patientId"];
}

// Forms.

impl Kept for FormDefinition {
    const LIMITS: Limits<Self> = Limits {
        taken: Some("Version {version} of the form {key} already exists."),
        noted: |row, before| match before {
            None => json!({ "key": row.key, "version": row.version, "status": row.status }),
            Some(before) => status(row.status, Some(before.status), json!({})),
        },
        ..Limits::shared("form definition", "form.definition")
    };
}

impl Kept for FormSubmission {
    const LIMITS: Limits<Self> = Limits {
        noted: |row, before| match before {
            None => json!({ "formDefinitionId": row.form_definition_id, "status": row.status }),
            Some(before) => status(row.status, Some(before.status), json!({})),
        },
        ..Limits::of_a_patient("form submission", "form.submission")
    };
}

impl PartOf<FormSubmission> for FormPromotedValue {
    const COLUMN: &str = "formSubmissionId";
    const COMMON: &[&str] = &["patientId", "formDefinitionId"];
}

// The practice.

impl Kept for Organisation {
    const LIMITS: Limits<Self> = Limits::shared("organisation", "organisation");
}

impl Kept for Facility {
    const LIMITS: Limits<Self> = Limits {
        taken: Some("A facility with the code {code} already exists."),
        noted: |row, _| json!({ "code": row.code, "active": row.active }),
        ..Limits::shared("facility", "facility")
    };
}

impl Kept for User {
    const LIMITS: Limits<Self> = Limits {
        taken: Some("A user with the email {email} already exists."),
        noted: |row, _| json!({ "status": row.status, "isProvider": row.is_provider }),
        ..Limits::for_staff("user", "user")
    };
}

impl Kept for Role {
    const LIMITS: Limits<Self> = Limits {
        taken: Some("A role with the key {key} already exists."),
        noted: |row, _| json!({ "key": row.key, "isSystem": row.is_system }),
        ..Limits::for_staff("role", "role")
    };
}

impl Kept for Permission {
    const LIMITS: Limits<Self> = Limits::for_staff("permission", "permission");
}

impl PartOf<Role> for RolePermission {
    const COLUMN: &str = "roleId";
}

impl Kept for RoleAssignment {
    const LIMITS: Limits<Self> = Limits {
        site: Site::At("facilityId"),
        noted: |row, _| json!({ "roleId": row.role_id, "facilityId": row.facility_id }),
        ..Limits::for_staff("role assignment", "role.assignment")
    };
}

impl Kept for UserFacility {
    const LIMITS: Limits<Self> = Limits {
        site: Site::At("facilityId"),
        noted: |row, _| json!({ "facilityId": row.facility_id, "isPrimary": row.is_primary }),
        ..Limits::for_staff("facility of that user", "user.facility")
    };
}

// Codes.

impl Kept for TerminologyCode {
    const LIMITS: Limits<Self> = Limits {
        taken: Some("The code {code} is already loaded from {system}."),
        noted: |row, _| json!({ "system": row.system, "code": row.code }),
        ..Limits::shared("terminology code", "terminology.code")
    };
}

impl Kept for ValueSet {
    const LIMITS: Limits<Self> = Limits {
        taken: Some("A value set with the URL {url} already exists."),
        ..Limits::shared("value set", "terminology")
    };
}
