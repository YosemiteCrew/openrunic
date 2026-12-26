//! Values that arrive as text, as in a query string.

use openrunic_schema::Reader;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Search {
    #[schemars(range(min = 1))]
    page: Option<u32>,
    lowest: Option<f64>,
    #[schemars(length(max = 4))]
    room: Option<String>,
}

fn value(fields: &[(&str, &str)]) -> Value {
    let owned = fields
        .iter()
        .map(|(name, text)| ((*name).to_owned(), (*text).to_owned()));
    Reader::<Search>::default().from_text(owned)
}

fn problems(fields: &[(&str, &str)]) -> Vec<String> {
    let issues = Reader::<Search>::default().read(value(fields)).err();
    let lines = issues.iter().flatten().map(ToString::to_string);
    lines.collect()
}

#[test]
fn text_becomes_a_number_only_where_a_number_is_asked_for() {
    assert_eq!(
        value(&[
            ("page", "12"),
            ("lowest", "-0.5"),
            ("room", "12"),
            ("other", "12")
        ]),
        json!({ "page": 12, "lowest": -0.5, "room": "12", "other": "12" })
    );
    assert_eq!(value(&[]), json!({}));
}

/// An address is typed by people and put together by scripts, and neither keeps to how JSON has it.
#[test]
fn a_number_may_be_typed_in_more_ways_than_json_has() {
    for page in ["5", "05", "+5", " 5", "5 ", "5.", "5.0", ".5e1"] {
        let read = Reader::<Search>::default().read(value(&[("page", page)]));
        assert_eq!(read.map(|search| search.page), Ok(Some(5)), "{page:?}");
    }
}

#[test]
fn text_that_is_no_number_is_refused_by_name() {
    for page in [
        "", " ", "two", "1,5", "1 5", "1_5", "0x10", "Infinity", "inf", "NaN", "1e400",
    ] {
        assert_eq!(
            problems(&[("page", page)]),
            ["page: Invalid input: expected number, received string"],
            "{page:?}"
        );
    }
}

#[test]
fn a_number_sent_as_text_has_to_keep_to_the_same_limits() {
    assert_eq!(
        problems(&[("page", "0"), ("room", "Garden"), ("nurse", "Ada")]),
        [
            "page: Too small: expected number to be >=1",
            "room: Too big: expected string to have <=4 characters",
            "Unrecognized key: \"nurse\"",
        ]
    );
    assert_eq!(
        problems(&[("page", "1.5")]),
        ["page: Invalid input: expected int, received number"]
    );
}

#[test]
fn what_is_not_an_object_has_no_fields_to_turn() {
    let reader = Reader::<Vec<i32>>::default();
    let fields = [("page".to_owned(), "1".to_owned())];
    assert_eq!(reader.from_text(fields), json!({ "page": "1" }));
}
