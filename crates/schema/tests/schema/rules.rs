//! Rules between fields, and when they are looked at.

use openrunic_schema::{Broken, Reader, Rules, read_with_rules};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Booking {
    #[schemars(length(min = 1, max = 5))]
    room: Option<String>,
    start: i32,
    end: i32,
    #[serde(default)]
    guests: Vec<Guest>,
}

#[derive(Debug, Deserialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
struct Guest {
    age: i32,
    guardian: Option<String>,
}

impl Rules for Booking {
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless(self.end > self.start, "end", "end must be after start");
        broken.unless(self.guests.len() < 3, "", "three guests are a group");
        for (index, guest) in self.guests.iter().enumerate() {
            broken.within(&format!("guests.{index}"), guest);
        }
    }
}

impl Rules for Guest {
    fn check(&self, broken: &mut Broken<'_>) {
        let has_somebody = self.age >= 18 || self.guardian.is_some();
        broken.unless(has_somebody, "guardian", "a child must have a guardian");
        broken.unless(self.age < 150, "", "nobody is that old");
    }
}

fn problems(value: Value) -> Vec<String> {
    match read_with_rules::<Booking>(value) {
        Ok(_) => Vec::new(),
        Err(issues) => issues.iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn a_rule_is_reported_at_the_field_it_names() {
    let sent =
        json!({ "start": 2, "end": 1, "guests": [{ "age": 40 }, { "age": 4 }, { "age": 200 }] });
    assert_eq!(
        problems(sent),
        [
            "end: end must be after start",
            "three guests are a group",
            "guests.1.guardian: a child must have a guardian",
            "guests.2: nobody is that old",
        ]
    );
    assert_eq!(problems(json!({ "start": 1, "end": 2 })), [""; 0]);
}

#[test]
fn nobody_is_told_more_than_a_thousand_broken_rules() {
    let guests = vec![json!({ "age": 200 }); 2_000];
    let sent = json!({ "start": 1, "end": 2, "guests": guests });
    assert_eq!(problems(sent).len(), 1_000);
}

#[test]
fn a_rule_is_reported_next_to_what_is_wrong_with_one_field() {
    let sent = json!({ "room": "Garden", "start": 2, "end": 1 });
    assert_eq!(
        problems(sent),
        [
            "room: Too big: expected string to have <=5 characters",
            "end: end must be after start",
        ]
    );
}

/// The end is not before the start when it is a word, and a guardian under a misspelled name is
/// not missing. Saying so would send somebody looking in the wrong place.
#[test]
fn rules_wait_until_every_field_is_there_and_can_be_read() {
    assert_eq!(
        problems(json!({ "start": 2, "end": "1" })),
        ["end: Invalid input: expected number, received string"]
    );
    assert_eq!(
        problems(json!({ "start": 2 })),
        ["end: Invalid input: expected number, received undefined"]
    );
    assert_eq!(
        problems(json!({ "start": 1, "end": 2, "guests": [{ "age": 4, "gardian": "Ada" }] })),
        ["guests.0: Unrecognized key: \"gardian\""]
    );
    // The type would take this one for a guardian that was left out.
    assert_eq!(
        problems(json!({ "start": 1, "end": 2, "guests": [{ "age": 4, "guardian": null }] })),
        ["guests.0.guardian: Invalid input: expected string, received null"]
    );
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
#[expect(dead_code, reason = "only whether it can be read is looked at")]
enum Contact {
    Card(Card),
    Number(i32),
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "only whether it can be read is looked at")]
struct Card {
    name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[expect(dead_code, reason = "only whether it can be read is looked at")]
struct Entry {
    contact: Contact,
}

impl Rules for Entry {
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless(false, "contact", "nobody is good enough");
    }
}

#[test]
fn a_misspelled_field_is_found_in_a_value_of_several_shapes_too() {
    let sent = |contact: Value| read_with_rules::<Entry>(json!({ "contact": contact }));
    let problems = |contact| {
        let issues = sent(contact).unwrap_err();
        issues.iter().map(ToString::to_string).collect::<Vec<_>>()
    };
    assert_eq!(
        problems(json!({ "nmae": "Ada" })),
        ["contact: Unrecognized key: \"nmae\""]
    );
    assert_eq!(
        problems(json!({ "name": "Ada" })),
        ["contact: nobody is good enough"]
    );
}

#[derive(Debug, Deserialize, JsonSchema)]
struct Dose {
    #[schemars(extend("exclusiveMinimum" = 0))]
    amount: f64,
    /// Nothing is said about it here, so nothing but the rule looks at it.
    rest: f64,
}

impl Rules for Dose {
    fn check(&self, broken: &mut Broken<'_>) {
        for (path, amount) in [("amount", self.amount), ("rest", self.rest)] {
            let kept = (0.001..100.0).contains(&amount);
            broken.unless_refused(kept, path, "expected a number from 0.001 to 100");
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
struct Doses {
    #[expect(dead_code, reason = "only what is said about it is looked at")]
    #[schemars(length(min = 1))]
    amount: String,
    doses: Vec<Dose>,
}

impl Rules for Doses {
    fn check(&self, broken: &mut Broken<'_>) {
        for (index, dose) in self.doses.iter().enumerate() {
            broken.within(&format!("doses.{index}"), dose);
        }
    }
}

#[test]
fn a_narrower_limit_does_not_repeat_what_the_description_has_refused() {
    let refused = |value: Value| -> Vec<String> {
        let issues = read_with_rules::<Dose>(value).err().unwrap_or_default();
        issues.iter().map(ToString::to_string).collect()
    };
    let too_small = "amount: Too small: expected number to be >0";
    let out_of_range = "expected a number from 0.001 to 100";
    for (amount, expected) in [
        (0.0, vec![too_small.to_owned()]),
        (-1.0, vec![too_small.to_owned()]),
        (0.0001, vec![format!("amount: {out_of_range}")]),
        (100.0, vec![format!("amount: {out_of_range}")]),
        (0.001, vec![]),
        (99.9, vec![]),
    ] {
        let sent = json!({ "amount": amount, "rest": 1 });
        assert_eq!(refused(sent), expected, "{amount}");
    }
    // Where the description says nothing, the rule says all of it.
    assert_eq!(
        refused(json!({ "amount": 1, "rest": 0 })),
        [format!("rest: {out_of_range}")]
    );
}

#[test]
fn what_was_refused_somewhere_else_does_not_keep_a_limit_quiet() {
    let sent = json!({ "amount": "", "doses": [
        { "amount": 0, "rest": 1 },
        { "amount": 500, "rest": 1 },
    ] });
    let issues = read_with_rules::<Doses>(sent).unwrap_err();
    let paths: Vec<_> = issues.iter().map(|issue| issue.path.as_str()).collect();
    assert_eq!(paths, ["amount", "doses.0.amount", "doses.1.amount"]);
}

#[test]
fn a_type_without_rules_says_so_and_is_read_as_usual() {
    #[derive(Debug, Deserialize, JsonSchema, PartialEq)]
    struct Note {
        text: String,
    }
    impl Rules for Note {}

    let note = read_with_rules(json!({ "text": "Seen." }));
    assert_eq!(
        note,
        Ok(Note {
            text: "Seen.".to_owned()
        })
    );
}

#[test]
fn reading_without_rules_looks_at_none() {
    let reader = Reader::<Booking>::default();
    assert!(reader.read(json!({ "start": 2, "end": 1 })).is_ok());
    assert!(
        reader
            .read_with_rules(json!({ "start": 2, "end": 1 }))
            .is_err()
    );
}

#[test]
fn a_stricter_description_than_the_type_has_is_kept_to() {
    #[derive(Debug, Deserialize, JsonSchema)]
    struct Open {
        name: Option<String>,
    }
    impl Rules for Open {
        fn check(&self, broken: &mut Broken<'_>) {
            broken.unless(self.name.is_some(), "name", "somebody must be named");
        }
    }
    let mut description = openrunic_schema::document::<Open>();
    let sent = json!({ "nmae": "Ada" });
    assert!(Reader::<Open>::of(&description).read(sent.clone()).is_ok());
    description["additionalProperties"] = json!(false);
    let refused = Reader::<Open>::of(&description).read_with_rules(sent);
    let refused: Vec<_> = refused
        .unwrap_err()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(refused, ["Unrecognized key: \"nmae\""]);
}
