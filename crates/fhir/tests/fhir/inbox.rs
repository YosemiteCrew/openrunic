use openrunic_database::tables::inbox as tables;
use openrunic_fhir::task;
use serde_json::{Value, json};

use crate::support::{
    CHANGED, CLINICIAN, PATIENT, ROW, SOMETHING, VISIT, lost, read, row, sent, sparse, to, with,
};

fn a_task() -> Value {
    row(json!({
        "type": "RESULT",
        "status": "DONE",
        "priority": "HIGH",
        "patientId": PATIENT,
        "encounterId": VISIT,
        "subjectType": "DiagnosticReport",
        "subjectId": SOMETHING,
        "title": "Look at the CBC",
        "description": "The hemoglobin is above range.",
        "assigneeType": "USER",
        "assigneeUserId": CLINICIAN,
        "assignedById": SOMETHING,
        "assigneeTeamKey": "nurses",
        "dueAt": "2026-08-19T12:00:00.000Z",
        "slaState": "OK",
        "expiresAt": "2026-09-19T12:00:00.000Z",
        "sourceEventId": "event-1",
        "completedAt": "2026-08-18T16:00:00.000Z",
        "completedById": CLINICIAN,
        "outcome": "Called the patient",
    }))
}

#[test]
fn a_task_is_a_task() {
    let row = a_task();

    assert_eq!(
        sent(task(&read(&row))),
        json!({
            "resourceType": "Task",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "status": "completed",
            "statusReason": { "text": "Called the patient" },
            "intent": "order",
            "priority": "urgent",
            "code": {
                "coding": [{
                    "system": "https://openrunic.org/fhir/CodeSystem/task-type",
                    "code": "RESULT",
                }],
            },
            "description": "Look at the CBC",
            "focus": to("DiagnosticReport", SOMETHING),
            "for": to("Patient", PATIENT),
            "encounter": to("Encounter", VISIT),
            "executionPeriod": { "end": "2026-08-18T16:00:00.000Z" },
            "owner": to("Practitioner", CLINICIAN),
            "note": [{ "text": "The hemoglobin is above range." }],
            "restriction": { "period": { "end": "2026-08-19T12:00:00.000Z" } },
        })
    );
    // The task is somebody's own, so there is no team to name.
    assert_eq!(
        lost(&row, task),
        [
            "assignedById",
            "assigneeTeamKey",
            "completedById",
            "createdAt",
            "expiresAt",
            "slaState",
            "sourceEventId",
            "tenantId",
        ]
    );
    // Whose it is and what it is about each take two columns to say.
    assert_eq!(
        lost(&sparse::<tables::Task>(&row), task),
        [
            "assignedById",
            "assigneeTeamKey",
            "assigneeType",
            "completedById",
            "createdAt",
            "expiresAt",
            "slaState",
            "sourceEventId",
            "subjectId",
            "tenantId",
        ]
    );
}

#[test]
fn a_task_can_be_a_teams() {
    let row = with(&a_task(), json!({ "assigneeType": "TEAM" }));

    assert_eq!(
        sent(task(&read(&row)))["owner"],
        json!({ "identifier": {
            "system": "https://openrunic.org/fhir/sid/team",
            "value": "nurses",
        } })
    );
}

#[test]
fn a_task_about_something_that_is_only_ours_says_so_without_pretending() {
    let about = |table: Value, id: Value| {
        let row = with(&a_task(), json!({ "subjectType": table, "subjectId": id }));
        sent(task(&read(&row)))["focus"].clone()
    };

    // FHIR knows documents under another name.
    assert_eq!(
        about(json!("Document"), json!(SOMETHING)),
        to("DocumentReference", SOMETHING)
    );
    assert_eq!(
        about(json!("MessageThread"), json!(SOMETHING)),
        json!({ "identifier": {
            "system": "https://openrunic.org/fhir/sid/record",
            "value": format!("MessageThread/{SOMETHING}"),
        } })
    );
    // Without an id, all that is left is what kind of thing it is.
    assert_eq!(
        about(json!("Document"), json!(null)),
        json!({ "type": "DocumentReference", "display": "Document" })
    );
    assert_eq!(
        about(json!("MessageThread"), json!(null)),
        json!({ "display": "MessageThread" })
    );
    assert_eq!(about(json!(null), json!(SOMETHING)), Value::Null);
}
