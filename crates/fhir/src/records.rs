//! Who did what.

use openrunic_database::tables::records::AuditEvent;
use serde_json::{Value, json};

use crate::{
    element::{concept, extension, identifier, resource, subject},
    system,
};

/// One entry of the audit log.
///
/// What proves that the log is whole is left out, and so is where the request came from: the first is
/// the log's own to say, and the second describes the practice's network to whoever may read this. The
/// patient, the visit and the site are left out because FHIR has no room for them beside the target.
#[must_use]
pub fn provenance(row: &AuditEvent) -> Value {
    // Only our own people are a resource. A program, or the system itself, goes by what it is called.
    let mut who = if row.actor_type == "user" {
        subject("User", &row.actor_id)
    } else {
        json!({ "identifier": identifier(system::ACTOR, &row.actor_id) })
    };
    if let Some(who) = who.as_object_mut() {
        who.insert("display".to_owned(), json!(row.actor_display));
    }

    resource(
        "Provenance",
        row.id,
        row.updated_at,
        json!({
            "extension": [
                extension(system::extension::BREAKGLASS, "valueBoolean", row.breakglass),
                extension(system::extension::AUDIT_OUTCOME, "valueCode", &row.outcome),
            ],
            "target": [subject(&row.target_type, &row.target_id)],
            "recorded": row.occurred_at,
            "reason": [concept(system::ACT_REASON, &row.purpose_of_use)],
            "activity": concept(system::AUDIT_ACTION, &row.action),
            "agent": [{ "type": concept(system::ACTOR_TYPE, &row.actor_type), "who": who }],
        }),
    )
}
