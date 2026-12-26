//! The description other people read.

use chrono::NaiveDate;
use openrunic_schema::document;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

/// What a patch may say.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[allow(dead_code)]
struct Patch {
    /// As the patient writes it.
    #[schemars(length(min = 1, max = 128))]
    given_name: String,
    birth_date: Option<NaiveDate>,
    #[schemars(extend("x-null" = true))]
    pronouns: Option<String>,
    sort: Option<Sort>,
    properties: Option<Nested>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[allow(dead_code)]
enum Sort {
    Asc,
    Desc,
}

#[derive(Deserialize, JsonSchema)]
#[allow(dead_code)]
struct Nested {
    kept: Option<bool>,
    always: Option<Tagged>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "kind")]
#[allow(dead_code)]
enum Tagged {
    One { a: bool },
    Two { b: bool },
}

#[test]
fn an_optional_field_is_published_as_what_it_accepts() {
    let published = document::<Patch>();
    assert_eq!(published["title"], "Patch");
    assert_eq!(published["description"], "What a patch may say.");
    assert_eq!(published["additionalProperties"], false);
    assert_eq!(published["required"], json!(["givenName"]));
    assert_eq!(
        published["properties"]["givenName"],
        json!({ "type": "string", "minLength": 1, "maxLength": 128, "description": "As the patient writes it." })
    );
    assert_eq!(
        published["properties"]["birthDate"],
        json!({ "type": "string", "format": "date" })
    );
    assert_eq!(
        published["properties"]["pronouns"],
        json!({ "type": ["string", "null"] })
    );
    assert_eq!(
        published["properties"]["sort"],
        json!({ "type": "string", "enum": ["asc", "desc"] })
    );
}

#[test]
fn an_optional_field_inside_another_is_treated_the_same() {
    let nested = &document::<Patch>()["properties"]["properties"];
    assert_eq!(nested["type"], "object");
    assert_eq!(nested["properties"]["kept"], json!({ "type": "boolean" }));
    let options = nested["properties"]["always"]["anyOf"].as_array().unwrap();
    assert_eq!(options.len(), 1);
    assert_eq!(options[0]["oneOf"].as_array().unwrap().len(), 2);
}
