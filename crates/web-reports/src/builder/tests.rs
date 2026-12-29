use super::*;

const EN: Language = Language::En;

fn definition() -> Map<String, Value> {
    let definition = json!({
        "kept": "whatever else is in it",
        "fields": [
            { "key": "smoker", "type": "boolean", "label": "Do you smoke?", "required": true },
            {
                "key": "help",
                "type": "singleSelect",
                "label": "What would help",
                "options": [
                    { "value": "a", "label": "Chewing gum" },
                    { "value": "b", "label": "A walk" },
                ],
                "promote": { "reportable": true, "graphable": true },
                "layout": { "columnSpan": 6 },
            },
        ],
    });
    definition.as_object().unwrap().clone()
}

fn typed(field: &str) -> Draft {
    let definition = definition();
    let all = fields::of(&definition);
    Draft::of(EN, fields::find(all, field).unwrap(), all)
}

fn help(draft: &Draft) -> Value {
    let edited = draft.apply(EN, &definition(), "help").unwrap();
    edited.definition["fields"][1].clone()
}

#[test]
fn a_field_that_is_saved_as_it_was_does_not_change() {
    for field in ["smoker", "help"] {
        let edited = typed(field).apply(EN, &definition(), field).unwrap();
        assert_eq!(edited.definition, definition());
        assert_eq!(edited.field, field);
    }
}

#[test]
fn what_the_page_does_not_ask_about_stays() {
    let draft = Draft {
        label: " What helps ".to_owned(),
        help_text: "More than one is fine.".to_owned(),
        required: true,
        graphable: false,
        ..typed("help")
    };
    let field = help(&draft);
    assert_eq!(field["label"], "What helps");
    assert_eq!(field["helpText"], "More than one is fine.");
    assert_eq!(field["required"], true);
    assert_eq!(field["promote"], json!({ "reportable": true }));
    assert_eq!(field["layout"], json!({ "columnSpan": 6 }));
}

#[test]
fn a_choice_that_was_there_keeps_its_value_and_new_words_are_a_new_choice() {
    let draft = Draft {
        choices: "A walk\n\n  Nicotine patches\nA\n?\n!".to_owned(),
        ..typed("help")
    };
    let choices = [
        ("b", "A walk"),
        ("nicotine-patches", "Nicotine patches"),
        ("a-2", "A"),
        ("option", "?"),
        ("option-2", "!"),
    ];
    let choices = choices.map(|(value, label)| json!({ "value": value, "label": label }));
    assert_eq!(help(&draft)["options"], json!(choices));
}

#[test]
fn whatever_nobody_can_answer_is_refused_at_its_field() {
    let refused = |draft: Draft, name: &str| {
        let mistakes = draft.apply(EN, &definition(), "help").unwrap_err();
        mistakes.of(name).unwrap().to_owned()
    };
    let there = || typed("help");
    for (draft, name, why) in [
        (
            Draft {
                label: "  ".to_owned(),
                ..there()
            },
            "label",
            "Give the field a label.",
        ),
        (
            Draft {
                choices: " \n ".to_owned(),
                ..there()
            },
            "choices",
            "Give at least one choice.",
        ),
        (
            Draft {
                choices: "A walk\nA walk".to_owned(),
                ..there()
            },
            "choices",
            "Two choices are the same. Remove one of them.",
        ),
        (
            Draft {
                show_when: "If they smoke".to_owned(),
                ..there()
            },
            "showWhen",
            "Write it as in the example, with a question of this form and one of its answers.",
        ),
    ] {
        assert_eq!(refused(draft, name), why);
    }
}

#[test]
fn a_sentence_becomes_a_rule_and_an_empty_one_takes_it_away() {
    let draft = Draft {
        show_when: "Show when Do you smoke? is Yes".to_owned(),
        ..typed("help")
    };
    let edited = draft.apply(EN, &definition(), "help").unwrap();
    let rule = json!([{
        "effect": "show",
        "when": { "kind": "compare", "field": "smoker", "operator": "equals", "value": true },
    }]);
    assert_eq!(edited.definition["fields"][1]["conditions"], rule);
    let draft = Draft {
        show_when: String::new(),
        ..draft
    };
    let edited = draft.apply(EN, &edited.definition, "help").unwrap();
    assert_eq!(edited.definition, definition());
}

#[test]
fn a_rule_without_a_sentence_outlives_a_change() {
    let mut definition = definition();
    let rule = json!([{
        "effect": "require",
        "when": { "kind": "compare", "field": "smoker", "operator": "equals", "value": true },
    }]);
    definition["fields"][1]["conditions"] = rule.clone();
    let draft = Draft {
        label: "What helps".to_owned(),
        ..typed("help")
    };
    let edited = draft.apply(EN, &definition, "help").unwrap();
    assert_eq!(edited.definition["fields"][1]["conditions"], rule);
    assert_eq!(edited.definition["fields"][1]["label"], "What helps");
}

#[test]
fn nothing_is_changed_in_a_field_that_is_gone_and_no_kind_is_added_that_is_not_offered() {
    assert!(typed("help").apply(EN, &definition(), "gone").is_err());
    let draft = Draft {
        kind: "staticText".to_owned(),
        ..Draft::default()
    };
    assert!(draft.apply(EN, &definition(), "").is_err());
}
