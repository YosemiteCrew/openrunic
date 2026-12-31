use openrunic_database::tables::registration as tables;
use openrunic_fhir::{coverage, document_reference, related_person};
use serde_json::{Value, json};

use crate::support::{
    CHANGED, CLINICIAN, PATIENT, ROW, SOMETHING, VISIT, lost, read, row, sent, sparse, to, with,
};

fn a_mother() -> Value {
    row(json!({
        "patientId": PATIENT,
        "relationshipCode": "MTH",
        "relationshipText": "Mother, lives nearby",
        "givenName": "Testina",
        "familyName": "Patientsson",
        "phone": "+1-555-0100",
        "email": "testina@example.org",
        "addressLine1": "1 Example Street",
        "city": "Springfield",
        "state": "IL",
        "postalCode": "62701",
        "country": "US",
        "isGuardian": true,
        "isEmergencyContact": true,
        "isPortalProxy": true,
        "active": true,
    }))
}

fn a_policy() -> Value {
    row(json!({
        "patientId": PATIENT,
        "payerId": SOMETHING,
        "rank": "PRIMARY",
        "status": "ACTIVE",
        "memberId": "MEM-0001",
        "groupNumber": "GRP-1",
        "planName": "Example Plan",
        "subscriberRelationshipCode": "child",
        "subscriberGivenName": "Testina",
        "subscriberFamilyName": "Patientsson",
        "subscriberBirthDate": "1980-01-01",
        "effectiveFrom": "2026-01-01",
        "effectiveTo": "2026-12-31",
        "copayCents": 2550,
        "deductibleCents": 100_000,
        "acceptAssignment": true,
    }))
}

fn a_letter() -> Value {
    row(json!({
        "patientId": PATIENT,
        "encounterId": VISIT,
        "category": "11488-4",
        "title": "Letter from the cardiologist",
        "storageKey": "documents/1",
        "contentType": "application/pdf",
        "sha256": "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "byteSize": 18000,
        "source": "FAX",
        "status": "FILED",
        "sensitivityClass": "RESTRICTED",
        "receivedAt": "2026-08-17T08:00:00.000Z",
        "filedAt": "2026-08-17T08:10:00.000Z",
        "filedById": CLINICIAN,
        "supersededById": SOMETHING,
        "errorReason": "Wrong patient",
        "expiresAt": "2036-08-17T08:00:00.000Z",
    }))
}

/// The kind of a file is a code in FHIR as well.
#[test]
fn the_kind_of_a_file_has_no_blanks_around_it() {
    let row = with(&a_letter(), json!({ "contentType": "application/pdf " }));
    let letter = sent(document_reference(&read(&row)));
    let file = &letter["content"][0]["attachment"];
    assert_eq!(file["contentType"], "application/pdf");
}

#[test]
fn a_mother_is_a_related_person() {
    let row = a_mother();

    assert_eq!(
        sent(related_person(&read(&row))),
        json!({
            "resourceType": "RelatedPerson",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "extension": [{
                "url": "https://openrunic.org/fhir/StructureDefinition/related-person-portal-proxy",
                "valueBoolean": true,
            }],
            "active": true,
            "patient": to("Patient", PATIENT),
            "relationship": [
                {
                    "coding": [{
                        "system": "http://terminology.hl7.org/CodeSystem/v3-RoleCode",
                        "code": "MTH",
                    }],
                    "text": "Mother, lives nearby",
                },
                {
                    "coding": [{
                        "system": "http://terminology.hl7.org/CodeSystem/v3-RoleCode",
                        "code": "GUARD",
                    }],
                },
                {
                    "coding": [{
                        "system": "http://terminology.hl7.org/CodeSystem/v3-RoleCode",
                        "code": "ECON",
                    }],
                },
            ],
            "name": [{ "use": "official", "family": "Patientsson", "given": ["Testina"] }],
            "telecom": [
                { "system": "phone", "value": "+1-555-0100" },
                { "system": "email", "value": "testina@example.org" },
            ],
            "address": [{
                "line": ["1 Example Street"],
                "city": "Springfield",
                "state": "IL",
                "postalCode": "62701",
                "country": "US",
                "use": "home",
            }],
        })
    );
    assert_eq!(lost(&row, related_person), ["createdAt", "tenantId"]);
    // A country is all there is of an address that nobody gave.
    assert_eq!(
        lost(&sparse::<tables::RelatedPerson>(&row), related_person),
        ["country", "createdAt", "tenantId"]
    );
}

#[test]
fn only_somebody_who_may_use_the_portal_is_said_to() {
    let row = with(&a_mother(), json!({ "isPortalProxy": false }));

    assert_eq!(sent(related_person(&read(&row))).get("extension"), None);
}

#[test]
fn somebody_whose_name_nobody_knows_has_none() {
    let row = with(&a_mother(), json!({ "givenName": "", "familyName": "" }));

    assert_eq!(sent(related_person(&read(&row))).get("name"), None);
}

#[test]
fn a_role_that_was_recorded_is_not_said_twice() {
    let roles_of = |columns: Value| {
        let person = sent(related_person(&read(&with(&a_mother(), columns))));
        let roles = person["relationship"].as_array().unwrap().iter();
        roles
            .map(|role| role["coding"][0]["code"].clone())
            .collect::<Value>()
    };

    assert_eq!(
        roles_of(json!({ "relationshipCode": "GUARD" })),
        json!(["GUARD", "ECON"])
    );
    assert_eq!(
        roles_of(json!({ "relationshipCode": "ECON" })),
        json!(["ECON", "GUARD"])
    );
    assert_eq!(
        roles_of(json!({ "isGuardian": false, "isEmergencyContact": false })),
        json!(["MTH"])
    );
}

#[test]
fn a_relationship_nobody_coded_is_said_in_words() {
    let row = with(&a_mother(), json!({ "relationshipCode": "" }));

    assert_eq!(
        sent(related_person(&read(&row)))["relationship"][0],
        json!({ "text": "Mother, lives nearby" })
    );
}

#[test]
fn a_policy_is_a_coverage() {
    let row = a_policy();

    assert_eq!(
        sent(coverage(&read(&row))),
        json!({
            "resourceType": "Coverage",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "status": "active",
            "subscriberId": "MEM-0001",
            "beneficiary": to("Patient", PATIENT),
            "relationship": {
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/subscriber-relationship",
                    "code": "child",
                }],
            },
            "period": { "start": "2026-01-01", "end": "2026-12-31" },
            "payor": [to("Organization", SOMETHING)],
            "class": [
                {
                    "type": {
                        "coding": [{
                            "system": "http://terminology.hl7.org/CodeSystem/coverage-class",
                            "code": "group",
                        }],
                    },
                    "value": "GRP-1",
                },
                {
                    "type": {
                        "coding": [{
                            "system": "http://terminology.hl7.org/CodeSystem/coverage-class",
                            "code": "plan",
                        }],
                    },
                    "value": "Example Plan",
                },
            ],
            "order": 1,
            "costToBeneficiary": [
                {
                    "type": {
                        "coding": [{
                            "system": "http://terminology.hl7.org/CodeSystem/coverage-copay-type",
                            "code": "copay",
                        }],
                    },
                    "valueMoney": { "value": 25.5, "currency": "USD" },
                },
                {
                    "type": {
                        "coding": [{
                            "system": "http://terminology.hl7.org/CodeSystem/coverage-copay-type",
                            "code": "deductible",
                        }],
                    },
                    "valueMoney": { "value": 1000, "currency": "USD" },
                },
            ],
        })
    );
    let left_out = [
        "acceptAssignment",
        "createdAt",
        "subscriberBirthDate",
        "subscriberFamilyName",
        "subscriberGivenName",
        "tenantId",
    ];
    assert_eq!(lost(&row, coverage), left_out);
    assert_eq!(lost(&sparse::<tables::Coverage>(&row), coverage), left_out);
}

#[test]
fn the_policy_that_pays_first_is_number_one() {
    let order_of = |rank: &str| {
        sent(coverage(&read(&with(&a_policy(), json!({ "rank": rank })))))["order"].clone()
    };

    assert_eq!(order_of("PRIMARY"), 1);
    assert_eq!(order_of("SECONDARY"), 2);
    assert_eq!(order_of("TERTIARY"), 3);
}

#[test]
fn nothing_to_pay_is_not_the_same_as_not_known() {
    let costs_of = |cents: Value| {
        let row = with(
            &a_policy(),
            json!({ "copayCents": cents, "deductibleCents": null }),
        );
        sent(coverage(&read(&row)))["costToBeneficiary"].clone()
    };

    assert_eq!(
        costs_of(json!(0))[0]["valueMoney"],
        json!({ "value": 0, "currency": "USD" })
    );
    assert_eq!(costs_of(json!(null)), Value::Null);
}

#[test]
fn a_letter_is_a_document_reference() {
    let row = a_letter();

    assert_eq!(
        sent(document_reference(&read(&row))),
        json!({
            "resourceType": "DocumentReference",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "extension": [
                {
                    "url": "https://openrunic.org/fhir/StructureDefinition/local-status",
                    "valueCode": "FILED",
                },
                {
                    "url": "https://openrunic.org/fhir/StructureDefinition/document-source",
                    "valueCode": "FAX",
                },
            ],
            "status": "current",
            "type": { "coding": [{ "system": "http://loinc.org", "code": "11488-4" }] },
            "subject": to("Patient", PATIENT),
            "date": "2026-08-17T08:00:00.000Z",
            "securityLabel": [{
                "coding": [{
                    "system": "http://terminology.hl7.org/CodeSystem/v3-Confidentiality",
                    "code": "R",
                }],
            }],
            "content": [{
                "attachment": {
                    "extension": [{
                        "url": "https://openrunic.org/fhir/StructureDefinition/document-sha256",
                        "valueString": "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
                    }],
                    "contentType": "application/pdf",
                    "url": format!("Binary/{ROW}"),
                    "size": 18000,
                    "title": "Letter from the cardiologist",
                },
            }],
            "context": { "encounter": [to("Encounter", VISIT)] },
        })
    );
    let left_out = [
        "createdAt",
        "errorReason",
        "expiresAt",
        "filedAt",
        "filedById",
        "storageKey",
        "supersededById",
        "tenantId",
    ];
    assert_eq!(lost(&row, document_reference), left_out);
    assert_eq!(
        lost(&sparse::<tables::Document>(&row), document_reference),
        left_out
    );
}

#[test]
fn where_a_document_is_stored_is_nowhere_in_it() {
    let written = sent(document_reference(&read(&a_letter()))).to_string();

    assert!(!written.contains("documents/1"));
}
