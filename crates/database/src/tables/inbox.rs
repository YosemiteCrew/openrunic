//! Work that waits for somebody, and messages.

use openrunic_schema::Instant;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The typed inbox is one Task table filtered by type, not five systems.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskType {
    Result,
    Message,
    Refill,
    Cosign,
    Document,
    Fax,
    PriorAuth,
    ClaimException,
    General,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskStatus {
    Open,
    InProgress,
    OnHold,
    Done,
    Cancelled,
    Expired,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskPriority {
    Low,
    Normal,
    High,
    Urgent,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskAssigneeType {
    User,
    Team,
}

/// Advanced by the SLA worker against type-specific thresholds.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TaskSlaState {
    Ok,
    Aging,
    Breach,
}

/// The typed inbox. One work engine; the streams are `type` filters, not
/// separate systems. `assigneeType` picks which of the two assignee columns is
/// populated: exactly one is non-null, enforced in the service layer.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub r#type: TaskType,
    pub status: TaskStatus,
    pub priority: TaskPriority,
    pub patient_id: Option<Uuid>,
    pub encounter_id: Option<Uuid>,
    /// The table of the thing the task is about, e.g. "DiagnosticReport".
    pub subject_type: Option<String>,
    pub subject_id: Option<Uuid>,
    pub title: String,
    pub description: Option<String>,
    pub assignee_type: TaskAssigneeType,
    pub assignee_user_id: Option<Uuid>,
    /// Who handed this work out. Server-set from the writer on every create and
    /// on every reassignment, never from the request body, because chart
    /// authorisation reads it: a task you gave yourself is not evidence that
    /// anyone involved you in this patient's care. Null means no person assigned
    /// it, which is how the routing engine's own tasks look.
    pub assigned_by_id: Option<Uuid>,
    /// Team pools are configuration keys, not rows, until team management ships.
    pub assignee_team_key: Option<String>,
    pub due_at: Option<Instant>,
    pub sla_state: TaskSlaState,
    /// FYI tasks auto-close at this instant so the inbox shrinks by default.
    pub expires_at: Option<Instant>,
    /// The event that created this task. It is unique together with the type of
    /// task, so an event that is delivered twice makes one of each and not two.
    pub source_event_id: Option<String>,
    pub completed_at: Option<Instant>,
    pub completed_by_id: Option<Uuid>,
    pub outcome: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ThreadKind {
    Patient,
    Staff,
    CareTeam,
}

/// One threading model for portal messaging and staff chat.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageThread {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub kind: ThreadKind,
    pub patient_id: Option<Uuid>,
    pub subject: String,
    pub last_message_at: Option<Instant>,
    pub closed_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MessageSenderType {
    User,
    Patient,
    RelatedPerson,
    System,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub thread_id: Uuid,
    pub patient_id: Option<Uuid>,
    pub sender_type: MessageSenderType,
    pub sender_user_id: Option<Uuid>,
    pub sender_patient_id: Option<Uuid>,
    pub body: String,
    pub sent_at: Instant,
    pub read_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
}
