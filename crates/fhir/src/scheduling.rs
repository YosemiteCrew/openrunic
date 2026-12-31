//! The appointment book.

use openrunic_database::tables::scheduling::{Appointment, AppointmentStatus};
use serde_json::{Value, json};

use crate::{
    code::Coded,
    element::{code, extension, given, reference, resource},
    system,
};

/// An appointment.
///
/// Left out are the room, because FHIR R4 has none; the series it belongs to, which R4 does not have
/// either; who booked it and from where; and when the patient came in, which is kept with every other
/// change of its status.
#[must_use]
pub fn appointment(row: &Appointment) -> Value {
    let is_off = matches!(
        row.status,
        AppointmentStatus::Cancelled | AppointmentStatus::Noshow
    );
    let accepted = |who: Value| json!({ "actor": who, "status": "accepted" });
    let patient = given(
        reference("Patient", row.patient_id),
        |patient| json!({ "actor": patient, "required": "required", "status": "accepted" }),
    );

    resource(
        "Appointment",
        row.id,
        row.updated_at,
        json!({
            "extension":
                [extension(system::extension::LOCAL_STATUS, "valueCode", row.status.unsaid())],
            "status": row.status.code(),
            // FHIR has a reason only for an appointment that did not go ahead. One that was booked
            // again can still have the reason from before.
            "cancelationReason": { "text": row.cancel_reason.as_ref().filter(|_| is_off) },
            "appointmentType": { "coding": [given(code(&row.type_code), |code| json!({
                "system": system::APPOINTMENT_TYPE,
                "code": code,
                "display": row.type_display,
            }))] },
            "description": row.reason_text,
            "start": row.start,
            "end": row.end,
            "minutesDuration": row.duration_minutes,
            "participant": [
                patient,
                accepted(reference("Practitioner", row.provider_id)),
                accepted(reference("Location", row.facility_id)),
            ],
        }),
    )
}
