//! What makes a form, and what is refused before anybody can fill it in.

use openrunic_forms_engine::{CompileError, Definition, Field, Form, Mistake};
use serde_json::{Value, json};

use crate::support::{
    answers, definition, form, intake, intake_form, mistakes, ticked, while_answered, while_ticked,
};

#[test]
fn a_definition_is_written_as_it_was_read() {
    let read: Definition = serde_json::from_value(intake()).unwrap();
    assert_eq!(serde_json::to_value(read).unwrap(), intake());

    // Conditions are in none of its fields.
    let every_test = json!([
        { "key": "asked", "label": "Asked", "type": "boolean" },
        { "key": "told", "label": "Told", "conditions": [
            { "effect": "show", "when": { "kind": "all", "of": [
                { "kind": "any", "of": [ticked("asked")] },
                { "kind": "not", "of": ticked("asked") }] } },
            { "effect": "hide", "when":
                { "kind": "membership", "field": "asked", "operator": "notIn", "values": ["a", 2.0] } },
            { "effect": "require", "when":
                { "kind": "ordering", "field": "asked", "operator": "lessThanOrEqual", "value": 3.0 } },
            { "effect": "optional", "when":
                { "kind": "presence", "field": "asked", "operator": "isEmpty" } }],
          "type": "shortText" },
    ]);
    let read = definition(every_test.clone());
    assert_eq!(serde_json::to_value(read.fields).unwrap(), every_test);
}

#[test]
fn a_member_that_is_null_was_left_out() {
    let nulls = json!([
        { "key": "a", "label": "A", "type": "shortText", "maxLength": null, "placeholder": null,
          "helpText": null, "layout": null, "conditions": null, "required": null, "promote": null },
        { "key": "b", "label": "B", "type": "longText", "maxLength": null, "rows": null,
          "layout": { "columnSpan": null, "density": null, "pageBreakBefore": null },
          "promote": { "graphable": null, "searchable": null, "reportable": null } },
        { "key": "c", "label": "C", "type": "number", "unit": null, "min": null, "max": null,
          "step": null, "integer": null },
        { "key": "d", "label": "D", "type": "multiSelect", "options": [], "minSelected": null,
          "maxSelected": null },
        { "key": "e", "label": "E", "type": "scale", "min": 0, "max": 10, "step": null,
          "minLabel": null, "maxLabel": null },
        { "key": "f", "label": "F", "type": "signature", "signerRole": null },
        { "key": "g", "label": "G", "type": "fileReference", "accept": null },
        { "key": "h", "label": "H", "type": "codedValue", "system": "http://loinc.org",
          "valueSet": null, "options": null },
        { "key": "i", "label": "I", "type": "sectionHeader", "level": null },
        { "key": "j", "label": "J", "type": "repeatingGroup", "fields": [], "minRepeats": null,
          "maxRepeats": null },
    ]);
    let left_out = json!([
        { "key": "a", "label": "A", "type": "shortText" },
        { "key": "b", "label": "B", "type": "longText", "layout": {} },
        { "key": "c", "label": "C", "type": "number" },
        { "key": "d", "label": "D", "type": "multiSelect", "options": [] },
        { "key": "e", "label": "E", "type": "scale", "min": 0, "max": 10 },
        { "key": "f", "label": "F", "type": "signature" },
        { "key": "g", "label": "G", "type": "fileReference" },
        { "key": "h", "label": "H", "type": "codedValue", "system": "http://loinc.org" },
        { "key": "i", "label": "I", "type": "sectionHeader" },
        { "key": "j", "label": "J", "type": "repeatingGroup", "fields": [] },
    ]);
    let read = definition(nulls);
    assert_eq!(serde_json::to_value(read.fields).unwrap(), left_out);
}

#[test]
fn a_whole_number_in_a_definition_can_have_a_point_and_no_fraction() {
    for (kind, members) in [
        ("shortText", &["maxLength"][..]),
        ("longText", &["maxLength", "rows"]),
        ("multiSelect", &["minSelected", "maxSelected"]),
        ("scale", &["min", "max", "step"]),
        ("sectionHeader", &["level"]),
        ("repeatingGroup", &["minRepeats", "maxRepeats"]),
    ] {
        for member in members {
            let read = |number: Value| {
                let mut field = json!({ "key": "one", "label": "One", "type": kind, "min": 0,
                                        "max": 9, "options": [], "fields": [] });
                field[*member] = number;
                serde_json::from_value::<Field>(field)
            };
            let written = serde_json::to_value(read(json!(10.0)).unwrap()).unwrap();
            assert_eq!(written[*member], json!(10), "{member} of {kind}");
            for other in [json!(2.5), json!("10")] {
                assert!(read(other).is_err(), "{member} of {kind}");
            }
        }
    }
    let endless = json!({ "key": "one", "label": "One", "type": "scale", "min": 0, "max": 1e300 });
    let form = form(json!([endless]));
    assert_eq!(form.check(&answers(json!({ "one": 1_000_000 }))), Ok(()));
}

#[test]
fn a_kind_of_field_nobody_has_heard_of_is_refused() {
    let read = serde_json::from_value::<Definition>(json!({
        "key": "fixture", "version": 1, "title": "Fixture form", "bindTo": "PATIENT",
        "fields": [{ "key": "smokes", "label": "Smokes", "type": "code" }],
    }));
    let refused = read.unwrap_err().to_string();
    assert!(refused.contains("unknown variant `code`"), "{refused}");
}

#[test]
fn the_fields_come_in_the_order_of_the_page_and_a_group_before_its_own() {
    let form = intake_form();
    let keys: Vec<_> = form
        .fields()
        .map(|placed| placed.field.key.as_str())
        .collect();
    assert_eq!(
        keys,
        [
            "about_you",
            "intro",
            "preferred_name",
            "reason_for_visit",
            "weight",
            "children",
            "last_tetanus",
            "symptom_onset",
            "smoking",
            "symptoms",
            "pregnant",
            "pain",
            "primary_problem",
            "insurance_card",
            "consent_signature",
            "medications",
            "med_name",
            "med_dose",
            "med_prn",
        ]
    );
    assert_eq!(form.definition().key, "adult_intake");
}

#[test]
fn a_field_is_found_by_its_key_with_the_group_it_is_in() {
    let form = intake_form();
    let dose = form.field("med_dose").unwrap();
    assert_eq!(dose.field.label, "Dose");
    assert_eq!(dose.group.unwrap().key, "medications");
    assert_eq!(form.field("weight").unwrap().group, None);
    assert_eq!(form.field("height"), None);
}

#[test]
fn a_form_asks_something_when_a_field_or_one_in_a_group_takes_an_answer() {
    let asks = |fields: &Value| {
        let mut form = intake_form().definition().clone();
        form.fields = serde_json::from_value(fields.clone()).unwrap();
        form.has_question()
    };
    let heading = json!({ "key": "about", "type": "sectionHeader", "label": "About you" });
    let text =
        json!({ "key": "why", "type": "staticText", "label": "Why", "text": "We ask everybody." });
    let hours = json!({ "key": "hours", "type": "number", "label": "Hours of sleep" });
    let group = |fields: Value| json!({ "key": "nights", "type": "repeatingGroup", "label": "Nights", "fields": fields });
    for (fields, expected) in [
        (json!([]), false),
        (json!([heading, text]), false),
        (json!([group(json!([text]))]), false),
        (json!([heading, hours]), true),
        (json!([group(json!([text, hours]))]), true),
    ] {
        assert_eq!(asks(&fields), expected, "{fields}");
    }
}

#[test]
fn a_heading_a_text_and_a_group_take_no_answer() {
    let form = intake_form();
    let kinds = form.fields().map(|placed| &placed.field.kind);
    let silent: Vec<_> = kinds.filter(|kind| !kind.takes_answer()).collect();
    let names: Vec<_> = silent.iter().map(|kind| kind.name()).collect();
    assert_eq!(names, ["sectionHeader", "staticText", "repeatingGroup"]);
    for kind in silent {
        assert_eq!(kind.read(&json!("x")), Err("this field takes no answer"));
    }
}

#[test]
fn a_kind_goes_by_the_name_it_has_in_a_definition() {
    let form = intake_form();
    for placed in form.fields() {
        let written = serde_json::to_value(placed.field).unwrap();
        assert_eq!(placed.field.kind.name(), written["type"]);
    }
}

#[test]
fn a_field_takes_the_columns_it_asks_for_as_far_as_there_are_any() {
    let columns = |layout: Value| {
        let form = form(json!([
            { "type": "date", "key": "day", "label": "Day", "layout": layout }]));
        form.field("day").unwrap().field.columns()
    };
    assert_eq!(columns(json!({ "columnSpan": 6 })), 6);
    assert_eq!(columns(json!({ "columnSpan": 40 })), 12);
    assert_eq!(columns(json!({ "columnSpan": 0 })), 1);
    assert_eq!(columns(json!({ "columnSpan": 5.4 })), 5);
    assert_eq!(columns(json!({ "columnSpan": 5.5 })), 6);
    assert_eq!(columns(json!({ "density": "compact" })), 12);
    assert_eq!(columns(Value::Null), 12);
}

/// The mistakes in a form of these fields, each as it leaves the program and without its field.
fn codes(fields: Value) -> Vec<Value> {
    let mistakes = mistakes(fields).into_iter();
    mistakes
        .map(|error| serde_json::to_value(error).unwrap()["code"].clone())
        .collect()
}

fn note(more: Value) -> Value {
    let mut note = json!({ "type": "shortText", "key": "note", "label": "Note" });
    note.as_object_mut().unwrap().extend(answers(more));
    note
}

#[test]
fn a_key_has_to_be_a_name() {
    for key in [
        "not a key",
        "",
        "1st",
        "_note",
        "é",
        "über",
        "a-b",
        &"x".repeat(65),
    ] {
        assert_eq!(
            codes(json!([note(json!({ "key": key }))])),
            ["invalidFieldKey"],
            "{key}"
        );
    }
    for key in ["a", "A1_b", &"x".repeat(64)] {
        assert!(
            Form::compile(definition(json!([note(json!({ "key": key }))]))).is_ok(),
            "{key}"
        );
    }
}

#[test]
fn a_key_is_used_once_groups_included() {
    assert_eq!(
        codes(json!([note(json!({})), note(json!({}))])),
        ["duplicateFieldKey"]
    );
    let group = json!({ "type": "repeatingGroup", "key": "group", "label": "Group",
                        "fields": [note(json!({}))] });
    assert_eq!(
        codes(json!([note(json!({})), group])),
        ["duplicateFieldKey"]
    );
}

#[test]
fn a_group_inside_a_group_is_refused() {
    let refused = mistakes(json!([
        { "type": "repeatingGroup", "key": "outer", "label": "Outer", "fields": [
            { "type": "repeatingGroup", "key": "inner", "label": "Inner", "fields": [
                { "type": "shortText", "key": "deep", "label": "Deep" }] }] }]));
    assert_eq!(
        serde_json::to_value(&refused).unwrap(),
        json!([
        { "fieldKey": "inner", "code": "nestedRepeatingGroup", "groupKey": "outer" }])
    );
}

#[test]
fn a_field_has_to_make_sense_by_itself() {
    let one = |field: Value| {
        let mut one = json!({ "key": "one", "label": "One" });
        one.as_object_mut().unwrap().extend(answers(field));
        codes(json!([one]))
    };
    let a = json!({ "value": "a", "label": "A" });
    assert_eq!(
        one(json!({ "type": "repeatingGroup", "fields": [] })),
        ["emptyRepeatingGroup"]
    );
    assert_eq!(
        one(json!({ "type": "singleSelect", "options": [] })),
        ["emptyOptionList"]
    );
    assert_eq!(
        one(json!({ "type": "multiSelect", "options": [a, a] })),
        ["duplicateOptionValue"]
    );
    let twice = json!([{ "key": "one", "label": "One", "type": "multiSelect", "options": [a, a] }]);
    let option_value = "a".to_owned();
    let expected = Mistake::DuplicateOptionValue { option_value };
    assert_eq!(mistakes(twice)[0].mistake, expected);
    assert_eq!(
        one(json!({ "type": "scale", "min": 5, "max": 5 })),
        ["invalidScaleRange"]
    );
    assert_eq!(
        one(json!({ "type": "codedValue", "system": "  " })),
        ["missingCodeSystem"]
    );
}

#[test]
fn an_answer_no_index_has_a_place_for_is_not_indexed() {
    for kind in ["signature", "fileReference"] {
        let file = |promote: Value| json!([{ "type": kind, "key": "file", "label": "File", "promote": promote }]);
        assert_eq!(
            codes(file(json!({ "graphable": true }))),
            ["unpromotableField"]
        );
        // Three times no is no.
        let off = json!({ "graphable": false, "searchable": false, "reportable": false });
        assert_eq!(form(file(off)).manifest().fields, []);
    }
    // These have no answer, so they have none that could be lost.
    for kind in [
        json!({ "type": "sectionHeader" }),
        json!({ "type": "staticText", "text": "Read this." }),
        json!({ "type": "repeatingGroup", "fields": [note(json!({}))] }),
    ] {
        let mut silent = json!({ "key": "h", "label": "H", "promote": { "graphable": true } });
        silent.as_object_mut().unwrap().extend(answers(kind));
        assert_eq!(form(json!([silent])).manifest().fields, []);
    }

    let grouped = |kind: Value| {
        let mut field =
            json!({ "key": "tags", "label": "Tags", "promote": { "searchable": true } });
        field.as_object_mut().unwrap().extend(answers(kind));
        json!([{ "type": "repeatingGroup", "key": "group", "label": "Group", "fields": [field] }])
    };
    let options = json!([{ "value": "a", "label": "A" }]);
    let refused = mistakes(grouped(
        json!({ "type": "multiSelect", "options": options }),
    ));
    assert_eq!(
        refused[0].mistake,
        Mistake::UnpromotableField {
            field_type: "multiSelect"
        }
    );
    assert!(refused[0].to_string().contains("a list of lists"));
    let one_of = form(grouped(
        json!({ "type": "singleSelect", "options": options }),
    ));
    assert_eq!(one_of.manifest().fields.len(), 1);
}

#[test]
fn a_condition_reads_a_field_that_is_there_and_has_an_answer() {
    let refused = mistakes(json!([note(
        json!({ "conditions": while_answered("ghost") })
    )]));
    assert_eq!(
        serde_json::to_value(refused).unwrap(),
        json!([
        { "fieldKey": "note", "code": "unknownConditionField", "referencedKey": "ghost" }])
    );

    let refused = mistakes(json!([
        { "type": "sectionHeader", "key": "heading", "label": "Heading" },
        note(json!({ "conditions": while_answered("heading") }))]));
    assert_eq!(
        serde_json::to_value(refused).unwrap(),
        json!([
        { "fieldKey": "note", "code": "conditionTargetHasNoAnswer", "referencedKey": "heading",
          "referencedType": "sectionHeader" }])
    );
}

#[test]
fn a_condition_does_not_reach_into_another_repetition() {
    let left = json!({ "type": "repeatingGroup", "key": "left", "label": "Left", "fields": [
        { "type": "boolean", "key": "flag", "label": "Flag" }] });
    let reading = note(json!({ "conditions": while_ticked("flag") }));
    let right = json!({ "type": "repeatingGroup", "key": "right", "label": "Right",
                        "fields": [reading] });
    for elsewhere in [right, reading] {
        let refused = mistakes(json!([left, elsewhere]));
        let referenced_key = "flag".to_owned();
        assert_eq!(
            refused,
            [CompileError {
                field_key: "note".to_owned(),
                mistake: Mistake::CrossRepeatReference { referenced_key },
            }]
        );
    }
}

#[test]
fn all_of_nothing_is_a_mistake_at_any_depth() {
    for when in [
        json!({ "kind": "all", "of": [] }),
        json!({ "kind": "not", "of": { "kind": "any", "of": [] } }),
        json!({ "kind": "any", "of": [ticked("flag"), { "kind": "all", "of": [] }] }),
    ] {
        let conditions = json!([{ "effect": "show", "when": when }]);
        let fields = json!([
            { "type": "boolean", "key": "flag", "label": "Flag" },
            note(json!({ "conditions": conditions }))]);
        assert_eq!(codes(fields), ["emptyConditionGroup"]);
    }
}

#[test]
fn everything_that_is_wrong_is_said_at_once() {
    let a = json!({ "value": "a", "label": "A" });
    let of_nothing = json!([{ "effect": "show", "when": { "kind": "all", "of": [] } }]);
    let refused = mistakes(json!([
        { "type": "scale", "key": "pain", "label": "Pain", "min": 9, "max": 1,
          "conditions": while_answered("ghost") },
        { "type": "singleSelect", "key": "pick", "label": "Pick", "options": [] },
        { "type": "multiSelect", "key": "tags", "label": "Tags", "options": [a, a],
          "conditions": of_nothing },
        { "type": "codedValue", "key": "dx", "label": "Diagnosis", "system": "",
          "conditions": while_answered("inner") },
        { "type": "signature", "key": "1st", "label": "Signature",
          "promote": { "searchable": true } },
        { "type": "repeatingGroup", "key": "group", "label": "Group", "fields": [
            { "type": "boolean", "key": "pain", "label": "Pain" },
            { "type": "boolean", "key": "flag", "label": "Flag" },
            { "type": "repeatingGroup", "key": "inner", "label": "Inner", "fields": [] }] },
        { "type": "date", "key": "day", "label": "Day", "conditions": while_ticked("flag") }]));
    let said = |error: &CompileError| format!("{}: {error}", error.field_key);
    assert_eq!(
        refused.iter().map(said).collect::<Vec<_>>(),
        [
            "pain: A scale needs min < max, otherwise it has no positions.",
            "pick: A select with no options is a question nobody can answer.",
            "tags: Two options share a value, so a stored answer would be ambiguous.",
            "dx: A coded field must bind a terminology system, or its codes cannot be resolved.",
            "1st: A field key must start with a letter and contain only letters, digits and \
             underscores, up to 64 characters.",
            "1st: This field type has no indexed value column, so it cannot be promoted.",
            "pain: Field keys must be unique across the whole definition, groups included.",
            "inner: A repeating group may not contain another one; repeatIndex would have to \
             become a path.",
            "inner: A repeating group with no fields repeats nothing.",
            "pain: The condition reads a field this definition does not declare.",
            "tags: An all/any node with no children is vacuously true or false, never intended.",
            "dx: The condition reads a field that carries no answer.",
            "day: A condition may read top-level fields and its own repetition, never another \
             repetition.",
        ]
    );

    // A field that should not be there at all may have to be corrected as well.
    let again = json!({ "type": "scale", "key": "pain", "label": "Pain", "min": 9, "max": 1,
                        "conditions": while_answered("ghost") });
    let inner = json!({ "type": "repeatingGroup", "key": "in ner", "label": "Inner", "fields": [],
                        "conditions": while_answered("ghost") });
    assert_eq!(
        codes(json!([
            { "type": "scale", "key": "pain", "label": "Pain", "min": 0, "max": 10 },
            { "type": "repeatingGroup", "key": "group", "label": "Group", "fields": [again, inner] }])),
        [
            "duplicateFieldKey",
            "invalidScaleRange",
            "invalidFieldKey",
            "nestedRepeatingGroup",
            "emptyRepeatingGroup",
            "unknownConditionField",
            "unknownConditionField",
        ]
    );
}

/// Three questions of which each one is shown by another.
fn chain(links: &[(&str, &str)]) -> Value {
    let field = |(key, reads): &(&str, &str)| json!({ "type": "shortText", "key": key, "label": key, "conditions": while_answered(reads) });
    links.iter().map(field).collect()
}

#[test]
fn a_circle_of_conditions_is_refused_with_the_way_round() {
    for (links, circle) in [
        (
            &[("alpha", "beta"), ("beta", "alpha")][..],
            "alpha -> beta -> alpha",
        ),
        (
            &[("alpha", "gamma"), ("beta", "alpha"), ("gamma", "beta")],
            "alpha -> gamma -> beta -> alpha",
        ),
        (&[("alpha", "alpha")], "alpha -> alpha"),
        // The way in is no part of the circle.
        (
            &[("way_in", "alpha"), ("alpha", "beta"), ("beta", "alpha")],
            "alpha -> beta -> alpha",
        ),
    ] {
        let refused = mistakes(chain(links));
        let cycle = circle.split(" -> ").map(str::to_owned).collect();
        assert_eq!(
            refused,
            [CompileError {
                field_key: "alpha".to_owned(),
                mistake: Mistake::ConditionCycle { cycle },
            }]
        );
        assert_eq!(
            refused[0].to_string(),
            format!("Conditions form a cycle: {circle}.")
        );
    }
}

#[test]
fn a_long_chain_of_conditions_is_only_long() {
    let last = 20_000;
    let mut fields = vec![json!({ "type": "shortText", "key": "q0", "label": "First" })];
    fields.extend((1..=last).map(|at| {
        json!({ "type": "shortText", "key": format!("q{at}"), "label": "Next",
                "conditions": while_answered(&format!("q{}", at - 1)) })
    }));
    fields.reverse();
    let form = form(Value::Array(fields));
    let all = (0..=last)
        .map(|at| (format!("q{at}"), json!("yes")))
        .collect();
    assert!(form.states(&all).shows(&format!("q{last}"), 0));
}
