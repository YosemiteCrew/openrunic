//! Which answers are indexed, and as what.

use openrunic_forms_engine::{Form, Indexed, IndexedAs, Typed};
use serde_json::{Value, json};

use crate::support::{
    answers, branching, but, definition, filled_in, form, intake_form, medicines, while_ticked,
};

const ICD: &str = "http://hl7.org/fhir/sid/icd-10-cm";

fn indexed(form: &Form, given: Value) -> Vec<(String, usize, Typed)> {
    let row = |row: Indexed| (row.field_key, row.repeat_index, row.value);
    form.promote(&answers(given))
        .unwrap()
        .into_iter()
        .map(row)
        .collect()
}

fn text(text: &str) -> Typed {
    Typed::Text(text.to_owned())
}

fn date(moment: &str) -> Typed {
    Typed::Date(moment.parse().unwrap())
}

fn quantity(value: f64, unit: &str) -> Typed {
    Typed::Quantity {
        value,
        unit: unit.to_owned(),
    }
}

fn code(code: &str, system: &str) -> Typed {
    Typed::Code {
        code: code.to_owned(),
        system: system.to_owned(),
    }
}

#[test]
fn the_manifest_says_which_fields_are_indexed_and_as_what() {
    assert_eq!(
        serde_json::to_value(intake_form().manifest()).unwrap(),
        json!({
            "definitionKey": "adult_intake",
            "definitionVersion": 3,
            "fields": [
                { "fieldKey": "preferred_name", "type": "text" },
                { "fieldKey": "weight", "type": "quantity", "unit": "kg" },
                { "fieldKey": "children", "type": "number" },
                { "fieldKey": "last_tetanus", "type": "date" },
                { "fieldKey": "symptom_onset", "type": "date" },
                { "fieldKey": "smoking", "type": "text" },
                { "fieldKey": "symptoms", "type": "text", "repeating": true },
                { "fieldKey": "pregnant", "type": "boolean" },
                { "fieldKey": "pain", "type": "number" },
                { "fieldKey": "primary_problem", "type": "code", "codeSystem": ICD },
                { "fieldKey": "med_name", "type": "text", "repeating": true },
                { "fieldKey": "med_dose", "type": "quantity", "unit": "mg", "repeating": true },
            ],
        })
    );
    // The body of a note is words as well.
    let note = form(json!([
        { "type": "longText", "key": "body", "label": "Body", "promote": { "searchable": true } }]));
    assert_eq!(note.manifest().fields[0].r#type, IndexedAs::Text);
}

#[test]
fn nothing_is_indexed_that_nobody_asked_for() {
    let form = form(json!([
        { "type": "shortText", "key": "note", "label": "Note" },
        { "type": "boolean", "key": "flag", "label": "Flag" }]));
    assert_eq!(form.manifest().fields, []);
    assert_eq!(indexed(&form, json!({ "note": "x", "flag": true })), []);
}

#[test]
fn every_answer_goes_where_its_kind_belongs() {
    let rows = intake_form().promote(&filled_in()).unwrap();
    let rows = rows
        .iter()
        .map(|row| (row.field_key.as_str(), row.repeat_index, row.value.clone()));
    assert_eq!(
        rows.collect::<Vec<_>>(),
        [
            ("preferred_name", 0, text("Testina Patientsson")),
            ("weight", 0, quantity(71.5, "kg")),
            ("children", 0, Typed::Number(2.0)),
            ("last_tetanus", 0, date("2019-04-12T00:00:00Z")),
            ("symptom_onset", 0, date("2026-08-01T09:30:00Z")),
            ("smoking", 0, text("never")),
            ("symptoms", 0, text("cough")),
            ("symptoms", 1, text("fever")),
            ("pregnant", 0, Typed::Boolean(false)),
            ("pain", 0, Typed::Number(3.0)),
            ("primary_problem", 0, code("E11.9", ICD)),
            ("med_name", 0, text("Cardiozine")),
            ("med_name", 1, text("Pulmovex")),
            ("med_dose", 0, quantity(500.0, "mg")),
            ("med_dose", 1, quantity(250.0, "mg")),
        ]
    );
}

#[test]
fn a_moment_is_indexed_as_the_moment_it_was() {
    let form = intake_form();
    let given = json!({ "symptom_onset": "2026-08-01T00:30:00+02:00" });
    let expected = [("symptom_onset".to_owned(), 0, date("2026-07-31T22:30:00Z"))];
    assert_eq!(indexed(&form, given), expected);
}

#[test]
fn no_answer_gives_nothing_and_no_or_zero_is_an_answer() {
    let form = intake_form();
    assert_eq!(indexed(&form, json!({})), []);
    let blank = json!({ "preferred_name": "", "pain": null, "symptoms": [], "med_name": null });
    assert_eq!(indexed(&form, blank), []);
    let given = json!({ "pregnant": false, "pain": 0 });
    assert_eq!(
        indexed(&form, given),
        [
            ("pregnant".to_owned(), 0, Typed::Boolean(false)),
            ("pain".to_owned(), 0, Typed::Number(0.0)),
        ]
    );
}

#[test]
fn a_blank_entry_moves_none_of_the_others() {
    let form = intake_form();
    let places = |given: Value| -> Vec<_> {
        indexed(&form, given)
            .into_iter()
            .map(|(_, place, value)| (place, value))
            .collect()
    };
    let expected = [(0, text("cough")), (2, text("fever"))];
    assert_eq!(
        places(json!({ "med_name": ["cough", null, "fever"] })),
        expected
    );
    assert_eq!(
        places(json!({ "med_name": ["cough", "", "fever"] })),
        expected
    );
    for left_out in [json!(""), Value::Null] {
        assert_eq!(
            places(json!({ "symptoms": ["cough", left_out, "fever"] })),
            expected
        );
    }
}

#[test]
fn a_code_is_from_the_system_of_its_field_unless_it_says_so() {
    let form = intake_form();
    let system = |answer: Value| {
        let rows = indexed(&form, json!({ "primary_problem": answer }));
        rows.into_iter()
            .map(|(_, _, value)| value)
            .collect::<Vec<_>>()
    };
    for bare in [
        json!("E11.9"),
        json!({ "code": "E11.9" }),
        json!({ "code": "E11.9", "system": "" }),
    ] {
        assert_eq!(system(bare), [code("E11.9", ICD)]);
    }
    let own = json!({ "code": "73211009", "system": "http://snomed.info/sct" });
    assert_eq!(system(own), [code("73211009", "http://snomed.info/sct")]);
}

#[test]
fn what_is_not_on_the_page_is_not_indexed() {
    let mut fields = branching();
    fields[1]["promote"] = json!({ "searchable": true });
    let form = form(fields);
    let given = |pregnant: bool| json!({ "pregnant": pregnant, "due_date_note": "Mid October" });
    assert_eq!(indexed(&form, given(false)), []);
    assert_eq!(indexed(&form, given(true)).len(), 1);
    // Nor does it matter there that it is no answer at all.
    assert_eq!(
        indexed(&form, json!({ "pregnant": false, "due_date_note": 42 })),
        []
    );
}

#[test]
fn a_hidden_repetition_is_not_indexed() {
    let mut fields = medicines();
    fields[1]["fields"][1]["promote"] = json!({ "searchable": true });
    let form = form(fields);
    let given = json!({ "is_prn": [false, true], "prn_reason": ["hidden", "kept"] });
    assert_eq!(
        indexed(&form, given),
        [("prn_reason".to_owned(), 1, text("kept"))]
    );

    let mut fields = medicines();
    fields[1]["fields"][1]["promote"] = json!({ "searchable": true });
    fields[1]["conditions"] = while_ticked("reviewing");
    let form = Form::compile(definition(fields)).unwrap();
    for reasons in [json!(["hidden"]), json!([42]), json!("hidden")] {
        let given = json!({ "reviewing": false, "is_prn": [true], "prn_reason": reasons });
        assert_eq!(indexed(&form, given), []);
    }
}

#[test]
fn whatever_is_accepted_can_be_indexed() {
    let form = intake_form();
    let (mut accepted, mut refused) = (0, 0);
    let odd = json!([
        null, true, 0, 2.5, -3, 1e300, "", "x", "never", "2026-05-06", "2026-05-06T10:00:00Z", [],
        [null], [""], ["cough"], [7], [1, null, 2.5], [true, "x"], {}, { "code": "x" }, { "code": 7 },
        { "code": "x", "system": null }, { "code": "x", "system": 7 }, { "value": 1, "unit": "kg" },
        [[]], [{}],
    ]);
    for placed in form.fields() {
        for answer in odd.as_array().unwrap() {
            let given = but(filled_in(), json!({ placed.field.key.as_str(): answer }));
            if form.check(&given).is_ok() {
                accepted += 1;
                assert!(
                    form.promote(&given).is_ok(),
                    "{}: {answer}",
                    placed.field.key
                );
            } else {
                refused += 1;
            }
        }
    }
    assert!(accepted > 50 && refused > 50, "{accepted} and {refused}");
}

#[test]
fn an_answer_that_is_something_else_is_refused_and_not_dropped() {
    for (key, answer, repetition) in [
        ("preferred_name", json!(7), None),
        ("children", json!("two"), None),
        ("pregnant", json!("yes"), None),
        ("last_tetanus", json!("last tuesday"), None),
        (
            "primary_problem",
            json!({ "display": "never smoked" }),
            None,
        ),
        ("primary_problem", json!({ "code": "x", "system": 7 }), None),
        ("weight", json!({ "value": 157, "unit": "[lb_av]" }), None),
        ("weight", json!(true), None),
        ("pain", json!([1, 2]), None),
        ("symptoms", json!("cough"), None),
        ("med_dose", json!([500, "a lot"]), Some(1)),
        // Without a list there is no repetition that it could be from.
        ("med_dose", json!(500), None),
    ] {
        let given = answers(json!({ key: answer, "smoking": "never" }));
        let errors = intake_form().promote(&given).unwrap_err();
        let found: Vec<_> = errors
            .iter()
            .map(|e| (e.field_key.as_str(), e.repeat_index))
            .collect();
        assert_eq!(found, [(key, repetition)], "{answer}");
    }
}
