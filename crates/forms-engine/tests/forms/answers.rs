//! What is accepted of what somebody filled in.

use openrunic_forms_engine::{Answer, AnswerError, Answers, Form};
use serde_json::{Value, json};

use crate::support::{
    answers, branching, but, filled_in, form, intake_form, medicines, while_ticked,
};

/// What is wrong with these answers, as it leaves the program.
fn wrong(form: &Form, given: &Answers) -> Value {
    form.check(given).map_or_else(
        |errors| serde_json::to_value(errors).unwrap(),
        |()| json!([]),
    )
}

/// What is wrong with the intake form when some of its answers are changed.
fn changed(change: Value) -> Value {
    wrong(&intake_form(), &but(filled_in(), change))
}

#[test]
fn a_form_that_is_filled_in_is_accepted() {
    assert_eq!(changed(json!({})), json!([]));
    // Only its name is compulsory.
    assert_eq!(
        wrong(
            &intake_form(),
            &answers(json!({ "preferred_name": "Testina" }))
        ),
        json!([])
    );
}

#[test]
fn an_answer_no_field_asks_for_is_refused() {
    for key in ["legacy_field", "medications", "about_you"] {
        let mut given = filled_in();
        given.insert(key.to_owned(), json!([{ "med_name": "x" }]));
        let expected = json!([{ "fieldKey": key, "code": "unknownField" }]);
        assert_eq!(wrong(&intake_form(), &given), expected);
    }
}

#[test]
fn an_answer_has_to_be_what_its_field_asks_for() {
    for (key, answer, message) in [
        ("preferred_name", json!(7), "expected text"),
        (
            "preferred_name",
            json!("x".repeat(41)),
            "expected at most 40 characters",
        ),
        (
            "reason_for_visit",
            json!("x".repeat(501)),
            "expected at most 500 characters",
        ),
        ("weight", json!("seventy"), "expected a number"),
        (
            "weight",
            json!({ "value": 71.5, "unit": "g" }),
            "expected a number",
        ),
        ("weight", json!(-0.1), "expected at least 0"),
        ("weight", json!(400.1), "expected at most 400"),
        ("children", json!(1.5), "expected a whole number"),
        (
            "last_tetanus",
            json!("12/04/2019"),
            "expected a day such as 2026-05-06",
        ),
        (
            "last_tetanus",
            json!("2026-02-30"),
            "expected a day such as 2026-05-06",
        ),
        (
            "last_tetanus",
            json!("2026-2-3"),
            "expected a day such as 2026-05-06",
        ),
        (
            "symptom_onset",
            json!("2026-08-01"),
            "expected a moment with its offset, such as 2026-05-06T10:00:00Z",
        ),
        (
            "symptom_onset",
            json!("2026-08-01T09:30:00"),
            "expected a moment with its offset, such as 2026-05-06T10:00:00Z",
        ),
        (
            "symptom_onset",
            json!("2026-08-01T09:30Z"),
            "expected a moment with its offset, such as 2026-05-06T10:00:00Z",
        ),
        (
            "symptom_onset",
            json!("2026-08-01 09:30:00Z"),
            "expected a moment with its offset, such as 2026-05-06T10:00:00Z",
        ),
        (
            "smoking",
            json!("sometimes"),
            "expected one of the choices of this field",
        ),
        ("symptoms", json!("cough"), "expected a list of choices"),
        (
            "symptoms",
            json!(["cough", 7]),
            "expected a list of choices",
        ),
        (
            "symptoms",
            json!(["cough", "itch"]),
            "expected one of the choices of this field",
        ),
        (
            "symptoms",
            json!(["cough", null]),
            "expected one of the choices of this field",
        ),
        (
            "symptoms",
            json!(["cough", "fever", "breathless", "cough"]),
            "expected at most 3 choices",
        ),
        ("pregnant", json!("no"), "expected true or false"),
        ("pain", json!(42), "expected at most 10"),
        ("pain", json!(-1), "expected at least 0"),
        ("pain", json!(3.5), "expected a whole number"),
        ("primary_problem", json!(12), "expected a code"),
        (
            "primary_problem",
            json!({ "display": "Asthma" }),
            "expected a code",
        ),
        (
            "primary_problem",
            json!({ "code": "x", "system": 7 }),
            "expected a code, its system and its meaning as text",
        ),
        (
            "primary_problem",
            json!({ "code": "E11.9", "extra": "no" }),
            "expected a code, a system and a display, and nothing else",
        ),
        ("insurance_card", json!({ "url": "x" }), "expected text"),
        ("consent_signature", json!(true), "expected text"),
        (
            "med_dose",
            json!(500),
            "expected a list with an entry for each repetition",
        ),
    ] {
        let expected = json!([{ "fieldKey": key, "code": "schemaViolation", "message": message }]);
        assert_eq!(changed(json!({ key: answer })), expected, "{key}: {answer}");
    }
}

#[test]
fn an_answer_on_the_edge_is_accepted() {
    for change in [
        json!({ "weight": 0 }),
        json!({ "weight": 400 }),
        json!({ "children": 20.0 }),
        json!({ "pain": 0 }),
        json!({ "pain": 10 }),
        json!({ "preferred_name": "é".repeat(40) }),
        json!({ "preferred_name": "𠮷".repeat(40) }),
        json!({ "symptoms": ["cough", "fever", "breathless"] }),
        json!({ "med_dose": [500, null] }),
        json!({ "last_tetanus": "2024-02-29" }),
        json!({ "symptom_onset": "2026-08-01T09:30:00+02:00" }),
        json!({ "primary_problem": "E11.9" }),
        json!({ "primary_problem": { "code": "73211009", "system": "http://snomed.info/sct",
                                     "display": "Diabetes mellitus" } }),
    ] {
        assert_eq!(changed(change.clone()), json!([]), "{change}");
    }
}

#[test]
fn a_whole_number_is_one_that_can_be_told_from_the_next() {
    let form = form(json!([
        { "type": "number", "key": "count", "label": "Count", "integer": true },
        { "type": "scale", "key": "score", "label": "Score", "min": 0, "max": i64::MAX }]));
    let largest = 9_007_199_254_740_991_i64;
    for key in ["count", "score"] {
        let given = |number: Value| wrong(&form, &answers(json!({ key: number })));
        assert_eq!(given(json!(largest)), json!([]));
        assert_eq!(
            given(json!(largest + 1))[0]["message"],
            "expected a whole number"
        );
    }
    let below = answers(json!({ "count": -largest - 1 }));
    assert_eq!(wrong(&form, &below)[0]["fieldKey"], "count");
}

#[test]
fn a_code_has_the_meaning_its_list_gives_it_in_the_system_of_the_field() {
    let form = intake_form();
    let field = form.field("primary_problem").unwrap().field;
    let icd = "http://hl7.org/fhir/sid/icd-10-cm";
    let sct = "http://snomed.info/sct";
    let listed = Some("Type 2 diabetes mellitus without complications");
    for (answer, code, system, display) in [
        (json!("E11.9"), "E11.9", icd, listed),
        (json!({ "code": "E11.9" }), "E11.9", icd, listed),
        (
            json!({ "code": "E11.9", "system": "", "display": "" }),
            "E11.9",
            icd,
            listed,
        ),
        (
            json!({ "code": "E11.9", "system": icd }),
            "E11.9",
            icd,
            listed,
        ),
        (
            json!({ "code": "E11.9", "display": "Diabetes" }),
            "E11.9",
            icd,
            Some("Diabetes"),
        ),
        (json!("I10"), "I10", icd, None),
        // The same letters are another thing in another system.
        (
            json!({ "code": "E11.9", "system": sct }),
            "E11.9",
            sct,
            None,
        ),
    ] {
        let expected = Answer::Code {
            code,
            system,
            display,
        };
        assert_eq!(field.kind.read(&answer), Ok(expected), "{answer}");
    }
}

#[test]
fn the_fewest_choices_are_counted_too() {
    let options = ["a", "b", "c"].map(|value| json!({ "value": value, "label": value }));
    let form = form(json!([
        { "type": "multiSelect", "key": "tags", "label": "Tags", "minSelected": 2,
          "options": options }]));
    let given = |tags: Value| wrong(&form, &answers(json!({ "tags": tags })));
    assert_eq!(
        given(json!(["a"]))[0]["message"],
        "expected at least 2 choices"
    );
    assert_eq!(given(json!(["a", "b"])), json!([]));
    // To choose nothing is not to have answered, and nobody has to.
    assert_eq!(given(json!([])), json!([]));
}

#[test]
fn a_missing_answer_is_said_once() {
    let missing = json!([{ "fieldKey": "preferred_name", "code": "requiredMissing" }]);
    let mut without = filled_in();
    without.remove("preferred_name");
    assert_eq!(wrong(&intake_form(), &without), missing);
    for blank in [Value::Null, json!(""), json!([])] {
        assert_eq!(changed(json!({ "preferred_name": blank })), missing);
    }
    let said = intake_form().check(&without).unwrap_err()[0].to_string();
    assert_eq!(said, "This field is required and has no answer.");
}

#[test]
fn an_error_in_a_group_says_in_which_repetition() {
    assert_eq!(
        changed(json!({ "med_name": ["Cardiozine", null] })),
        json!([{ "fieldKey": "med_name", "repeatIndex": 1, "code": "requiredMissing" }])
    );
    assert_eq!(
        changed(json!({ "med_dose": [500, "a lot"] })),
        json!([{ "fieldKey": "med_dose", "repeatIndex": 1, "code": "schemaViolation",
                 "message": "expected a number" }])
    );
    // A shorter list has nothing where the others go on.
    let short = but(filled_in(), json!({ "med_name": ["Cardiozine"] }));
    let errors = intake_form().check(&short).unwrap_err();
    let said = "This field is required in this repetition and has no answer.";
    assert_eq!(
        (errors[0].repeat_index, errors[0].to_string().as_str()),
        (Some(1), said)
    );
}

#[test]
fn a_group_is_filled_in_as_often_as_it_allows() {
    let six = json!({
        "med_name": ["a", "b", "c", "d", "e", "f"], "med_dose": "", "med_prn": null });
    assert_eq!(
        changed(six),
        json!([{ "fieldKey": "medications", "code": "repeatCountOutOfRange",
                 "message": "This group allows at most 5 entries and has 6." }])
    );
    let five = json!({ "med_name": ["a", "b", "c", "d", "e"] });
    assert_eq!(changed(five), json!([]));

    let contacts = |conditions: Value| {
        form(json!([
            { "type": "boolean", "key": "has_contacts", "label": "Has contacts" },
            { "type": "repeatingGroup", "key": "contacts", "label": "Emergency contacts",
              "minRepeats": 1, "conditions": conditions, "fields": [
                { "type": "shortText", "key": "contact_name", "label": "Name" }] }]))
    };
    let too_few = json!([{ "fieldKey": "contacts", "code": "repeatCountOutOfRange",
                           "message": "This group needs at least 1 entries and has 0." }]);
    let given = |has: bool| answers(json!({ "has_contacts": has }));
    assert_eq!(wrong(&contacts(json!([])), &given(false)), too_few);
    let gated = contacts(while_ticked("has_contacts"));
    assert_eq!(wrong(&gated, &given(false)), json!([]));
    assert_eq!(wrong(&gated, &given(true)), too_few);
    let one = but(given(true), json!({ "contact_name": ["Testina"] }));
    assert_eq!(wrong(&gated, &one), json!([]));

    // A group that sets no limits can be left empty, and has no last line.
    for lines in [0, 100] {
        let given = answers(json!({ "is_prn": vec![false; lines] }));
        assert_eq!(wrong(&form(medicines()), &given), json!([]), "{lines}");
    }
}

#[test]
fn an_answer_is_asked_for_only_when_its_branch_is_open() {
    let form = form(branching());
    let given = |given: Value| wrong(&form, &answers(given));
    assert_eq!(given(json!({ "pregnant": false })), json!([]));
    assert_eq!(
        given(json!({ "pregnant": true })),
        json!([{ "fieldKey": "due_date_note", "code": "requiredMissing" }])
    );
}

#[test]
fn an_answer_nobody_can_see_holds_nobody_up() {
    let form = form(branching());
    let given = |given: Value| wrong(&form, &answers(given));
    assert_eq!(
        given(json!({ "pregnant": false, "due_date_note": 42 })),
        json!([])
    );
    assert_eq!(
        given(json!({ "pregnant": true, "due_date_note": 42 })),
        json!([{ "fieldKey": "due_date_note", "code": "schemaViolation",
                 "message": "expected text" }])
    );
    let closed_group = self::form(json!([
        { "type": "boolean", "key": "has_meds", "label": "Takes medication" },
        { "type": "repeatingGroup", "key": "meds", "label": "Medications",
          "conditions": while_ticked("has_meds"), "fields": [
            { "type": "number", "key": "dose", "label": "Dose", "required": true }] }]));
    for dose in [json!([null, "much"]), json!("much")] {
        let given = |has: bool| answers(json!({ "has_meds": has, "dose": dose }));
        assert_eq!(wrong(&closed_group, &given(false)), json!([]));
        assert_ne!(wrong(&closed_group, &given(true)), json!([]));
    }
    // One open line is enough for the question to be on the page.
    let given = |is_prn: Value| {
        let given = answers(json!({ "is_prn": is_prn, "prn_reason": "Pain" }));
        wrong(&self::form(medicines()), &given)
    };
    assert_eq!(given(json!([false, false])), json!([]));
    assert_ne!(given(json!([false, true])), json!([]));
}

#[test]
fn an_answer_is_asked_for_only_in_the_repetitions_that_need_it() {
    let given = answers(json!({ "is_prn": [true, false], "prn_reason": [null, null] }));
    assert_eq!(
        wrong(&form(medicines()), &given),
        json!([{ "fieldKey": "prn_reason", "repeatIndex": 0, "code": "requiredMissing" }])
    );
}

#[test]
fn everything_that_is_wrong_is_found_at_once_and_in_order() {
    let change = json!({
        "preferred_name": null, "weight": "heavy", "pain": 42, "legacy": 1,
        "med_name": ["a", "b", "c", "d", "e", null], "med_dose": [1, 2, 3, 4, 5, 6],
    });
    let found = intake_form().check(&but(filled_in(), change)).unwrap_err();
    let said = |error: &AnswerError| format!("{}: {error}", error.field_key);
    assert_eq!(
        found.iter().map(said).collect::<Vec<_>>(),
        [
            "weight: expected a number",
            "pain: expected at most 10",
            "legacy: The document answers a field this definition version does not declare.",
            "preferred_name: This field is required and has no answer.",
            "med_name: This field is required in this repetition and has no answer.",
            "medications: This group allows at most 5 entries and has 6.",
        ]
    );
}
