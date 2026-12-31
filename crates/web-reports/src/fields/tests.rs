use super::*;

#[test]
fn a_name_that_is_taken_gets_the_next_number() {
    let taken = ["diary", "diary-2", "diary-4"];
    let is_taken = |name: &str| taken.contains(&name);
    assert_eq!(unused("diary", is_taken), "diary-3");
    assert_eq!(unused("sleep", is_taken), "sleep");
}

fn keys(fields: &[Value]) -> Vec<&str> {
    fields.iter().map(|field| Field(field).key()).collect()
}

fn kind(word: &str) -> &'static KindOfField {
    KINDS.iter().find(|kind| kind.word == word).unwrap()
}

fn form() -> Vec<Value> {
    let form = json!([
        { "key": "about", "type": "sectionHeader", "label": "About" },
        { "key": "reason", "type": "longText", "label": "Reason" },
        { "key": "care", "type": "sectionHeader", "label": "Care" },
        { "key": "consent", "type": "signature", "label": "Consent" },
    ]);
    form.as_array().unwrap().clone()
}

#[test]
fn a_new_field_stands_at_the_end_of_the_first_section() {
    let mut fields = form();
    assert_eq!(add(Language::En, &mut fields, kind("number")), "number1");
    assert_eq!(add(Language::En, &mut fields, kind("number")), "number2");
    let expected = ["about", "reason", "number1", "number2", "care", "consent"];
    assert_eq!(keys(&fields), expected);
}

#[test]
fn a_new_field_stands_before_the_first_heading_when_the_form_begins_without_one() {
    let mut fields = form().split_off(1);
    add(Language::En, &mut fields, kind("date"));
    assert_eq!(keys(&fields), ["reason", "date1", "care", "consent"]);
    let mut nothing = Vec::new();
    add(Language::En, &mut nothing, kind("date"));
    assert_eq!(keys(&nothing), ["date1"]);
}

#[test]
fn a_new_heading_begins_the_last_section() {
    let mut fields = form();
    add(Language::En, &mut fields, kind("sectionHeader"));
    assert_eq!(keys(&fields).last(), Some(&"sectionHeader1"));
}

#[test]
fn a_new_key_is_not_one_that_a_group_has() {
    let mut fields = vec![json!({
        "key": "medicines",
        "type": "repeatingGroup",
        "label": "Medicines",
        "fields": [{ "key": "number1", "type": "number", "label": "Dose" }],
    })];
    assert_eq!(add(Language::En, &mut fields, kind("number")), "number2");
}

#[test]
fn a_field_moves_one_place_and_never_out_of_the_form() {
    let mut fields = form();
    shift(&mut fields, "consent", true);
    assert_eq!(keys(&fields), ["about", "reason", "consent", "care"]);
    shift(&mut fields, "about", true);
    shift(&mut fields, "care", false);
    shift(&mut fields, "nobody", false);
    assert_eq!(keys(&fields), ["about", "reason", "consent", "care"]);
    shift(&mut fields, "about", false);
    assert_eq!(keys(&fields), ["reason", "about", "consent", "care"]);
}

#[test]
fn whatever_is_written_down_differently_is_still_a_field() {
    let odd = json!({ "key": "odd", "type": "hologram", "options": 5, "conditions": "never" });
    let odd = Field(&odd);
    assert_eq!(odd.label(), "odd");
    assert_eq!(odd.kind_in_words(Language::En), "hologram");
    assert!(odd.choices().is_empty());
    assert!(odd.rules().is_none());
    assert_eq!(of(&Map::new()), &[] as &[Value]);
}

#[test]
fn a_name_becomes_something_a_program_goes_by() {
    assert_eq!(slug("  Sports physical (2026) "), "sports-physical-2026");
    assert_eq!(slug("?!"), "");
}
