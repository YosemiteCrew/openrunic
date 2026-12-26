use openrunic_database::tables::records as tables;
use openrunic_fhir::provenance;
use serde_json::{Value, json};

use crate::support::{
    CHANGED, CLINICIAN, PATIENT, PRACTICE, ROW, SITE, SOMETHING, VISIT, lost, read, row, sent,
    sparse, to, with,
};

fn an_entry() -> Value {
    row(json!({
        "seq": 1,
        "occurredAt": "2026-08-17T09:30:00.000Z",
        "actorType": "user",
        "actorId": CLINICIAN,
        "actorDisplay": "Testina Patientsson",
        "action": "encounter.created",
        "targetType": "Encounter",
        "targetId": SOMETHING,
        "patientId": PATIENT,
        "encounterId": VISIT,
        "facilityId": SITE,
        "purposeOfUse": "TREAT",
        "breakglass": true,
        "outcome": "success",
        "sourceIp": "192.0.2.1",
        "userAgent": "a browser",
        "metadata": { "path": "/" },
        "prevHash": "0",
        "hash": "1",
    }))
}

#[test]
fn an_entry_of_the_audit_log_is_a_provenance() {
    let row = an_entry();

    assert_eq!(
        sent(provenance(&read(&row))),
        json!({
            "resourceType": "Provenance",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "extension": [
                {
                    "url": "https://openrunic.org/fhir/StructureDefinition/breakglass",
                    "valueBoolean": true,
                },
                {
                    "url": "https://openrunic.org/fhir/StructureDefinition/audit-outcome",
                    "valueCode": "success",
                },
            ],
            "target": [to("Encounter", SOMETHING)],
            "recorded": "2026-08-17T09:30:00.000Z",
            "reason": [{
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/v3-ActReason",
                    "code": "TREAT",
                }],
            }],
            "activity": {
                "coding": [{
                    "system": "https://openrunic.org/fhir/CodeSystem/audit-action",
                    "code": "encounter.created",
                }],
            },
            "agent": [{
                "type": {
                    "coding": [{
                        "system": "https://openrunic.org/fhir/CodeSystem/actor-type",
                        "code": "user",
                    }],
                },
                "who": {
                    "type": "Practitioner",
                    "reference": format!("Practitioner/{CLINICIAN}"),
                    "display": "Testina Patientsson",
                },
                "onBehalfOf": to("Organization", PRACTICE),
            }],
        })
    );
    let left_out = [
        "createdAt",
        "encounterId",
        "facilityId",
        "hash",
        "metadata",
        "patientId",
        "prevHash",
        "seq",
        "sourceIp",
        "userAgent",
    ];
    assert_eq!(lost(&row, provenance), left_out);
    assert_eq!(
        lost(&sparse::<tables::AuditEvent>(&row), provenance),
        left_out
    );
}

#[test]
fn only_our_own_people_are_practitioners() {
    let row = with(
        &an_entry(),
        json!({ "actorType": "app", "actorId": "scheduler", "actorDisplay": null }),
    );

    assert_eq!(
        sent(provenance(&read(&row)))["agent"][0],
        json!({
            "type": { "coding": [{
                "system": "https://openrunic.org/fhir/CodeSystem/actor-type",
                "code": "app",
            }] },
            "who": { "identifier": {
                "system": "https://openrunic.org/fhir/sid/actor",
                "value": "scheduler",
            } },
        })
    );
}

#[test]
fn an_entry_about_a_whole_kind_of_thing_names_the_kind() {
    let row = with(
        &an_entry(),
        json!({ "targetType": "Organisation", "targetId": null }),
    );

    assert_eq!(
        sent(provenance(&read(&row)))["target"],
        json!([{ "type": "Organization", "display": "Organisation" }])
    );
}

#[test]
fn an_entry_that_was_not_an_emergency_says_that_too() {
    let row = with(&an_entry(), json!({ "breakglass": false }));

    assert_eq!(
        sent(provenance(&read(&row)))["extension"][0]["valueBoolean"],
        false
    );
}
