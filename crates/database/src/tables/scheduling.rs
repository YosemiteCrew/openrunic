//! The appointment book.

use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// One status model shared by the schedule and the Flow Board. FHIR
/// Appointment.status is a subset; the intermediate front-desk states
/// (CHECKED_IN, ROOMED, CHECKED_OUT) collapse to FHIR `arrived` / `fulfilled`
/// at the boundary.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AppointmentStatus {
    Proposed,
    Pending,
    Booked,
    Arrived,
    CheckedIn,
    Roomed,
    InProgress,
    CheckedOut,
    Fulfilled,
    Cancelled,
    Noshow,
    EnteredInError,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AppointmentCreatedVia {
    Staff,
    Portal,
    Waitlist,
    Recall,
    Import,
}

/// A booked slot. Appointment types are configuration data carried inline as a
/// code plus display, so renaming a type never rewrites history.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, facilityId, start`: the schedule day view: one facility, one date range.
/// - `tenantId, facilityId, status, start`: the Flow Board: one facility, today, grouped by
///   status.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Appointment {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub facility_id: Uuid,
    pub patient_id: Option<Uuid>,
    pub provider_id: Uuid,
    /// Appointment type code from the tenant's configured catalogue. Coded.
    pub type_code: String,
    pub type_display: String,
    pub status: AppointmentStatus,
    pub start: Instant,
    pub end: Instant,
    pub duration_minutes: i32,
    pub room: Option<String>,
    pub reason_text: Option<String>,
    /// Shared by every occurrence generated from one recurrence rule.
    pub recurrence_group_id: Option<Uuid>,
    pub recurrence_rule: Option<Value>,
    pub created_via: AppointmentCreatedVia,
    pub cancel_reason: Option<String>,
    pub checked_in_at: Option<Instant>,
    pub created_by_id: Option<Uuid>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

/// Append-only status trail. Flow Board wait timers derive from it, so the
/// board never needs a separate timing table.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppointmentStatusHistory {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub appointment_id: Uuid,
    pub status: AppointmentStatus,
    pub occurred_at: Instant,
    pub by_user_id: Option<Uuid>,
    pub room: Option<String>,
    pub note: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TelehealthVisitStatus {
    Open,
    Ended,
    Expired,
}

/// A telehealth visit: one video room, for one appointment.
///
/// Deliberately a table of its own rather than columns on Appointment. Most
/// appointments are in person and would carry six null columns forever, and the
/// vendor's identifiers are not part of the scheduling aggregate: an appointment
/// is a commitment between people, and a room is a thing a vendor made.
///
/// NO JOIN TOKEN IS STORED HERE, and there is no column for one. A token admits
/// the bearer to a consultation. Persisting one turns every future read of this
/// table, every backup and every support export into a way into a patient's
/// appointment. Tokens are issued on demand, handed to the caller once, and
/// never written down.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelehealthVisit {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// One room per appointment. A second room for the same visit is two waiting
    /// rooms, and half the participants end up in the wrong one.
    pub appointment_id: Uuid,
    /// The vendor whose adapter made this room. Recorded because a room outlives a
    /// configuration change, and afterwards nobody can tell which vendor to ask.
    pub vendor_id: String,
    /// The vendor's own room identifier. Opaque to this system by design.
    pub room_ref: String,
    pub join_url: String,
    pub status: TelehealthVisitStatus,
    pub scheduled_start: Instant,
    /// After this instant the vendor refuses every token, including issued ones.
    pub expires_at: Instant,
    pub ended_at: Option<Instant>,
    pub ended_reason: Option<String>,
    /// Wall-clock length the vendor reported, which billing uses as one input to
    /// visit duration. Null until the visit ends.
    pub duration_seconds: Option<i32>,
    pub created_at: Instant,
    pub updated_at: Instant,
}
