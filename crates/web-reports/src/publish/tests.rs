use super::*;

/// What is said about a form with these fields, with the name of the field before it.
fn said(fields: &Value) -> Vec<String> {
    let version = json!({
        "id": "019f7285-e062-7000-8b30-557a9fc4e90e",
        "key": "sleep-diary",
        "version": 1,
        "status": "DRAFT",
        "title": "Sleep diary",
        "description": null,
        "bindTo": "PORTAL",
        "definition": { "fields": fields },
        "compiled": null,
        "promotionManifest": null,
        "publishedAt": null,
        "publishedById": null,
        "retiredAt": null,
        "createdAt": "2026-08-01T09:00:00.000Z",
        "updatedAt": "2026-08-01T09:00:00.000Z",
    });
    let version: DefinitionAnswer = serde_json::from_value(version).unwrap();
    let all = fields::of(&version.definition);
    let wrong = wrong(&version).into_iter();
    wrong
        .map(|(key, reason)| {
            let field = key.map(|key| format!("{}: ", called(all, &key)));
            field.unwrap_or_default() + &in_words(Language::En, all, &reason)
        })
        .collect()
}

#[test]
fn a_form_without_a_mistake_can_be_published() {
    assert!(said(&json!([{ "key": "hours", "type": "number", "label": "Hours" }])).is_empty());
}

#[test]
fn a_form_that_asks_nothing_says_so_of_the_whole() {
    let nothing = "The form asks nothing yet. Add a question to it.";
    assert_eq!(said(&json!([])), [nothing]);
    let text =
        json!({ "key": "hello", "type": "staticText", "label": "Hello", "text": "Welcome." });
    assert_eq!(said(&json!([text])), [nothing]);
}

#[test]
fn every_mistake_is_said_in_words_and_with_the_name_of_its_field() {
    let after = |field: &str| {
        json!([{
            "effect": "show",
            "when": { "kind": "compare", "field": field, "operator": "equals", "value": true },
        }])
    };
    // A rule as another program may have written it, with one answer inside of another rule.
    let waits = |answer: Value| {
        json!([{
            "effect": "show",
            "when": { "kind": "not", "of": { "kind": "any", "of": [
                { "kind": "compare", "field": "mood", "operator": "equals", "value": "good" },
                { "kind": "membership", "field": "mood", "operator": "in", "values": [answer] },
            ] } },
        }])
    };
    let hours = json!({ "key": "hours", "type": "number", "label": "Hours" });
    let group = |key: &str, fields: Value| json!({ "key": key, "type": "repeatingGroup", "label": "Nights", "fields": fields });
    for (fields, expected) in [
        (
            json!([{ "key": "1st", "type": "date", "label": "First" }]),
            "First: Its key can only have letters, digits and underscores, and begins with a letter.",
        ),
        (
            json!([hours, { "key": "hours", "type": "date", "label": "Again" }]),
            "Hours: Another field of this form has the same key.",
        ),
        (
            json!([group("nights", json!([group("deeper", json!([hours]))]))]),
            "Nights: A group cannot stand in another group.",
        ),
        (
            json!([group("nights", json!([]))]),
            "Nights: The group has no fields.",
        ),
        (
            json!([{ "key": "mood", "type": "singleSelect", "label": "Mood", "options": [] }]),
            "Mood: There is nothing to choose from.",
        ),
        (
            json!([{
                "key": "mood",
                "type": "singleSelect",
                "label": "Mood",
                "options": [{ "value": "a", "label": "Good" }, { "value": "a", "label": "Bad" }],
            }]),
            "Mood: Two choices are kept as \u{201c}a\u{201d}, so an answer could mean either.",
        ),
        (
            json!([{ "key": "rest", "type": "scale", "label": "Rest", "min": 5, "max": 5 }]),
            "Rest: The lowest number of the scale has to be below the highest.",
        ),
        (
            json!([{ "key": "why", "type": "codedValue", "label": "Why", "system": " " }]),
            "Why: It does not say which code system its codes are from.",
        ),
        (
            json!([{
                "key": "name",
                "type": "signature",
                "label": "Name",
                "promote": { "graphable": true },
            }]),
            "Name: Its answers cannot be graphed.",
        ),
        (
            json!([{ "key": "more", "type": "date", "label": "More", "conditions": after("gone") }]),
            "More: It depends on a question that is no longer in the form.",
        ),
        (
            json!([
                { "key": "top", "type": "sectionHeader", "label": "Top" },
                { "key": "more", "type": "date", "label": "More", "conditions": after("top") },
            ]),
            "More: It depends on \u{201c}Top\u{201d}, which nobody answers.",
        ),
        (
            json!([
                group("nights", json!([{ "key": "slept", "type": "boolean", "label": "Slept" }])),
                { "key": "more", "type": "date", "label": "More", "conditions": after("slept") },
            ]),
            "More: It depends on \u{201c}Slept\u{201d}, which is answered several times in a group.",
        ),
        (
            json!([{
                "key": "more",
                "type": "date",
                "label": "More",
                "conditions": [{ "effect": "show", "when": { "kind": "all", "of": [] } }],
            }]),
            "More: Its rule says nothing.",
        ),
        (
            json!([
                { "key": "one", "type": "boolean", "label": "One", "conditions": after("two") },
                { "key": "two", "type": "boolean", "label": "Two", "conditions": after("one") },
            ]),
            "One: Whether it is shown depends on itself: One, Two, One.",
        ),
        (
            json!([
                { "key": "mood", "type": "multiSelect", "label": "Mood", "options": [{ "value": "good", "label": "Good" }] },
                { "key": "more", "type": "date", "label": "More", "conditions": waits(json!("bad")) },
            ]),
            "More: It depends on a choice of \u{201c}Mood\u{201d} that is no longer there.",
        ),
        (
            json!([hours, { "key": "odd", "type": "hologram", "label": "Odd" }]),
            "Odd: The form engine cannot read it. Remove the field and add it again.",
        ),
    ] {
        assert_eq!(said(&fields), [expected]);
    }
}

#[test]
fn a_field_in_a_group_is_reached_through_the_group() {
    let all = json!([
        { "key": "first", "type": "date", "label": "First" },
        { "key": "nights", "type": "repeatingGroup", "label": "Nights", "fields": [
            { "key": "slept", "type": "boolean", "label": "Slept" },
        ] },
    ]);
    let all = all.as_array().unwrap();
    for (key, opens) in [
        ("first", "first"),
        ("nights", "nights"),
        ("slept", "nights"),
        ("gone", "gone"),
    ] {
        assert_eq!(around(all, key), opens);
    }
}
