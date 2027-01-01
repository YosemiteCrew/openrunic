use serde_json::json;

use super::*;

fn form() -> Vec<Value> {
    let form = json!([
        { "key": "smoker", "type": "boolean", "label": "Do you smoke?" },
        { "key": "amount", "type": "number", "label": "Cigarettes a day" },
        { "key": "since", "type": "date", "label": "Since when?" },
        { "key": "why", "type": "shortText", "label": "Why?" },
        {
            "key": "help",
            "type": "multiSelect",
            "label": "What would help",
            "options": [{ "value": "gum", "label": "Chewing gum" }],
        },
        { "key": "consent", "type": "signature", "label": "Signed" },
    ]);
    form.as_array().unwrap().clone()
}

fn there_and_back(t: Language, typed: &str) -> Shows {
    let mut fields = form();
    let rule = rule(t, typed, "consent", &fields);
    let conditions: Vec<Rule> = rule.into_iter().collect();
    fields.last_mut().unwrap()["conditions"] = json!(conditions);
    Shows::of(t, Field(fields.last().unwrap()), &fields)
}

#[test]
fn a_sentence_about_every_kind_of_question_is_understood() {
    for sentence in [
        "Show when Do you smoke? is Yes",
        "Show when Do you smoke? is No",
        "Show when Cigarettes a day is 20",
        "Show when Cigarettes a day is 0.5",
        "Show when Since when? is 2020-02-29",
        "Show when Why? is Habit, mostly",
        "Show when What would help is Chewing gum",
    ] {
        assert_eq!(
            there_and_back(Language::En, sentence),
            Shows::When(sentence.to_owned())
        );
    }
    let spanish = "Mostrar cuando Do you smoke? sea Sí";
    assert_eq!(
        there_and_back(Language::Es, spanish),
        Shows::When(spanish.to_owned())
    );
}

#[test]
fn small_letters_and_spaces_around_it_do_not_matter() {
    assert_eq!(
        there_and_back(Language::En, "  show WHEN do you smoke? is yes "),
        Shows::When("Show when Do you smoke? is Yes".to_owned())
    );
}

#[test]
fn a_sentence_that_is_not_about_the_form_is_no_rule() {
    for sentence in [
        "Show when Do you smoke? is Perhaps",
        "Show when Do you drink? is Yes",
        "Show when Cigarettes a day is many",
        "Show when Cigarettes a day is NaN",
        "Show when Since when? is 2021-02-29",
        "Show when Why? is ",
        "Show when What would help is A walk",
        "Show when Signed is Yes",
        "If they smoke",
        "ñ",
    ] {
        assert_eq!(
            there_and_back(Language::En, sentence),
            Shows::Always,
            "{sentence}"
        );
    }
}

#[test]
fn a_field_does_not_depend_on_itself() {
    let typed = "Show when Do you smoke? is Yes";
    assert_eq!(rule(Language::En, typed, "smoker", &form()), None);
}

#[test]
fn a_rule_without_a_sentence_is_left_alone() {
    let smokes =
        json!({ "kind": "compare", "field": "smoker", "operator": "equals", "value": true });
    let not =
        json!({ "kind": "compare", "field": "smoker", "operator": "notEquals", "value": true });
    let gone = json!({ "kind": "compare", "field": "gone", "operator": "equals", "value": true });
    let wrong = json!({ "kind": "compare", "field": "smoker", "operator": "equals", "value": 7.0 });
    let removed =
        json!({ "kind": "compare", "field": "help", "operator": "equals", "value": "patch" });
    for conditions in [
        json!([{ "effect": "hide", "when": smokes }]),
        json!([{ "effect": "show", "when": not }]),
        json!([{ "effect": "show", "when": gone }]),
        json!([{ "effect": "show", "when": wrong }]),
        json!([{ "effect": "show", "when": removed }]),
        json!([{ "effect": "show", "when": smokes }, { "effect": "require", "when": smokes }]),
        json!("nothing the engine reads"),
    ] {
        let field = json!({ "key": "more", "type": "shortText", "conditions": conditions });
        assert_eq!(
            Shows::of(Language::En, Field(&field), &form()),
            Shows::Otherwise,
            "{conditions}"
        );
    }
}

#[test]
fn what_can_be_chosen_is_suggested() {
    let expected = [
        "Show when Do you smoke? is Yes",
        "Show when Do you smoke? is No",
        "Show when What would help is Chewing gum",
    ];
    assert_eq!(sentences(Language::En, "consent", &form()), expected);
    assert_eq!(sentences(Language::En, "smoker", &form()).len(), 1);
}

#[test]
fn the_longest_question_that_fits_is_meant_and_of_two_with_one_name_the_first() {
    let all = json!([
        { "key": "pain", "type": "shortText", "label": "Pain" },
        { "key": "night", "type": "boolean", "label": "Pain is worse at night" },
        { "key": "again", "type": "boolean", "label": "Pain is worse at night" },
    ]);
    let all = all.as_array().unwrap();
    for (typed, meant) in [
        ("Show when Pain is worse at night is Yes", "night"),
        ("Show when Pain is worse", "pain"),
    ] {
        let rule = rule(Language::En, typed, "", all).unwrap();
        let Condition::Compare { field, .. } = rule.when else {
            panic!("{typed}");
        };
        assert_eq!(field, meant, "{typed}");
    }
}
