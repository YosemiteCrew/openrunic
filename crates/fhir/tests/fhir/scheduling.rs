use openrunic_database::tables::scheduling as tables;
use openrunic_fhir::appointment;
use serde_json::{Value, json};

use crate::support::{
    CHANGED, CLINICIAN, PATIENT, ROW, SITE, SOMETHING, lost, read, row, sent, sparse, to, with,
};

fn an_appointment() -> Value {
    row(json!({
        "facilityId": SITE,
        "patientId": PATIENT,
        "providerId": CLINICIAN,
        "typeCode": "OV-20",
        "typeDisplay": "Office visit, 20 minutes",
        "status": "CANCELLED",
        "start": "2026-08-17T09:30:00.000Z",
        "end": "2026-08-17T09:50:00.000Z",
        "durationMinutes": 20,
        "room": "2",
        "reasonText": "Blood pressure check",
        "recurrenceGroupId": SOMETHING,
        "recurrenceRule": { "weeks": 4 },
        "createdVia": "STAFF",
        "cancelReason": "Patient asked for another day",
        "checkedInAt": "2026-08-17T09:25:00.000Z",
        "createdById": CLINICIAN,
    }))
}

#[test]
fn the_type_of_an_appointment_has_no_blanks_around_it() {
    let row = with(&an_appointment(), json!({ "typeCode": "OV-20 " }));
    let kind = &sent(appointment(&read(&row)))["appointmentType"]["coding"][0];
    assert_eq!(kind["code"], "OV-20");
}

#[test]
fn an_appointment_is_an_appointment() {
    let row = an_appointment();

    assert_eq!(
        sent(appointment(&read(&row))),
        json!({
            "resourceType": "Appointment",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "status": "cancelled",
            "cancelationReason": { "text": "Patient asked for another day" },
            "appointmentType": {
                "coding": [{
                    "system": "https://openrunic.org/fhir/CodeSystem/appointment-type",
                    "code": "OV-20",
                    "display": "Office visit, 20 minutes",
                }],
            },
            "description": "Blood pressure check",
            "start": "2026-08-17T09:30:00.000Z",
            "end": "2026-08-17T09:50:00.000Z",
            "minutesDuration": 20,
            "participant": [
                { "actor": to("Patient", PATIENT), "required": "required", "status": "accepted" },
                { "actor": to("Practitioner", CLINICIAN), "status": "accepted" },
                { "actor": to("Location", SITE), "status": "accepted" },
            ],
        })
    );
    let left_out = [
        "checkedInAt",
        "createdAt",
        "createdById",
        "createdVia",
        "recurrenceGroupId",
        "recurrenceRule",
        "room",
        "tenantId",
    ];
    assert_eq!(lost(&row, appointment), left_out);
    assert_eq!(
        lost(&sparse::<tables::Appointment>(&row), appointment),
        left_out
    );
}

#[test]
fn only_an_appointment_that_is_off_says_why() {
    let reason_in = |status: &str| {
        let row = with(&an_appointment(), json!({ "status": status }));
        sent(appointment(&read(&row)))["cancelationReason"].clone()
    };

    for off in ["CANCELLED", "NOSHOW"] {
        assert_eq!(
            reason_in(off),
            json!({ "text": "Patient asked for another day" })
        );
    }
    for on in ["BOOKED", "CHECKED_IN", "FULFILLED", "ENTERED_IN_ERROR"] {
        assert_eq!(reason_in(on), Value::Null, "{on}");
    }
}

#[test]
fn time_that_is_blocked_has_no_patient() {
    let row = with(&an_appointment(), json!({ "patientId": null }));

    assert_eq!(
        sent(appointment(&read(&row)))["participant"],
        json!([
            { "actor": to("Practitioner", CLINICIAN), "status": "accepted" },
            { "actor": to("Location", SITE), "status": "accepted" },
        ])
    );
}

#[test]
fn a_status_that_fhir_has_no_word_for_is_said_beside_it() {
    let said = |status: &str| {
        let row = with(&an_appointment(), json!({ "status": status }));
        let appointment = sent(appointment(&read(&row)));
        (
            appointment["status"].clone(),
            appointment["extension"].clone(),
        )
    };

    assert_eq!(said("CHECKED_IN"), (json!("checked-in"), Value::Null));
    assert_eq!(
        said("ROOMED"),
        (
            json!("checked-in"),
            json!([{
                "url": "https://openrunic.org/fhir/StructureDefinition/local-status",
                "valueCode": "ROOMED",
            }])
        )
    );
}
