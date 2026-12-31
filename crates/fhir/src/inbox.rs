//! The practice's inbox.

use openrunic_database::tables::inbox::{Task, TaskAssigneeType};
use serde_json::{Value, json};

use crate::{
    code::Coded,
    element::{concept, extension, given, identifier, reference, resource, subject},
    system,
};

/// Something somebody has to do.
///
/// Left out is how the inbox keeps itself: how late a task is, which follows from when it is due; when
/// it goes away by itself; what caused it; who handed it out, and who finished it.
#[must_use]
pub fn task(row: &Task) -> Value {
    let owner = match row.assignee_type {
        TaskAssigneeType::Team => {
            json!({ "identifier": identifier(system::TEAM, &row.assignee_team_key) })
        }
        TaskAssigneeType::User => reference("Practitioner", row.assignee_user_id),
    };

    resource(
        "Task",
        row.id,
        row.updated_at,
        json!({
            "extension": [
                extension(system::extension::LOCAL_STATUS, "valueCode", row.status.unsaid()),
                extension(system::extension::LOCAL_PRIORITY, "valueCode", row.priority.unsaid()),
            ],
            "status": row.status.code(),
            "statusReason": { "text": row.outcome },
            "intent": "order",
            "priority": row.priority.code(),
            "code": concept(system::TASK_TYPE, row.r#type),
            "description": row.title,
            "focus": given(&row.subject_type, |table| {
                subject(table.as_str().unwrap_or_default(), row.subject_id)
            }),
            "for": reference("Patient", row.patient_id),
            "encounter": reference("Encounter", row.encounter_id),
            "executionPeriod": { "end": row.completed_at },
            "owner": owner,
            "note": [{ "text": row.description }],
            "restriction": { "period": { "end": row.due_at } },
        }),
    )
}
