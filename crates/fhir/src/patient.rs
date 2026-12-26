//! Who a patient is.

use openrunic_database::tables::registration::{AdministrativeGender, Patient};
use serde_json::{Value, json};

use crate::{
    code::Coded,
    element::{address, coding, concept, contact, extension, given, resource, typed_identifier},
    system,
};

/// The federal categories of race and of ethnicity, which every patient's codes come under. US Core
/// wants them apart from more detailed codes, and wants to be told in words what a code says.
const CATEGORIES: [(&str, &str); 7] = [
    ("1002-5", "American Indian or Alaska Native"),
    ("2028-9", "Asian"),
    ("2054-5", "Black or African American"),
    ("2076-8", "Native Hawaiian or Other Pacific Islander"),
    ("2106-3", "White"),
    ("2135-2", "Hispanic or Latino"),
    ("2186-5", "Not Hispanic or Latino"),
];

/// Who a patient is.
///
/// Left out is what is about the record and not about the person: which site they mostly go to, whether
/// they use the portal, and how sensitive the chart is. FHIR R4 has no place for pronouns.
#[must_use]
pub fn patient(row: &Patient) -> Value {
    resource(
        "Patient",
        row.id,
        row.updated_at,
        json!({
            "extension": [
                background(system::extension::RACE, &row.race_codes),
                background(system::extension::ETHNICITY, &row.ethnicity_codes),
                extension(
                    system::extension::BIRTH_SEX,
                    "valueCode",
                    birth_sex(row.sex_at_birth),
                ),
                extension(
                    system::extension::GENDER_IDENTITY,
                    "valueCodeableConcept",
                    concept("", &row.gender_identity_code),
                ),
            ],
            "identifier": [given(
                typed_identifier("MR", system::MRN, &row.mrn),
                |mut mrn| {
                    if let Some(parts) = mrn.as_object_mut() {
                        parts.insert("use".to_owned(), json!("official"));
                    }
                    mrn
                },
            )],
            "active": row.active,
            "name": [
                {
                    "family": row.family_name,
                    "given": [row.given_name, row.middle_name],
                    "prefix": [row.prefix],
                    "suffix": [row.suffix],
                },
                given(&row.preferred_name, |name| json!({ "use": "nickname", "text": name })),
            ],
            "telecom": [
                contact("phone", &row.phone_mobile, Some("mobile")),
                contact("phone", &row.phone_home, Some("home")),
                contact("email", &row.email, None),
            ],
            "gender": row.sex_at_birth.code(),
            "birthDate": row.birth_date,
            "deceasedDateTime": row.deceased_at,
            "address": [address(
                "home",
                &[&row.address_line1, &row.address_line2],
                &row.city,
                &row.state,
                &row.postal_code,
                &row.country,
            )],
            "maritalStatus": concept(system::MARITAL_STATUS, &row.marital_status_code),
            "communication": [{ "language": concept(system::LANGUAGE, &row.language_code) }],
        }),
    )
}

/// Race or ethnicity, as US Core has it.
fn background(url: &str, codes: &[String]) -> Value {
    let name = |code: &str| {
        CATEGORIES
            .iter()
            .find(|(category, _)| *category == code)
            .map(|(_, name)| *name)
    };
    let part = |code: &String| {
        let kind = name(code).map_or("detailed", |_| "ombCategory");
        extension(
            kind,
            "valueCoding",
            coding(system::OMB_RACE_ETHNICITY, code),
        )
    };

    let mut parts: Vec<Value> = codes.iter().map(part).collect();
    let words: Vec<&str> = codes
        .iter()
        .map(|code| name(code).unwrap_or(code))
        .collect();
    parts.push(extension("text", "valueString", words.join(", ")));
    given(parts, |parts| json!({ "url": url, "extension": parts }))
}

/// The code US Core has for the sex somebody was born with.
pub(crate) const fn birth_sex(gender: AdministrativeGender) -> &'static str {
    match gender {
        AdministrativeGender::Female => "F",
        AdministrativeGender::Male => "M",
        AdministrativeGender::Other => "OTH",
        AdministrativeGender::Unknown => "UNK",
    }
}
