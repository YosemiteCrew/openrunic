use openrunic_database::tables::practice as tables;
use openrunic_fhir::{location, organization, practitioner, practitioner_role};
use serde_json::{Value, json};

use crate::support::{
    ANOTHER_ROW, CHANGED, CLINICIAN, PRACTICE, ROW, SITE, SOMETHING, lost, read, row, sent, sparse,
    to, with,
};

fn the_practice() -> Value {
    json!({
        "id": PRACTICE,
        "slug": "runic",
        "name": "Runic Family Medicine",
        "mode": "SAAS",
        "status": "ACTIVE",
        "timezone": "America/Chicago",
        "flags": {},
        "createdAt": "2026-08-16T09:00:00.000Z",
        "updatedAt": "2026-08-17T10:00:00.000Z",
    })
}

fn a_site() -> Value {
    row(json!({
        "name": "Springfield",
        "code": "SPR",
        "npi": "1234567893",
        "posCode": "11",
        "timezone": "America/Chicago",
        "addressLine1": "1 Example Street",
        "addressLine2": "Suite 2",
        "city": "Springfield",
        "state": "IL",
        "postalCode": "62701",
        "country": "US",
        "phone": "+1-555-0100",
        "active": true,
    }))
}

fn a_clinician() -> Value {
    row(json!({
        "email": "testina@example.org",
        "givenName": "Testina",
        "familyName": "Patientsson",
        "credential": "MD",
        "npi": "1234567893",
        "dea": "AB1234563",
        "taxonomyCode": "207Q00000X",
        "isProvider": true,
        "locale": "en-US",
        "status": "ACTIVE",
        "lastLoginAt": "2026-08-17T07:55:00.000Z",
    }))
}

fn a_role() -> Value {
    row(json!({
        "key": "provider",
        "name": "Provider",
        "description": "Sees patients",
        "isSystem": true,
    }))
}

fn an_assignment() -> Value {
    row(json!({ "userId": CLINICIAN, "roleId": SOMETHING, "facilityId": null }))
}

fn works_at(site: &str) -> Value {
    row(json!({ "userId": CLINICIAN, "facilityId": site, "isPrimary": true }))
}

#[test]
fn the_practice_is_an_organization() {
    let row = the_practice();

    assert_eq!(
        sent(organization(&read(&row))),
        json!({
            "resourceType": "Organization",
            "id": PRACTICE,
            "meta": { "lastUpdated": CHANGED },
            "active": true,
            "type": [{
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/organization-type",
                    "code": "prov",
                }],
            }],
            "name": "Runic Family Medicine",
        })
    );
    // Whether it is active is all that is said of the status.
    assert_eq!(
        lost(&row, organization),
        ["createdAt", "flags", "mode", "slug", "status", "timezone"]
    );
}

#[test]
fn a_site_is_a_location() {
    let row = a_site();

    assert_eq!(
        sent(location(&read(&row))),
        json!({
            "resourceType": "Location",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "identifier": [
                { "system": "https://openrunic.org/fhir/sid/facility-code", "value": "SPR" },
                {
                    "type": {
                        "coding": [{
                            "system": "http://terminology.hl7.org/CodeSystem/v2-0203",
                            "code": "NPI",
                        }],
                    },
                    "system": "http://hl7.org/fhir/sid/us-npi",
                    "value": "1234567893",
                },
            ],
            "status": "active",
            "name": "Springfield",
            "type": [{
                "coding": [{
                    "system": "https://www.cms.gov/Medicare/Coding/place-of-service-codes/Place_of_Service_Code_Set",
                    "code": "11",
                }],
            }],
            "telecom": [{ "system": "phone", "value": "+1-555-0100", "use": "work" }],
            "address": {
                "line": ["1 Example Street", "Suite 2"],
                "city": "Springfield",
                "state": "IL",
                "postalCode": "62701",
                "country": "US",
                "use": "work",
            },
            "managingOrganization": to("Organization", PRACTICE),
        })
    );
    assert_eq!(lost(&row, location), ["createdAt", "timezone"]);
    // A country is all there is of an address that nobody gave.
    assert_eq!(
        lost(&sparse::<tables::Facility>(&row), location),
        ["country", "createdAt", "timezone"]
    );
}

#[test]
fn a_site_that_was_closed_is_inactive() {
    let row = with(&a_site(), json!({ "active": false }));

    assert_eq!(sent(location(&read(&row)))["status"], "inactive");
}

#[test]
fn a_clinician_is_a_practitioner() {
    let row = a_clinician();

    assert_eq!(
        sent(practitioner(&read(&row))),
        json!({
            "resourceType": "Practitioner",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "identifier": [
                {
                    "type": {
                        "coding": [{
                            "system": "http://terminology.hl7.org/CodeSystem/v2-0203",
                            "code": "NPI",
                        }],
                    },
                    "system": "http://hl7.org/fhir/sid/us-npi",
                    "value": "1234567893",
                },
                {
                    "type": {
                        "coding": [{
                            "system": "http://terminology.hl7.org/CodeSystem/v2-0203",
                            "code": "DEA",
                        }],
                    },
                    "system": "urn:oid:2.16.840.1.113883.4.814",
                    "value": "AB1234563",
                },
            ],
            "active": true,
            "name": [{ "family": "Patientsson", "given": ["Testina"], "suffix": ["MD"] }],
            "telecom": [{ "system": "email", "value": "testina@example.org", "use": "work" }],
        })
    );
    // Whether somebody works here is all that is said of the status of their account.
    let left_out = [
        "createdAt",
        "isProvider",
        "lastLoginAt",
        "locale",
        "status",
        "taxonomyCode",
        "tenantId",
    ];
    assert_eq!(lost(&row, practitioner), left_out);
    assert_eq!(lost(&sparse::<tables::User>(&row), practitioner), left_out);
}

#[test]
fn only_an_account_in_use_is_active() {
    let active = |status: &str| {
        let user = read(&with(&a_clinician(), json!({ "status": status })));
        let role = practitioner_role(&read(&an_assignment()), &read(&a_role()), &user, &[]);
        (
            practitioner(&user)["active"].clone(),
            role["active"].clone(),
        )
    };

    assert_eq!(active("ACTIVE"), (json!(true), json!(true)));
    for status in ["INVITED", "SUSPENDED", "DEACTIVATED"] {
        assert_eq!(active(status), (json!(false), json!(false)), "{status}");
    }
}

#[test]
fn a_role_somebody_has_is_a_practitioner_role() {
    assert_eq!(
        sent(practitioner_role(
            &read(&an_assignment()),
            &read(&a_role()),
            &read(&a_clinician()),
            &[read(&works_at(SITE)), read(&works_at(SOMETHING))],
        )),
        json!({
            "resourceType": "PractitionerRole",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "active": true,
            "practitioner": to("Practitioner", CLINICIAN),
            "organization": to("Organization", PRACTICE),
            "code": [{
                "coding": [{
                    "system": "https://openrunic.org/fhir/CodeSystem/practitioner-role",
                    "code": "provider",
                }],
            }],
            "specialty": [{
                "coding": [{ "system": "http://nucc.org/provider-taxonomy", "code": "207Q00000X" }],
            }],
            "location": [to("Location", SITE), to("Location", SOMETHING)],
            "telecom": [{ "system": "email", "value": "testina@example.org", "use": "work" }],
        })
    );
}

#[test]
fn a_role_says_who_has_it_and_what_it_is() {
    let assignment = |row: &tables::RoleAssignment| {
        practitioner_role(
            row,
            &read(&a_role()),
            &read(&a_clinician()),
            &[read(&works_at(SITE))],
        )
    };
    let role = |row: &tables::Role| {
        practitioner_role(&read(&an_assignment()), row, &read(&a_clinician()), &[])
    };
    let user =
        |row: &tables::User| practitioner_role(&read(&an_assignment()), &read(&a_role()), row, &[]);

    // The role goes by its key. A site where somebody does not work is not said.
    assert_eq!(
        lost(&an_assignment(), assignment),
        ["createdAt", "facilityId", "roleId"]
    );
    assert_eq!(
        lost(&a_role(), role),
        [
            "createdAt",
            "description",
            "id",
            "isSystem",
            "name",
            "tenantId"
        ]
    );
    // Who somebody is, is said by the practitioner.
    assert_eq!(
        lost(&a_clinician(), user),
        [
            "createdAt",
            "credential",
            "dea",
            "familyName",
            "givenName",
            "id",
            "isProvider",
            "lastLoginAt",
            "locale",
            "npi",
            "status",
            "tenantId",
        ]
    );
}

#[test]
fn a_role_is_held_where_somebody_works() {
    let sites_of = |only: Value| {
        sent(practitioner_role(
            &read(&with(&an_assignment(), json!({ "facilityId": only }))),
            &read(&a_role()),
            &read(&a_clinician()),
            &[read(&works_at(SITE)), read(&works_at(SOMETHING))],
        ))["location"]
            .clone()
    };

    // One for the whole practice is held at every site they work at.
    assert_eq!(
        sites_of(json!(null)),
        json!([to("Location", SITE), to("Location", SOMETHING)])
    );
    assert_eq!(
        sites_of(json!(SOMETHING)),
        json!([to("Location", SOMETHING)])
    );
    // One for a site they do not work at gives them nothing there.
    assert_eq!(sites_of(json!(ANOTHER_ROW)), Value::Null);
}

#[test]
fn a_role_changed_when_the_last_part_of_it_did() {
    let later = |row: &Value| with(row, json!({ "updatedAt": "2026-08-19T00:00:00.000Z" }));
    let changed = |role: &Value, user: &Value, site: &Value| {
        sent(practitioner_role(
            &read(&an_assignment()),
            &read(role),
            &read(user),
            &[read(site)],
        ))["meta"]["lastUpdated"]
            .clone()
    };
    let (role, user, site) = (a_role(), a_clinician(), works_at(SITE));

    assert_eq!(changed(&role, &user, &site), "2026-08-17T10:00:00.000Z");
    assert_eq!(
        changed(&later(&role), &user, &site),
        "2026-08-19T00:00:00.000Z"
    );
    assert_eq!(
        changed(&role, &later(&user), &site),
        "2026-08-19T00:00:00.000Z"
    );
    assert_eq!(
        changed(&role, &user, &later(&site)),
        "2026-08-19T00:00:00.000Z"
    );
}
