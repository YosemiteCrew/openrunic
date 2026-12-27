//! Objects, and the shapes built from them.

use std::collections::BTreeMap;

use openrunic_schema::{Day, Issue, Reader, read};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::support::problems;

#[derive(Debug, Default, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Person {
    #[schemars(length(min = 1))]
    family_name: String,
    #[schemars(length(min = 1))]
    preferred_name: Option<String>,
    #[schemars(length(min = 1), inner(length(min = 1)))]
    languages: Option<Vec<String>>,
    #[schemars(extend("x-null" = true))]
    pronouns: Option<String>,
    #[serde(default)]
    active: bool,
    address: Option<Address>,
}

#[derive(Debug, Default, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
struct Address {
    city: String,
    postcode: String,
}

#[test]
fn every_problem_is_reported_in_the_order_the_fields_are_declared() {
    let sent = json!({
        "nickname": "Ada",
        "address": { "city": 1 },
        "active": "yes",
        "languages": ["en", ""],
        "familyName": "",
        "Active": true,
    });
    assert_eq!(
        problems::<Person>(sent),
        [
            "familyName: Too small: expected string to have >=1 characters",
            "languages.1: Too small: expected string to have >=1 characters",
            "active: Invalid input: expected boolean, received string",
            "address.city: Invalid input: expected string, received number",
            "address.postcode: Invalid input: expected string, received undefined",
            "Unrecognized keys: \"nickname\", \"Active\"",
        ]
    );
}

#[test]
fn what_may_be_left_out_can_be() {
    let person = Person {
        family_name: "Example".to_owned(),
        ..Person::default()
    };
    assert_eq!(read(json!({ "familyName": "Example" })), Ok(person));
    assert_eq!(
        problems::<Person>(json!({ "nickname": "Ada" })),
        [
            "familyName: Invalid input: expected string, received undefined",
            "Unrecognized key: \"nickname\"",
        ]
    );
}

#[test]
fn null_is_not_the_same_as_left_out() {
    let sent = json!({ "familyName": "Example", "preferredName": null, "languages": null, "address": null });
    assert_eq!(
        problems::<Person>(sent),
        [
            "preferredName: Invalid input: expected string, received null",
            "languages: Invalid input: expected array, received null",
            "address: Invalid input: expected object, received null",
        ]
    );
}

#[test]
fn null_is_accepted_where_it_means_something() {
    let person = Person {
        family_name: "Example".to_owned(),
        ..Person::default()
    };
    let sent = json!({ "familyName": "Example", "pronouns": null });
    assert_eq!(read(sent), Ok(person));
    assert_eq!(
        problems::<Person>(json!({ "familyName": "Example", "pronouns": 1 })),
        ["pronouns: Invalid input: expected string, received number"]
    );
}

#[test]
fn something_that_is_not_an_object_is_one_problem_without_a_field() {
    let expected = |received| {
        vec![Issue {
            path: String::new(),
            message: format!("Invalid input: expected object, received {received}"),
        }]
    };
    assert_eq!(read::<Person>(json!(null)), Err(expected("null")));
    assert_eq!(read::<Person>(json!([])), Err(expected("array")));
}

#[test]
fn only_a_list_of_names_is_called_a_record() {
    #[derive(Debug, Deserialize, JsonSchema, PartialEq)]
    struct Nothing {}
    #[derive(Debug, Deserialize, JsonSchema, PartialEq)]
    struct Mixed {
        known: bool,
        #[serde(flatten)]
        others: BTreeMap<String, bool>,
    }
    let received = |kind| [format!("Invalid input: expected {kind}, received array")];
    assert_eq!(
        problems::<BTreeMap<String, bool>>(json!([])),
        received("record")
    );
    assert_eq!(problems::<Nothing>(json!([])), received("object"));
    assert_eq!(problems::<Mixed>(json!([])), received("object"));
}

/// Whoever sends a million wrong items is told so without an answer that is a hundred times as long.
#[test]
fn nobody_is_told_more_than_a_thousand_problems() {
    let wrong = vec![1; 5_000];
    assert_eq!(problems::<Vec<String>>(json!(wrong)).len(), 1_000);
    let named = wrong.iter().enumerate();
    let named: Map<_, _> = named
        .map(|(at, one)| (at.to_string(), json!(one)))
        .collect();
    let named = problems::<BTreeMap<String, String>>(named.into());
    assert_eq!(named.len(), 1_000);
}

#[test]
fn a_reader_can_be_kept_and_used_again() {
    let reader = Reader::<Address>::default();
    assert!(
        reader
            .read(json!({ "city": "Oslo", "postcode": "0150" }))
            .is_ok()
    );
    assert!(reader.read(json!({ "city": "Oslo" })).is_err());
    assert!(
        reader
            .read(json!({ "city": "Bergen", "postcode": "5003" }))
            .is_ok()
    );
}

#[test]
fn a_field_nobody_declared_is_named_as_json_would_write_it() {
    let sent = json!({ "city": "Oslo", "postcode": "0150", "a\"b\n": "secret" });
    assert_eq!(
        problems::<Address>(sent),
        ["Unrecognized key: \"a\\\"b\\n\""]
    );
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Loose {
    kept: Option<bool>,
}

#[test]
fn a_type_that_ignores_extra_fields_still_does() {
    assert_eq!(
        read(json!({ "kept": true, "extra": 1 })),
        Ok(Loose { kept: Some(true) })
    );
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Open {
    any: Value,
    object: Map<String, Value>,
    counts: BTreeMap<String, u32>,
}

#[test]
fn an_open_object_is_checked_as_far_as_it_is_described() {
    let sent = json!({ "any": null, "object": { "a": [1, {}] }, "counts": { "one": 1.0 } });
    let read = read::<Open>(sent).unwrap();
    assert_eq!(read.any, Value::Null);
    assert_eq!(read.counts.get("one"), Some(&1));
    assert_eq!(
        problems::<Open>(json!({ "object": [], "counts": { "one": 1, "two": "2" } })),
        [
            "any: Invalid input: expected nonoptional, received undefined",
            "object: Invalid input: expected record, received array",
            "counts.two: Invalid input: expected number, received string",
        ]
    );
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "mode", rename_all = "lowercase", deny_unknown_fields)]
enum Change {
    Book { slot: String },
    Move { from: String, to: String },
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Changes {
    changes: Vec<Change>,
    last: Option<Change>,
}

#[test]
fn a_shape_that_names_itself_is_checked_as_what_it_says_it_is() {
    let book = Change::Book {
        slot: "09:00".to_owned(),
    };
    assert_eq!(read(json!({ "mode": "book", "slot": "09:00" })), Ok(book));
    let sent = json!({ "changes": [
        { "mode": "move", "from": "09:00", "slot": "10:00" },
        { "mode": "cancel" },
        { "slot": "09:00" },
        "book",
    ] });
    let expected = "Invalid discriminator value. Expected 'book' | 'move'";
    assert_eq!(
        problems::<Changes>(sent),
        [
            "changes.0.to: Invalid input: expected string, received undefined".to_owned(),
            "changes.0: Unrecognized key: \"slot\"".to_owned(),
            format!("changes.1.mode: {expected}"),
            format!("changes.2.mode: {expected}"),
            "changes.3: Invalid input: expected object, received string".to_owned(),
        ]
    );
    assert_eq!(
        problems::<Changes>(json!({ "changes": [], "last": null })),
        ["last: Invalid input: expected object, received null"]
    );
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(untagged)]
enum Either {
    Named(Address),
    Count(#[schemars(range(max = 9))] u32),
    Word(#[schemars(length(min = 2))] String),
    /// Text as well, in another type: two of the same type could not be told apart by it.
    Letters(#[schemars(length(max = 0))] Box<str>),
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
struct Eithers {
    first: Either,
    second: Option<Either>,
}

#[test]
fn a_shape_that_does_not_name_itself_has_to_fit_one_of_them() {
    let address = json!({ "city": "Oslo", "postcode": "0150" });
    let read = read::<Eithers>(json!({ "first": address, "second": 2.0 })).unwrap();
    assert_eq!(read.second, Some(Either::Count(2)));
    assert_eq!(
        problems::<Eithers>(json!({ "first": { "city": "Oslo" }, "second": true })),
        ["first: Invalid input", "second: Invalid input"]
    );
    assert_eq!(problems::<Eithers>(json!({})), ["first: Invalid input"]);
}

#[test]
fn a_value_that_is_recognisably_one_shape_is_told_which_rule_it_breaks() {
    assert_eq!(
        problems::<Eithers>(json!({ "first": 10 })),
        ["first: Too big: expected number to be <=9"]
    );
    // One letter could be either kind of text, so there is no telling which was meant.
    assert_eq!(
        problems::<Eithers>(json!({ "first": "a" })),
        ["first: Invalid input"]
    );
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase")]
enum State {
    Open,
    Shut,
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(untagged)]
enum Visit {
    Booked {
        #[schemars(extend("const" = "visit"))]
        kind: Option<String>,
        state: State,
        at: String,
    },
    WalkIn {
        #[schemars(extend("const" = "visit"))]
        kind: Option<String>,
        state: State,
        queue: u32,
    },
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(untagged)]
enum Note {
    Filed {
        #[schemars(extend("const" = "filed"))]
        kind: String,
    },
    Word(String),
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(untagged)]
enum Amount {
    Count(u32),
    Said(String),
}

#[test]
fn a_shape_can_be_told_from_a_plain_value() {
    let filed = Note::Filed {
        kind: "filed".to_owned(),
    };
    assert_eq!(read(json!({ "kind": "filed" })), Ok(filed));
    assert_eq!(read(json!("filed")), Ok(Note::Word("filed".to_owned())));
    assert_eq!(read(json!(3)), Ok(Amount::Count(3)));
    assert_eq!(read(json!("some")), Ok(Amount::Said("some".to_owned())));
    assert_eq!(problems::<Note>(json!(3)), ["Invalid input"]);
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(untagged)]
enum Stay {
    Nights {
        #[schemars(extend("const" = "stay"))]
        kind: String,
        nights: u32,
    },
    Hours {
        #[schemars(extend("const" = "stay"))]
        kind: String,
        hours: u32,
    },
}

#[test]
fn a_field_every_shape_has_does_not_tell_them_apart() {
    let walk_in = Visit::WalkIn {
        kind: None,
        state: State::Shut,
        queue: 3,
    };
    assert_eq!(read(json!({ "state": "shut", "queue": 3 })), Ok(walk_in));
    let hours = Stay::Hours {
        kind: "stay".to_owned(),
        hours: 3,
    };
    assert_eq!(read(json!({ "kind": "stay", "hours": 3 })), Ok(hours));
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(untagged)]
enum Dose {
    Few(#[schemars(range(max = 10))] u32),
    Many(#[schemars(range(min = 100))] f64),
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(untagged)]
enum Sold {
    Packs(Packs),
    Units(Units),
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
struct Packs {
    #[schemars(length(max = 3))]
    lot: String,
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
struct Units {
    lot: String,
    units: u32,
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(untagged)]
enum When {
    Day(Day),
    Said(String),
}

/// The type is the first shape that can be read, whatever the limits of that one say.
#[test]
fn a_value_is_held_to_the_limits_of_the_shape_it_would_be_read_as() {
    assert_eq!(read(json!(10)), Ok(Dose::Few(10)));
    assert_eq!(
        problems::<Dose>(json!(500)),
        ["Too big: expected number to be <=10"]
    );
    // These two are not read as the first shape, because the type refuses that by itself.
    let units = Units {
        lot: "A-1234".to_owned(),
        units: 5,
    };
    assert_eq!(
        read(json!({ "lot": "A-1234", "units": 5 })),
        Ok(Sold::Units(units))
    );
    assert_eq!(
        read(json!("next week")),
        Ok(When::Said("next week".to_owned()))
    );
}

/// The type refuses the first of these for what is in it, so the second is what it becomes.
#[test]
fn a_shape_with_something_unreadable_in_it_is_passed_over() {
    #[derive(Debug, Deserialize, JsonSchema, PartialEq)]
    #[serde(untagged)]
    enum Line {
        Sale { sold: Sold },
        Note { sold: BTreeMap<String, String> },
    }
    let sold = BTreeMap::from([("lot", "A-1"), ("shelf", "3")]);
    let sent = json!({ "sold": sold });
    let sold = sold
        .into_iter()
        .map(|(name, text)| (name.to_owned(), text.to_owned()));
    assert_eq!(
        read(sent),
        Ok(Line::Note {
            sold: sold.collect()
        })
    );
}
