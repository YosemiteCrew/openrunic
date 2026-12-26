//! What is on the page, and what has to be answered.

use openrunic_forms_engine::{Answers, Form, State, is_blank};
use serde_json::{Value, json};

use crate::support::{answers, branching, form, medicines, ticked, while_ticked};

const HIDDEN: State = State {
    visible: false,
    required: false,
};
const SHOWN: State = State {
    visible: true,
    required: false,
};
const REQUIRED: State = State {
    visible: true,
    required: true,
};

fn state(form: &Form, given: Value, key: &str) -> State {
    form.states(&answers(given)).of(key, 0).unwrap()
}

/// Whether a field with this condition is on the page for each of these answers.
fn shown(question: Value, when: Value, given: &[Value]) -> Vec<bool> {
    let mut asked = json!({ "key": "value", "label": "Value" });
    asked.as_object_mut().unwrap().extend(answers(question));
    let form = form(json!([
        asked,
        target(json!([{ "effect": "show", "when": when }]))
    ]));
    let answered = |answer: &Value| state(&form, json!({ "value": answer }), "target").visible;
    given.iter().map(answered).collect()
}

fn target(conditions: Value) -> Value {
    json!({ "type": "shortText", "key": "target", "label": "Target", "conditions": conditions })
}

fn text() -> Value {
    json!({ "type": "shortText" })
}

#[test]
fn a_field_is_shown_and_required_when_its_condition_holds() {
    let form = form(branching());
    assert_eq!(state(&form, json!({}), "due_date_note"), HIDDEN);
    assert_eq!(
        state(&form, json!({ "pregnant": false }), "due_date_note"),
        HIDDEN
    );
    assert_eq!(
        state(&form, json!({ "pregnant": true }), "due_date_note"),
        REQUIRED
    );
}

#[test]
fn a_hidden_answer_counts_as_none_so_a_closed_branch_stays_closed() {
    let form = form(branching());
    let kept = json!({ "pregnant": false, "due_date_note": "Mid October" });
    assert_eq!(state(&form, kept, "midwife"), HIDDEN);
    let reopened = json!({ "pregnant": true, "due_date_note": "Mid October" });
    assert_eq!(state(&form, reopened, "midwife"), SHOWN);
}

#[test]
fn the_order_of_the_fields_makes_no_difference() {
    let Value::Array(mut fields) = branching() else {
        unreachable!()
    };
    fields.reverse();
    let form = form(Value::Array(fields));
    let kept = json!({ "pregnant": false, "due_date_note": "Mid October" });
    assert_eq!(state(&form, kept, "midwife"), HIDDEN);
    let open = json!({ "pregnant": true, "due_date_note": "Mid October" });
    assert_eq!(state(&form, open, "midwife"), SHOWN);
}

#[test]
fn every_rule_that_shows_has_to_hold_and_one_that_hides_is_enough() {
    let rules = |one: &str, other: &str| {
        form(json!([
            { "type": "boolean", "key": "a", "label": "A" },
            { "type": "boolean", "key": "b", "label": "B" },
            target(json!([{ "effect": one, "when": ticked("a") },
                          { "effect": other, "when": ticked("b") }]))]))
    };
    let on = |form: &Form| {
        [(false, false), (true, false), (false, true), (true, true)]
            .map(|(a, b)| state(form, json!({ "a": a, "b": b }), "target").visible)
    };
    assert_eq!(on(&rules("show", "show")), [false, false, false, true]);
    assert_eq!(on(&rules("hide", "hide")), [true, false, false, false]);
    assert_eq!(on(&rules("show", "hide")), [false, true, false, false]);
}

#[test]
fn of_the_rules_that_require_the_last_that_holds_decides() {
    let rules = |required: bool, first: &str, second: &str| {
        let mut target = target(json!([{ "effect": first, "when": ticked("a") },
                                       { "effect": second, "when": ticked("b") }]));
        target["required"] = json!(required);
        form(json!([
            { "type": "boolean", "key": "a", "label": "A" },
            { "type": "boolean", "key": "b", "label": "B" },
            target]))
    };
    let on = |form: &Form| {
        [(false, false), (true, false), (false, true), (true, true)]
            .map(|(a, b)| state(form, json!({ "a": a, "b": b }), "target").required)
    };
    // A broad rule and an exception to it. Where none holds, it is as the field itself says.
    for (required, first, second, expected) in [
        (false, "require", "optional", [false, true, false, false]),
        (false, "optional", "require", [false, false, true, true]),
        (true, "optional", "optional", [true, false, false, false]),
        (true, "optional", "require", [true, false, true, true]),
        (true, "require", "optional", [true, true, false, false]),
    ] {
        let form = rules(required, first, second);
        assert_eq!(on(&form), expected, "{required}, {first}, {second}");
    }
}

#[test]
fn a_heading_is_never_required() {
    let form = form(json!([
        { "type": "boolean", "key": "a", "label": "A" },
        { "type": "sectionHeader", "key": "heading", "label": "Heading", "required": true,
          "conditions": [{ "effect": "require", "when": ticked("a") }] }]));
    assert_eq!(state(&form, json!({ "a": true }), "heading"), SHOWN);
    assert!(form.check(&answers(json!({ "a": true }))).is_ok());
}

#[test]
fn a_repetition_goes_by_its_own_answers() {
    let form = form(medicines());
    let states = form.states(&answers(json!({
        "reviewing": false,
        "is_prn": [true, false, true],
        "prn_reason": ["Breakthrough pain", null, null],
    })));
    let reasons = [0, 1, 2, 3].map(|repetition| states.of("prn_reason", repetition));
    assert_eq!(
        reasons,
        [Some(REQUIRED), Some(HIDDEN), Some(REQUIRED), None]
    );
    assert!(states.requires("prn_reason", 2) && !states.requires("prn_reason", 1));
    assert_eq!(states.of("ghost", 0), None);
    assert_eq!(states.of("reviewing", 1), None);
}

#[test]
fn every_repetition_can_read_a_field_outside_its_group() {
    let form = form(medicines());
    for (reviewing, expected) in [(false, HIDDEN), (true, SHOWN)] {
        let given = json!({ "reviewing": reviewing, "is_prn": [true, false] });
        let states = form.states(&answers(given));
        let notes = [0, 1].map(|repetition| states.of("reviewer_note", repetition));
        assert_eq!(notes, [Some(expected); 2]);
    }
}

#[test]
fn a_group_has_as_many_repetitions_as_its_longest_list_of_answers() {
    let form = form(medicines());
    let group = form.field("meds").unwrap().field;
    for (given, repetitions) in [
        (
            json!({ "is_prn": [true], "prn_reason": ["a", "b", "c"] }),
            3,
        ),
        (json!({ "is_prn": [null, null], "prn_reason": "abc" }), 2),
        (json!({ "reviewing": true, "is_prn": [] }), 0),
    ] {
        let given = answers(given);
        assert_eq!(group.repetitions(&given), repetitions);
        let states = form.states(&given);
        let counted = (0..).take_while(|at| states.of("is_prn", *at).is_some());
        assert_eq!(counted.count(), repetitions);
    }
}

#[test]
fn a_hidden_group_hides_every_repetition() {
    let form = form(json!([
        { "type": "boolean", "key": "has_meds", "label": "Takes medication" },
        { "type": "repeatingGroup", "key": "meds", "label": "Medications",
          "conditions": while_ticked("has_meds"), "fields": [
            { "type": "shortText", "key": "med_name", "label": "Name", "required": true }] }]));
    let given = |has_meds: bool| json!({ "has_meds": has_meds, "med_name": ["Cardiozine", null] });
    let hidden = form.states(&answers(given(false)));
    assert_eq!(hidden.of("meds", 0), Some(HIDDEN));
    assert_eq!(
        [0, 1].map(|at| hidden.of("med_name", at)),
        [Some(HIDDEN); 2]
    );
    assert_eq!(state(&form, given(true), "med_name"), REQUIRED);
}

#[test]
fn an_answer_is_this_or_is_not() {
    let when = |operator: &str, value: Value| json!({ "kind": "compare", "field": "value", "operator": operator, "value": value });
    let given = [json!("yes"), json!("no"), Value::Null];
    assert_eq!(
        shown(text(), when("equals", json!("yes")), &given),
        [true, false, false]
    );
    assert_eq!(
        shown(text(), when("notEquals", json!("yes")), &given),
        [false, true, true]
    );
    // What is neither before nor after a moment is that moment, whichever offset it is written with.
    let given = [
        json!("2026-07-01T10:00:00.000Z"),
        json!("2026-07-01T12:00:00+02:00"),
        json!("2026-07-01T12:00:00Z"),
    ];
    let moment = json!({ "type": "datetime" });
    let noon = when("equals", json!("2026-07-01T10:00:00Z"));
    assert_eq!(shown(moment, noon, &given), [true, true, false]);
    // Text that looks like a number is not that number.
    let given = [json!(5), json!(5.0), json!("5"), json!(true)];
    let number = json!({ "type": "number" });
    assert_eq!(
        shown(number, when("equals", json!(5)), &given),
        [true, true, false, false]
    );
}

#[test]
fn an_answer_is_one_of_these_or_none_of_them() {
    let when = |operator: &str| json!({ "kind": "membership", "field": "value", "operator": operator, "values": ["a", "b"] });
    let given = [json!("b"), json!("c"), Value::Null];
    assert_eq!(shown(text(), when("in"), &given), [true, false, false]);
    assert_eq!(shown(text(), when("notIn"), &given), [false, true, true]);
}

#[test]
fn an_answer_comes_before_or_after_this() {
    for (operator, expected) in [
        ("greaterThan", [false, false, true]),
        ("greaterThanOrEqual", [false, true, true]),
        ("lessThan", [true, false, false]),
        ("lessThanOrEqual", [true, true, false]),
    ] {
        let when = |value: Value| json!({ "kind": "ordering", "field": "value", "operator": operator, "value": value });
        let number = json!({ "type": "number" });
        let given = [json!(4), json!(5.0), json!(6)];
        assert_eq!(
            shown(number, when(json!(5)), &given),
            expected,
            "{operator}"
        );

        let given = [
            json!("2025-06-01"),
            json!("2026-01-01"),
            json!("2026-06-01"),
        ];
        let day = json!({ "type": "date" });
        assert_eq!(
            shown(day, when(json!("2026-01-01")), &given),
            expected,
            "{operator}"
        );

        // The middle one is the same moment, written in summer time.
        let given = [
            json!("2026-07-01T09:59:59Z"),
            json!("2026-07-01T12:00:00+02:00"),
            json!("2026-07-01T11:30:00+01:00"),
        ];
        let moment = json!({ "type": "datetime" });
        let noon = when(json!("2026-07-01T10:00:00Z"));
        assert_eq!(shown(moment, noon, &given), expected, "{operator}");

        // What has no order comes neither before nor after.
        let given = [json!("seven"), json!(true), Value::Null, json!([5])];
        assert_eq!(
            shown(text(), when(json!(5)), &given),
            [false; 4],
            "{operator}"
        );
        assert_eq!(
            shown(text(), when(json!(true)), &given),
            [false; 4],
            "{operator}"
        );
    }
}

#[test]
fn an_empty_text_and_an_empty_list_are_no_answer() {
    let when =
        |operator: &str| json!({ "kind": "presence", "field": "value", "operator": operator });
    let given = [
        Value::Null,
        json!(""),
        json!([]),
        json!(" "),
        json!(false),
        json!(0),
    ];
    let blank = [true, true, true, false, false, false];
    assert_eq!(shown(text(), when("isEmpty"), &given), blank);
    assert_eq!(
        shown(text(), when("isNotEmpty"), &given),
        blank.map(|blank| !blank)
    );
    assert_eq!(given.each_ref().map(is_blank), blank);
}

#[test]
fn nothing_is_known_about_an_answer_that_was_deleted_again() {
    let adults = json!({ "kind": "ordering", "field": "value", "operator": "lessThanOrEqual",
                         "value": "2008-01-01" });
    let children = json!({ "kind": "ordering", "field": "value", "operator": "greaterThan",
                           "value": "" });
    let one_of = |operator: &str, value: Value| json!({ "kind": "membership", "field": "value", "operator": operator, "values": [value] });
    let is = |operator: &str, value: Value| json!({ "kind": "compare", "field": "value", "operator": operator, "value": value });
    let day = || json!({ "type": "date" });
    let nothing = [Value::Null, json!(""), json!([])];
    for (when, expected) in [
        (adults, false),
        (children, false),
        (is("equals", json!("2008-01-01")), false),
        (is("equals", json!("")), false),
        (is("notEquals", json!("2008-01-01")), true),
        (is("notEquals", json!("")), true),
        (one_of("in", json!("")), false),
        (one_of("notIn", json!("")), true),
    ] {
        let shown = shown(day(), when.clone(), &nothing);
        assert_eq!(shown, [expected; 3], "{when}");
    }
}

#[test]
fn a_choice_of_several_is_each_of_them() {
    let several = json!({ "type": "multiSelect", "options": [
        { "value": "cough", "label": "Cough" }, { "value": "fever", "label": "Fever" }] });
    let when = json!({ "kind": "compare", "field": "value", "operator": "equals",
                       "value": "fever" });
    let given = [json!(["cough", "fever"]), json!(["cough"]), json!([])];
    assert_eq!(shown(several, when, &given), [true, false, false]);
}

#[test]
fn a_coded_answer_is_its_code() {
    let coded = json!({ "type": "codedValue", "system": "http://loinc.org" });
    let when = json!({ "kind": "compare", "field": "value", "operator": "equals",
                       "value": "8302-2" });
    let given = [
        json!({ "code": "8302-2", "system": "http://loinc.org" }),
        json!("8302-2"),
        json!({ "code": "29463-7" }),
        json!({ "display": "8302-2" }),
    ];
    assert_eq!(shown(coded, when, &given), [true, true, false, false]);
}

#[test]
fn conditions_combine() {
    let on = |when: Value| {
        let form = form(json!([
            { "type": "boolean", "key": "a", "label": "A" },
            { "type": "boolean", "key": "b", "label": "B" },
            target(json!([{ "effect": "show", "when": when }]))]));
        [(false, false), (true, false), (false, true), (true, true)]
            .map(|(a, b)| state(&form, json!({ "a": a, "b": b }), "target").visible)
    };
    let both = json!([ticked("a"), ticked("b")]);
    let any = json!({ "kind": "any", "of": both });
    assert_eq!(
        on(json!({ "kind": "all", "of": both })),
        [false, false, false, true]
    );
    assert_eq!(on(any.clone()), [false, true, true, true]);
    assert_eq!(
        on(json!({ "kind": "not", "of": any })),
        [true, false, false, false]
    );
}

#[test]
fn a_condition_names_each_field_it_reads_once() {
    let when = json!({ "kind": "all", "of": [
        ticked("b"), { "kind": "not", "of": { "kind": "any", "of": [ticked("a"), ticked("b")] } },
        { "kind": "presence", "field": "c", "operator": "isEmpty" },
        { "kind": "ordering", "field": "a", "operator": "lessThan", "value": 2 },
        { "kind": "membership", "field": "d", "operator": "in", "values": [1] }] });
    let fields =
        ["a", "b", "c", "d"].map(|key| json!({ "type": "boolean", "key": key, "label": key }));
    let mut fields = fields.to_vec();
    fields.push(target(json!([{ "effect": "show", "when": when }])));
    let form = form(Value::Array(fields));
    let target = form.field("target").unwrap().field;
    assert_eq!(target.conditions[0].when.reads(), ["b", "a", "c", "d"]);
}

#[test]
fn the_states_are_what_a_page_can_read() {
    let states = form(branching()).states(&Answers::new());
    assert_eq!(
        serde_json::to_value(states).unwrap(),
        json!({
            "pregnant": [{ "visible": true, "required": false }],
            "due_date_note": [{ "visible": false, "required": false }],
            "midwife": [{ "visible": false, "required": false }],
        })
    );
}
