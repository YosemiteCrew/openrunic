use openrunic_database::tables::registration::Patient;
use openrunic_fhir::{patient, read_patient};
use serde_json::{Value, json};

use crate::support::{
    CHANGED, PATIENT, ROW, SITE, lost, now, read, row, sent, sparse, values, with,
};

fn a_patient() -> Value {
    row(json!({
        "mrn": "OR-100482",
        "primaryFacilityId": SITE,
        "givenName": "Testina",
        "middleName": "Q",
        "familyName": "Patientsson",
        "prefix": "Ms",
        "suffix": "III",
        "preferredName": "Tess",
        "birthDate": "1994-03-02",
        "deceasedAt": "2026-01-01T14:20:00.000Z",
        "sexAtBirth": "FEMALE",
        "genderIdentityCode": "446141000124107",
        "pronouns": "she/her",
        "raceCodes": ["2106-3", "2108-9"],
        "ethnicityCodes": ["2186-5"],
        "languageCode": "de",
        "maritalStatusCode": "M",
        "email": "testina@example.org",
        "phoneMobile": "+1-555-0100",
        "phoneHome": "+1-555-0101",
        "addressLine1": "1 Example Street",
        "addressLine2": "Flat 2",
        "city": "Springfield",
        "state": "IL",
        "postalCode": "62701",
        "country": "DE",
        "sensitivityClass": "RESTRICTED",
        "portalEnabled": true,
        "active": false,
    }))
}

/// What a patient leaves out: how the practice handles the record, and what R4 has no place for.
const LEFT_OUT: [&str; 6] = [
    "createdAt",
    "portalEnabled",
    "primaryFacilityId",
    "pronouns",
    "sensitivityClass",
    "tenantId",
];

#[test]
fn a_patient_is_a_patient() {
    let row = a_patient();

    assert_eq!(
        sent(patient(&read(&row))),
        json!({
            "resourceType": "Patient",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "extension": [
                {
                    "url": "http://hl7.org/fhir/us/core/StructureDefinition/us-core-race",
                    "extension": [
                        {
                            "url": "ombCategory",
                            "valueCoding": {
                                "system": "urn:oid:2.16.840.1.113883.6.238",
                                "code": "2106-3",
                            },
                        },
                        {
                            "url": "detailed",
                            "valueCoding": {
                                "system": "urn:oid:2.16.840.1.113883.6.238",
                                "code": "2108-9",
                            },
                        },
                        { "url": "text", "valueString": "White, 2108-9" },
                    ],
                },
                {
                    "url": "http://hl7.org/fhir/us/core/StructureDefinition/us-core-ethnicity",
                    "extension": [
                        {
                            "url": "ombCategory",
                            "valueCoding": {
                                "system": "urn:oid:2.16.840.1.113883.6.238",
                                "code": "2186-5",
                            },
                        },
                        { "url": "text", "valueString": "Not Hispanic or Latino" },
                    ],
                },
                {
                    "url": "http://hl7.org/fhir/us/core/StructureDefinition/us-core-birthsex",
                    "valueCode": "F",
                },
                {
                    "url": "http://hl7.org/fhir/us/core/StructureDefinition/us-core-genderIdentity",
                    "valueCodeableConcept": { "coding": [{ "code": "446141000124107" }] },
                },
            ],
            "identifier": [{
                "type": {
                    "coding": [{
                        "system": "http://terminology.hl7.org/CodeSystem/v2-0203",
                        "code": "MR",
                    }],
                },
                "system": "https://openrunic.org/fhir/sid/mrn",
                "value": "OR-100482",
                "use": "official",
            }],
            "active": false,
            "name": [
                {
                    "family": "Patientsson",
                    "given": ["Testina", "Q"],
                    "prefix": ["Ms"],
                    "suffix": ["III"],
                },
                { "use": "nickname", "text": "Tess" },
            ],
            "telecom": [
                { "system": "phone", "value": "+1-555-0100", "use": "mobile" },
                { "system": "phone", "value": "+1-555-0101", "use": "home" },
                { "system": "email", "value": "testina@example.org" },
            ],
            "gender": "female",
            "birthDate": "1994-03-02",
            "deceasedDateTime": "2026-01-01T14:20:00.000Z",
            "address": [{
                "line": ["1 Example Street", "Flat 2"],
                "city": "Springfield",
                "state": "IL",
                "postalCode": "62701",
                "country": "DE",
                "use": "home",
            }],
            "maritalStatus": {
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/v3-MaritalStatus",
                    "code": "M",
                }],
            },
            "communication": [{
                "language": { "coding": [{ "system": "urn:ietf:bcp:47", "code": "de" }] },
            }],
        })
    );
    assert_eq!(lost(&row, patient), LEFT_OUT);

    // A country is all there is of an address that nobody gave.
    let mut left_out = LEFT_OUT.to_vec();
    left_out.insert(0, "country");
    assert_eq!(lost(&sparse::<Patient>(&row), patient), left_out);
}

#[test]
fn a_patient_nobody_knows_much_about_is_still_a_valid_one() {
    let row = with(
        &sparse::<Patient>(&a_patient()),
        json!({ "languageCode": "" }),
    );

    assert_eq!(
        sent(patient(&read(&row))),
        json!({
            "resourceType": "Patient",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "extension": [{
                "url": "http://hl7.org/fhir/us/core/StructureDefinition/us-core-birthsex",
                "valueCode": "F",
            }],
            "identifier": [{
                "type": {
                    "coding": [{
                        "system": "http://terminology.hl7.org/CodeSystem/v2-0203",
                        "code": "MR",
                    }],
                },
                "system": "https://openrunic.org/fhir/sid/mrn",
                "value": "OR-100482",
                "use": "official",
            }],
            "active": false,
            "name": [{ "family": "Patientsson", "given": ["Testina"] }],
            "gender": "female",
            "birthDate": "1994-03-02",
        })
    );
}

#[test]
fn sex_at_birth_is_said_twice() {
    let said = |sex: &str| {
        let row = with(
            &sparse::<Patient>(&a_patient()),
            json!({ "sexAtBirth": sex }),
        );
        let patient = sent(patient(&read(&row)));
        (
            patient["gender"].clone(),
            patient["extension"][0]["valueCode"].clone(),
        )
    };

    for (sex, gender, code) in [
        ("FEMALE", "female", "F"),
        ("MALE", "male", "M"),
        ("OTHER", "other", "OTH"),
        ("UNKNOWN", "unknown", "UNK"),
    ] {
        assert_eq!(said(sex), (json!(gender), json!(code)));
    }
}

#[test]
fn race_and_ethnicity_are_said_in_words_as_well() {
    let race = |codes: Value| {
        let row = with(
            &sparse::<Patient>(&a_patient()),
            json!({ "raceCodes": codes }),
        );
        sent(patient(&read(&row)))["extension"][0]["extension"].clone()
    };
    let words_for = |codes: Value| {
        let race = race(codes);
        race.as_array().unwrap().last().unwrap()["valueString"].clone()
    };

    for (code, words) in [
        ("1002-5", "American Indian or Alaska Native"),
        ("2028-9", "Asian"),
        ("2054-5", "Black or African American"),
        ("2076-8", "Native Hawaiian or Other Pacific Islander"),
        ("2106-3", "White"),
        ("2135-2", "Hispanic or Latino"),
        ("2186-5", "Not Hispanic or Latino"),
    ] {
        assert_eq!(words_for(json!([code])), words);
    }
    // No terminology comes with openrunic, so a more detailed code is all there is to say.
    assert_eq!(words_for(json!(["2028-9", "2034-7"])), "Asian, 2034-7");
    assert_eq!(words_for(json!(["", "2028-9", ""])), "Asian");
    // Nor is one more detailed because somebody has copied a blank along with it.
    assert_eq!(race(json!([" 2028-9"])), race(json!(["2028-9"])));
}

#[test]
fn what_was_written_can_be_read_back() {
    let carried = |row: &Value| {
        let mut columns = row.as_object().unwrap().clone();
        columns.retain(|name, value| {
            !LEFT_OUT.contains(&name.as_str())
                && !["id", "updatedAt"].contains(&name.as_str())
                && !value.is_null()
                && *value != json!([])
        });
        Value::Object(columns)
    };
    let row = a_patient();

    for column in row.as_object().unwrap().keys() {
        for value in values::<Patient>(&row, column) {
            let mut changed = row.clone();
            changed[column] = value;
            // Whatever the column cannot hold is not a patient.
            let Ok(known) = serde_json::from_value::<Patient>(changed) else {
                continue;
            };
            if known.address_line1.is_none() {
                continue; // The next test is about that.
            }
            let written = sent(patient(&known));

            assert_eq!(
                read_patient(written, now()),
                Ok(carried(&sent(&known))),
                "{column}"
            );
        }
    }
}

/// A program that sends the day of a death gets that day back. With a time it would be the day before to anybody in America.
#[test]
fn a_death_of_which_only_the_day_is_known_has_that_day_and_no_time() {
    let known = with(
        &a_patient(),
        json!({ "deceasedAt": "2026-01-01T00:00:00.000Z" }),
    );
    let sent = sent(patient(&read(&known)));
    assert_eq!(sent["deceasedDateTime"], "2026-01-01");
    let columns = read_patient(sent, now()).unwrap();
    assert_eq!(columns["deceasedAt"], "2026-01-01T00:00:00Z");
}

#[test]
fn a_second_line_of_an_address_without_a_first_is_the_only_one() {
    let row = with(&a_patient(), json!({ "addressLine1": null }));
    let read = read_patient(sent(patient(&read(&row))), now()).unwrap();

    assert_eq!(read["addressLine1"], "Flat 2");
    assert_eq!(read.get("addressLine2"), None);
}

#[test]
fn a_patient_is_referred_to_the_way_every_resource_is() {
    // One reference written out, so that the helper the other tests use is not the only one to say so.
    assert_eq!(
        crate::support::to("Patient", PATIENT),
        json!({
            "type": "Patient",
            "reference": "Patient/019f7285-0000-7000-8000-000000000004",
        })
    );
}
