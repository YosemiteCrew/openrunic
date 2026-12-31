//! Who speaks for a patient, who pays for them, and the papers they bring.

use openrunic_database::tables::registration::{
    Coverage, CoverageRank, Document, RelatedPerson, SensitivityClass,
};
use serde_json::{Value, json};

use crate::{
    code::Coded,
    element::{
        address, code, coding, concept, contact, extension, given, money, reference, resource, used,
    },
    system,
};

/// Somebody who belongs to the patient: a parent, a guardian, whoever to call in an emergency.
#[must_use]
pub fn related_person(row: &RelatedPerson) -> Value {
    // FHIR has one list for who somebody is to the patient and what they may do. What the practice
    // recorded comes first, and a role is added only when that does not already say it.
    let role = |held: bool, code: &str| {
        (held && row.relationship_code != code).then(|| concept(system::RELATIONSHIP, code))
    };

    resource(
        "RelatedPerson",
        row.id,
        row.updated_at,
        json!({
            "extension": [extension(
                system::extension::PORTAL_PROXY,
                "valueBoolean",
                row.is_portal_proxy.then_some(true),
            )],
            "active": row.active,
            "patient": reference("Patient", row.patient_id),
            "relationship": [
                {
                    "coding": [coding(system::RELATIONSHIP, &row.relationship_code)],
                    "text": row.relationship_text,
                },
                role(row.is_guardian, "GUARD"),
                role(row.is_emergency_contact, "ECON"),
            ],
            "name": [used(
                json!({ "family": row.family_name, "given": [row.given_name] }),
                "official",
            )],
            "telecom": [
                contact("phone", &row.phone, None),
                contact("email", &row.email, None),
            ],
            "address": [address(
                "home",
                &[&row.address_line1],
                &row.city,
                &row.state,
                &row.postal_code,
                &row.country,
            )],
        }),
    )
}

/// An insurance policy, and whether it pays first, second or third.
///
/// The name and birth date of whoever holds the policy are left out, because FHIR has a reference
/// there and we have nobody to refer to. So is whether the practice accepts what the insurer pays,
/// which FHIR has in the insurer's answer and not here.
#[must_use]
pub fn coverage(row: &Coverage) -> Value {
    let class = |kind: &str, value: &Option<String>| {
        given(
            value,
            |value| json!({ "type": concept(system::COVERAGE_CLASS, kind), "value": value }),
        )
    };
    let cost = |kind: &str, cents: Option<i32>| {
        cents.map(
            |cents| json!({ "type": concept(system::COPAY_TYPE, kind), "valueMoney": money(cents) }),
        )
    };

    resource(
        "Coverage",
        row.id,
        row.updated_at,
        json!({
            "status": row.status.code(),
            "subscriberId": row.member_id,
            "beneficiary": reference("Patient", row.patient_id),
            "relationship":
                concept(system::SUBSCRIBER_RELATIONSHIP, &row.subscriber_relationship_code),
            "period": { "start": row.effective_from, "end": row.effective_to },
            "payor": [reference("Organization", row.payer_id)],
            "class": [class("group", &row.group_number), class("plan", &row.plan_name)],
            "order": match row.rank {
                CoverageRank::Primary => 1,
                CoverageRank::Secondary => 2,
                CoverageRank::Tertiary => 3,
            },
            "costToBeneficiary": [
                cost("copay", row.copay_cents),
                cost("deductible", row.deductible_cents),
            ],
        }),
    )
}

/// A paper in a patient's chart: what it is, not what is in it.
///
/// Where the file is stored never leaves here. Who filed it and when, and how long it is kept, is how
/// the practice handles its paper. Why it was marked as an error is the practice's to know, and which
/// document replaced it FHIR says the other way round, on the one that did.
#[must_use]
pub fn document_reference(row: &Document) -> Value {
    resource(
        "DocumentReference",
        row.id,
        row.updated_at,
        json!({
            "extension": [
                extension(system::extension::LOCAL_STATUS, "valueCode", row.status.unsaid()),
                extension(system::extension::DOCUMENT_SOURCE, "valueCode", row.source),
            ],
            "status": row.status.code(),
            "type": concept(system::LOINC, &row.category),
            "subject": reference("Patient", row.patient_id),
            "date": row.received_at,
            "securityLabel": [confidentiality(row.sensitivity_class)],
            "content": [{ "attachment": {
                // `hash` is a SHA-1 in FHIR R4, and ours is not one.
                "extension":
                    [extension(system::extension::DOCUMENT_DIGEST, "valueString", &row.sha256)],
                "contentType": code(&row.content_type),
                "url": format!("Binary/{}", row.id),
                "size": row.byte_size,
                "title": row.title,
            } }],
            "context": { "encounter": [reference("Encounter", row.encounter_id)] },
        }),
    )
}

fn confidentiality(class: SensitivityClass) -> Value {
    concept(system::CONFIDENTIALITY, class.code())
}
