//! What is planned for a patient, by whom, and what they carry with them.

use openrunic_database::tables::care::{
    CarePlan, CareTeam, CareTeamMemberType, CareTeamParticipant, Device, Goal,
};
use serde_json::{Value, json};

use crate::{
    code::Coded,
    element::{coding, concept, content, given, newest, quantity, reference, resource, said},
    system,
};

/// Who looks after a patient, and in what role.
#[must_use]
pub fn care_team(row: &CareTeam, participants: &[CareTeamParticipant]) -> Value {
    let participant = |member: &CareTeamParticipant| {
        let who = match member.member_type {
            CareTeamMemberType::User => reference("Practitioner", member.member_user_id),
            CareTeamMemberType::RelatedPerson => {
                reference("RelatedPerson", member.member_related_person_id)
            }
            CareTeamMemberType::Patient => reference("Patient", member.patient_id),
        };
        given(who, |who| {
            json!({
                "id": member.id,
                "role": [{
                    "coding": [coding(&member.role_system, &member.role_code)],
                    "text": member.role_text,
                }],
                "member": who,
                "period": { "start": member.period_start, "end": member.period_end },
            })
        })
    };

    resource(
        "CareTeam",
        row.id,
        newest(
            row.updated_at,
            participants.iter().map(|member| member.updated_at),
        ),
        json!({
            "status": row.status.code(),
            "name": row.name,
            "subject": reference("Patient", row.patient_id),
            "period": { "start": row.period_start, "end": row.period_end },
            "participant": participants.iter().map(participant).collect::<Vec<_>>(),
        }),
    )
}

/// What a clinician concluded and what happens next, with the goals that belong to it.
#[must_use]
pub fn care_plan(row: &CarePlan, goals: &[Goal]) -> Value {
    let goal = |goal: &Goal| reference("Goal", goal.id);

    resource(
        "CarePlan",
        row.id,
        newest(row.updated_at, goals.iter().map(|goal| goal.updated_at)),
        json!({
            "text": given(xhtml(&row.narrative), |div| {
                // There is more in it than the other elements say.
                json!({ "status": "additional", "div": div })
            }),
            "status": row.status.code(),
            "intent": row.intent.code(),
            "category": [concept(system::CARE_PLAN_CATEGORY, "assess-plan")],
            "title": row.title,
            "subject": reference("Patient", row.patient_id),
            "encounter": reference("Encounter", row.encounter_id),
            "period": { "start": row.period_start, "end": row.period_end },
            "author": reference("Practitioner", row.author_id),
            "goal": goals.iter().map(goal).collect::<Vec<_>>(),
        }),
    )
}

/// Plain text as XHTML, with a paragraph for everything between two blank lines. Nothing when there is
/// nothing to read in it.
///
/// Characters that XML cannot carry are left out. They come along when text is copied out of something
/// else, and one of them would stop whoever receives the plan from reading any of it. So is a byte-order
/// mark, which nobody sees and which would make a paragraph of an empty line.
fn xhtml(text: &str) -> Option<String> {
    let text: String = text
        .chars()
        .filter(|character| {
            matches!(
                character,
                '\t' | '\n' | '\r' | ' '..='\u{D7FF}' | '\u{E000}'..='\u{FEFE}'
                    | '\u{FF00}'..='\u{FFFD}' | '\u{10000}'..
            )
        })
        .collect();
    let lines: Vec<&str> = text.split('\n').collect();
    let paragraphs: String = lines
        .split(|line| line.trim().is_empty())
        .filter(|paragraph| !paragraph.is_empty())
        .map(|paragraph| format!("<p>{}</p>", escaped(paragraph.join("\n").trim())))
        .collect();

    (!paragraphs.is_empty())
        .then(|| format!("<div xmlns=\"http://www.w3.org/1999/xhtml\">{paragraphs}</div>"))
}

/// Text that says in XHTML what it says without.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// What patient and clinician agreed to aim for.
///
/// The plan it belongs to is left out, because the plan names its goals.
#[must_use]
pub fn goal(row: &Goal) -> Value {
    let is_measured = row
        .target_value
        .or(row.target_low)
        .or(row.target_high)
        .is_some();
    // FHIR has no number to aim for without what is measured. When nobody coded that, only the goal
    // itself says it.
    let measure = content(concept(
        said(&row.target_measure_system).unwrap_or(system::LOINC),
        &row.target_measure_code,
    ))
    .or_else(|| is_measured.then(|| json!({ "text": row.description })));
    // FHIR has room for one, and so does the table.
    let (kind, detail) = match row.target_value {
        Some(value) => ("detailQuantity", quantity(value, &row.target_unit)),
        None => (
            "detailRange",
            json!({
                "low": quantity(row.target_low, &row.target_unit),
                "high": quantity(row.target_high, &row.target_unit),
            }),
        ),
    };

    resource(
        "Goal",
        row.id,
        row.updated_at,
        json!({
            "lifecycleStatus": row.lifecycle_status.code(),
            "achievementStatus":
                concept(system::GOAL_ACHIEVEMENT, row.achievement_status.map(Coded::code)),
            "priority": concept(system::GOAL_PRIORITY, row.priority.map(Coded::code)),
            "description": {
                "coding": [coding(
                    said(&row.description_system).unwrap_or(system::SNOMED),
                    &row.description_code,
                )],
                "text": row.description,
            },
            "subject": reference("Patient", row.patient_id),
            "startDate": row.start_date,
            "target": [{ "measure": measure, kind: detail, "dueDate": row.due_date }],
            "statusReason": row.status_reason,
            "expressedBy": reference("Practitioner", row.expressed_by_user_id),
        }),
    )
}

/// Something implanted in a patient.
#[must_use]
pub fn device(row: &Device) -> Value {
    resource(
        "Device",
        row.id,
        row.updated_at,
        json!({
            "udiCarrier": [{
                "deviceIdentifier": row.device_identifier,
                // As it was scanned. Putting it together from its parts would be a guess.
                "carrierHRF": row.udi_carrier_hrf,
            }],
            "status": row.status.code(),
            "distinctIdentifier": row.distinct_identifier,
            "manufacturer": row.manufacturer,
            "manufactureDate": row.manufacture_date,
            "expirationDate": row.expiration_date,
            "lotNumber": row.lot_number,
            "serialNumber": row.serial_number,
            "modelNumber": row.model_number,
            "type": {
                "coding": [coding(
                    said(&row.type_system).unwrap_or(system::SNOMED),
                    &row.type_code,
                )],
                "text": row.type_text,
            },
            "patient": reference("Patient", row.patient_id),
        }),
    )
}
