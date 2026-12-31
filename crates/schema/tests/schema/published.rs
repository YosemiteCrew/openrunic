//! The description other people read.

use openrunic_schema::{Day, document, document_as_written};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What a patch may say.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[expect(dead_code, reason = "only what is published about it is looked at")]
struct Patch {
    /// As the patient writes it.
    #[schemars(length(min = 1, max = 128))]
    given_name: String,
    birth_date: Option<Day>,
    #[schemars(extend("x-null" = true))]
    pronouns: Option<String>,
    sort: Option<Sort>,
    properties: Option<Nested>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Sort {
    Asc,
    Desc,
}

#[derive(Deserialize, JsonSchema)]
#[expect(dead_code, reason = "only what is published about it is looked at")]
struct Nested {
    kept: Option<bool>,
    always: Option<Tagged>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "kind")]
#[expect(dead_code, reason = "only what is published about it is looked at")]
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

#[derive(Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum Status {
    /// Somebody still has to look at it.
    Open,
    /// Nobody has to.
    InHand,
    /// It is over.
    Done,
}

/// A menu can be made of a list of values, and not of three shapes that are one value each.
#[test]
fn a_list_of_values_with_comments_is_published_as_a_list() {
    #[derive(Deserialize, JsonSchema)]
    #[expect(dead_code, reason = "only what is published about it is looked at")]
    struct Task {
        status: Status,
        former: Option<Status>,
    }
    let list = json!({ "type": "string", "enum": ["OPEN", "IN_HAND", "DONE"] });
    let published = document::<Task>();
    assert_eq!(published["properties"]["status"], list);
    assert_eq!(
        published["properties"]["former"],
        json!({ "anyOf": [list] })
    );
}

#[test]
fn values_with_and_without_a_comment_are_one_list() {
    #[derive(Deserialize, JsonSchema)]
    enum Size {
        Small,
        Medium,
        /// Two parcels.
        Large,
    }
    assert_eq!(
        document::<Size>()["enum"],
        json!(["Small", "Medium", "Large"])
    );
}

#[test]
fn shapes_that_are_not_a_fixed_value_stay_shapes() {
    let tagged = document::<Tagged>();
    assert_eq!(tagged["oneOf"].as_array().unwrap().len(), 2);
    assert_eq!(tagged.get("enum"), None);
}

/// Whoever reads an answer may rely on every field that is always there, with or without something
/// in it.
#[test]
fn an_answer_is_published_as_it_is_written() {
    #[derive(JsonSchema, Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Answer {
        id: String,
        cancel_reason: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        note: Option<String>,
        status: Option<Status>,
    }
    let published = document_as_written::<Answer>();
    assert_eq!(
        published["required"],
        json!(["id", "cancelReason", "status"])
    );
    let fields = &published["properties"];
    assert_eq!(fields["cancelReason"]["type"], json!(["string", "null"]));
    assert_eq!(fields["note"], json!({ "type": "string" }));
    assert_eq!(fields["status"]["anyOf"][1], json!({ "type": "null" }));
}
