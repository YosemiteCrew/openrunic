//! What somebody ticks. The three of them are alike, so what is true of one is asked of all.

use crate::support::{attributes, shown};
use openrunic_ui::{Checkbox, Radio, Switch};

#[test]
fn a_choice_is_called_by_its_label_and_nobody_has_made_it_yet() {
    let choices = [
        shown(Checkbox {
            label: "Share labs",
            name: "share",
            ..Checkbox::default()
        }),
        shown(Radio {
            label: "Share labs",
            name: "share",
            ..Radio::default()
        }),
        shown(Switch {
            label: "Share labs",
            name: "share",
            ..Switch::default()
        }),
    ];
    for (choice, kind) in choices.iter().zip(["checkbox", "radio", "checkbox"]) {
        let input = format!("input[type={kind}]");
        // By the label and not by `aria-label`, so that a click on the words counts as well.
        assert_eq!(choice.attribute("label", "for"), Some("share"));
        assert_eq!(choice.name(&input), "Share labs");
        assert_eq!(choice.description(&input), "");
        let said = attributes(&choice.one(&input));
        let said: Vec<_> = said.into_iter().filter(|name| *name != "role").collect();
        assert_eq!(said, ["class", "id", "name", "type"]);
    }
    assert!(choices[2].has("input[role=switch]"));
    assert!(!choices[0].has("[role]") && !choices[1].has("[role]"));
}

#[test]
fn a_choice_is_sent_as_what_it_stands_for() {
    let sent = "input[name=scope][value=labs]";
    assert!(
        shown(Checkbox {
            name: "scope",
            value: "labs",
            ..Checkbox::default()
        })
        .has(sent)
    );
    assert!(
        shown(Radio {
            name: "scope",
            value: "labs",
            ..Radio::default()
        })
        .has(sent)
    );
    assert!(
        shown(Switch {
            name: "scope",
            value: "labs",
            ..Switch::default()
        })
        .has(sent)
    );
}

#[test]
fn a_choice_shows_the_state_it_is_in() {
    let states = "input[checked][required][disabled][autofocus]";
    let checkbox = shown(Checkbox {
        checked: true,
        required: true,
        disabled: true,
        autofocus: true,
        ..Checkbox::default()
    });
    assert!(checkbox.has(&format!(".or-checkbox--disabled {states}")));
    let radio = shown(Radio {
        checked: true,
        required: true,
        disabled: true,
        autofocus: true,
        ..Radio::default()
    });
    assert!(radio.has(&format!(".or-radio--disabled {states}")));
    let switch = shown(Switch {
        checked: true,
        disabled: true,
        ..Switch::default()
    });
    assert!(switch.has(".or-switch--disabled input[checked][disabled]"));
    for usual in [
        shown(Checkbox::default()),
        shown(Radio::default()),
        shown(Switch::default()),
    ] {
        let states = "[class*='--'], [checked], [required], [disabled], [autofocus]";
        assert!(!usual.has(states));
    }
}

#[test]
fn a_hint_is_said_after_the_name() {
    let hint = "Your care team keeps their access.";
    for choice in [
        shown(Checkbox {
            label: "Share labs",
            hint,
            ..Checkbox::default()
        }),
        shown(Radio {
            label: "Share labs",
            hint,
            ..Radio::default()
        }),
        shown(Switch {
            label: "Share labs",
            hint,
            ..Switch::default()
        }),
    ] {
        assert_eq!(choice.name("input"), "Share labs");
        assert_eq!(choice.description("input"), hint);
        assert!(!choice.has("p svg"));
    }
}

#[test]
fn what_is_wrong_with_a_box_is_said_instead_of_the_hint() {
    let checkbox = shown(Checkbox {
        label: "I have read this",
        hint: "Two minutes.",
        error: "Tick this before you go on.",
        ..Checkbox::default()
    });
    assert!(checkbox.has(".or-checkbox--error input[aria-invalid=true]"));
    assert_eq!(checkbox.description("input"), "Tick this before you go on.");
    assert_eq!(checkbox.texts("p"), ["Tick this before you go on."]);
    // Not by red alone.
    assert!(checkbox.has("p > svg.lucide-circle-alert[aria-hidden=true]"));
}

#[test]
fn a_box_without_a_visible_label_has_a_name_all_the_same() {
    let checkbox = shown(Checkbox {
        label: "Select claim CLM-2041",
        label_hidden: true,
        name: "claim",
        value: "2041",
        ..Checkbox::default()
    });
    assert_eq!(checkbox.name("input"), "Select claim CLM-2041");
    assert!(!checkbox.has("label"));
}

#[test]
fn what_is_drawn_beside_the_input_is_not_said() {
    assert!(
        shown(Checkbox::default()).has("input + span.or-checkbox__box[aria-hidden=true] > svg")
    );
    assert!(shown(Radio::default()).has("input + span.or-radio__box[aria-hidden=true] > span"));
    // A switch is drawn by the stylesheet alone.
    assert!(!shown(Switch::default()).has(".or-switch__control *"));
}

#[test]
fn choices_that_are_sent_under_one_name_are_told_apart() {
    let radios = shown(maud::html! {
        (Radio { label: "Metric", name: "units", value: "metric", hint: "mmol/L", ..Radio::default() })
        (Radio { label: "US", name: "units", value: "us", hint: "mg/dL", checked: true, ..Radio::default() })
    });
    assert_eq!(radios.name("input[name=units][value=metric]"), "Metric");
    assert_eq!(radios.description("input[value=metric]"), "mmol/L");
    assert_eq!(radios.name("input[name=units][value=us]"), "US");
    assert_eq!(radios.description("input[value=us]"), "mg/dL");
    assert_eq!(radios.attribute("input[checked]", "value"), Some("us"));
}

#[test]
fn a_choice_can_have_an_id_of_its_own() {
    for choice in [
        shown(Checkbox {
            label: "Share labs",
            hint: "Until 2027.",
            id: "share-labs",
            name: "scope",
            ..Checkbox::default()
        }),
        shown(Radio {
            label: "Share labs",
            hint: "Until 2027.",
            id: "share-labs",
            name: "scope",
            ..Radio::default()
        }),
        shown(Switch {
            label: "Share labs",
            hint: "Until 2027.",
            id: "share-labs",
            name: "scope",
            ..Switch::default()
        }),
    ] {
        assert_eq!(choice.name("input[id=share-labs]"), "Share labs");
        assert_eq!(choice.description("input"), "Until 2027.");
    }
}

#[test]
fn a_switch_can_be_a_part_of_something_that_no_form_sends() {
    let switch = shown(Switch {
        label: "Read answers aloud",
        part: "switch",
        ..Switch::default()
    });
    assert!(switch.has("input[role=switch][data-part=switch]:not([name])"));
    assert_eq!(switch.name("input"), "Read answers aloud");
}
