//! What somebody types or chooses from a list.

use crate::support::{Shown, attributes, shown};
use maud::html;
use openrunic_ui::{Choice, Icon, Input, InputKind, Select, Textarea};

/// The three kinds of field, each with the same label, name, id, hint and mistake.
fn fields(label: &str, name: &str, id: &str, hint: &str, error: &str) -> [Shown; 3] {
    [
        shown(Input {
            label,
            name,
            id,
            hint,
            error,
            ..Input::default()
        }),
        shown(Select {
            label,
            name,
            id,
            hint,
            error,
            ..Select::default()
        }),
        shown(Textarea {
            label,
            name,
            id,
            hint,
            error,
            ..Textarea::default()
        }),
    ]
}

/// The element that is sent.
const CONTROL: &str = "input, select, textarea";

#[test]
fn a_field_is_called_by_its_label() {
    for field in fields("Given name", "given_name", "", "", "") {
        assert_eq!(field.name(CONTROL), "Given name");
        assert_eq!(field.attribute(CONTROL, "name"), Some("given_name"));
        // Nothing is said that is not there, and nothing refers to what is not there.
        assert_eq!(field.description(CONTROL), "");
        assert!(!field.has("[aria-label], [aria-invalid], [aria-describedby], p"));
    }
}

#[test]
fn a_hint_is_said_after_the_name_of_a_field() {
    for field in fields("MRN", "mrn", "", "As printed on the card.", "") {
        assert_eq!(field.name(CONTROL), "MRN");
        assert_eq!(field.description(CONTROL), "As printed on the card.");
        assert!(!field.has("[aria-invalid], [class*='--error'], p svg"));
    }
}

#[test]
fn what_is_wrong_with_a_field_is_said_instead_of_the_hint() {
    let error = "No patient has this number. Check the card.";
    for field in fields("MRN", "mrn", "", "As printed on the card.", error) {
        assert!(field.has("[class*='--error'] [aria-invalid=true]"));
        assert_eq!(field.description(CONTROL), error);
        assert_eq!(field.texts("p"), [error]);
        // Not by red alone.
        assert!(field.has("p > svg.lucide-circle-alert[aria-hidden=true]"));
    }
}

#[test]
fn the_ids_of_a_field_begin_with_its_own() {
    for field in fields("MRN", "mrn", "patient-mrn", "", "Not a number.") {
        assert_eq!(field.attribute(CONTROL, "id"), Some("patient-mrn"));
        assert_eq!(field.name(CONTROL), "MRN");
        assert!(field.has("p[id=patient-mrn-message]"));
    }
    let field = shown(Textarea {
        id: "visit-reason",
        max_length: Some(140),
        ..Textarea::default()
    });
    assert!(field.has("p[id=visit-reason-counter]"));
}

#[test]
fn a_field_without_an_id_gets_one_that_is_an_id() {
    let id = |name, label| {
        let [input, ..] = fields(label, name, "", "", "");
        input.attribute("input", "id").unwrap().to_owned()
    };
    assert_eq!(id("mrn", "MRN"), "mrn");
    // Without a name of its own it is called after its label.
    assert_eq!(id("", "Search claims"), "Search_20_claims");
    // Spaces would make several ids out of one, and these two must not be the same.
    assert_eq!(id("<5", ""), "_3c_5");
    assert_eq!(id(">5", ""), "_3e_5");
    assert_eq!(id("lines.0.amount", ""), "lines_2e_0_2e_amount");
}

#[test]
fn a_field_whose_label_nobody_sees_still_has_a_name() {
    for field in [
        shown(Input {
            label: "Search claims",
            label_hidden: true,
            ..Input::default()
        }),
        shown(Select {
            label: "Search claims",
            label_hidden: true,
            ..Select::default()
        }),
    ] {
        assert!(!field.has("label"));
        assert_eq!(
            field.attribute(CONTROL, "aria-label"),
            Some("Search claims")
        );
    }
}

#[test]
fn a_field_tells_the_browser_what_is_typed_into_it() {
    for (kind, word) in [
        (InputKind::Text, "text"),
        (InputKind::Date, "date"),
        (InputKind::Email, "email"),
        (InputKind::Number, "number"),
        (InputKind::Password, "password"),
        (InputKind::Search, "search"),
        (InputKind::Time, "time"),
    ] {
        let input = shown(Input {
            kind,
            ..Input::default()
        });
        assert_eq!(input.attribute("input", "type"), Some(word));
        // A browser refuses everything between whole numbers unless it is told not to.
        let step = (kind == InputKind::Number).then_some("any");
        assert_eq!(input.attribute("input", "step"), step);
    }
}

#[test]
fn a_field_shows_what_is_in_it_but_never_a_password() {
    let input = |kind| {
        shown(Input {
            kind,
            value: "typed before",
            ..Input::default()
        })
    };
    let text = input(InputKind::Text);
    assert_eq!(text.attribute("input", "value"), Some("typed before"));
    assert_eq!(input(InputKind::Password).attribute("input", "value"), None);
}

#[test]
fn a_field_is_ready_for_whoever_fills_it_in() {
    let states = "[required][readonly][disabled][autofocus]";
    let input = shown(Input {
        placeholder: "OR-100482",
        autocomplete: "off",
        required: true,
        read_only: true,
        disabled: true,
        autofocus: true,
        ..Input::default()
    });
    let wanted = format!("input[placeholder='OR-100482'][autocomplete=off]{states}");
    assert!(input.has(&format!(".or-input--disabled {wanted}")));
    let textarea = shown(Textarea {
        placeholder: "Since when, and how often",
        required: true,
        read_only: true,
        disabled: true,
        autofocus: true,
        ..Textarea::default()
    });
    let wanted = format!("textarea[placeholder='Since when, and how often']{states}");
    assert!(textarea.has(&format!(".or-textarea--disabled {wanted}")));
    let select = shown(Select {
        required: true,
        disabled: true,
        autofocus: true,
        ..Select::default()
    });
    assert!(select.has(".or-select--disabled select[required][disabled][autofocus]"));
    // Whatever is not asked for is not there, because a browser reads `disabled="false"` as a yes.
    let [input, select, textarea] = fields("", "", "", "", "");
    let least = ["class", "id"];
    assert_eq!(attributes(&input.one("input")), ["class", "id", "type"]);
    assert_eq!(attributes(&select.one("select")), least);
    assert_eq!(
        attributes(&textarea.one("textarea")),
        ["class", "id", "rows"]
    );
}

#[test]
fn a_field_shows_what_belongs_to_it_on_both_sides() {
    let input = shown(Input {
        label: "Glucose",
        icon: Some(Icon::Droplet),
        suffix: "mg/dL",
        mono: true,
        class: "vitals__glucose",
        ..Input::default()
    });
    assert!(input.has(".or-input.vitals__glucose"));
    assert!(input.has("svg.or-input__icon.lucide-droplet[aria-hidden=true] + input"));
    assert_eq!(input.text("input.or-input__control--mono + span"), "mg/dL");
    assert_eq!(input.name("input"), "Glucose");
    let [plain, ..] = fields("Glucose", "", "", "", "");
    assert!(!plain.has("svg, .or-input__suffix, .or-input__control--mono"));
}

#[test]
fn a_field_with_a_list_below_it_says_where_the_list_is() {
    let input = Input {
        label: "Patient",
        name: "patient",
        options: "matches",
        ..Input::default()
    };
    let field = |filters| {
        shown(html! {
            (Input { filters, ..input })
            ul id="matches" role="listbox" {}
        })
    };
    let combobox = "input[role=combobox][aria-expanded=true][aria-autocomplete=list]";
    assert_eq!(field(false).name(combobox), "Patient");
    assert_eq!(
        field(false).attribute(combobox, "aria-controls"),
        Some("matches")
    );
    // Without this the server finds the matches, and the browser program leaves the list alone.
    assert!(!field(false).has("[data-filter]"));
    assert_eq!(field(true).attribute("input", "data-filter"), Some(""));
    // Letters may only stand apart where the page says so.
    let apart = Input {
        filters: true,
        letters_apart: true,
        ..input
    };
    assert_eq!(
        shown(apart).attribute("input", "data-filter"),
        Some("apart")
    );
    // The browser would lay what was typed here before over the list, unless the page asks for that.
    assert!(field(false).has("input[autocomplete=off]"));
    let asked = Input {
        autocomplete: "name",
        ..input
    };
    assert!(shown(asked).has("input[autocomplete=name]"));
}

#[test]
fn a_field_can_suggest_what_is_often_typed_there() {
    let room = |list| {
        shown(Input {
            label: "Room",
            list,
            ..Input::default()
        })
    };
    // Anything else can be typed as well, so it is no menu, and the browser offers the list by itself.
    assert!(room("rooms").has("input[list=rooms]:not([role])"));
    assert!(!room("").has("[list]"));
}

#[test]
fn a_text_comes_back_as_it_was_typed() {
    // A browser throws away the first line break in a text area.
    for text in [
        "",
        "\nIndented by a line",
        "Two\nlines",
        "\r\n\r\nTwo empty ones",
    ] {
        let textarea = shown(Textarea {
            value: text,
            ..Textarea::default()
        });
        // The reader is one of those that make one line break out of the two characters.
        assert_eq!(textarea.text("textarea"), text.replace("\r\n", "\n"));
    }
}

#[test]
fn a_text_area_is_as_high_as_its_lines() {
    let [_, _, usual] = fields("", "", "", "", "");
    assert_eq!(usual.attribute("textarea", "rows"), Some("3"));
    let high = shown(Textarea {
        rows: 6,
        grows: true,
        mono: true,
        enter_sends: true,
        ..Textarea::default()
    });
    let control = "textarea.or-textarea__control--mono[rows='6'][data-grow][data-enter]";
    assert!(high.has(&format!(".or-textarea--grow {control}")));
    assert!(!usual.has(".or-textarea--grow, .or-textarea__control--mono"));
}

#[test]
fn a_counter_counts_like_the_browser_that_refuses_the_next_letter() {
    // The text, what is left to type, and what stands below it.
    for (value, max_length, counted, full) in [
        ("", 10, "0 / 10", false),
        ("Headache", 10, "8 / 10", false),
        ("Headache for", 12, "12 / 12", true),
        ("Headache for days", 12, "17 / 12", true),
        // One letter, and one emoji of two characters.
        ("é", 2, "1 / 2", false),
        ("🙂", 2, "2 / 2", true),
        // A line break, as somebody types it and as a form sends it.
        ("1\n2", 4, "3 / 4", false),
        ("1\r\n2", 4, "3 / 4", false),
    ] {
        let textarea = shown(Textarea {
            name: "reason",
            value,
            max_length: Some(max_length),
            ..Textarea::default()
        });
        let most = max_length.to_string();
        assert_eq!(textarea.attribute("textarea", "maxlength"), Some(&*most));
        assert_eq!(textarea.description("textarea"), counted);
        let counter = "p.or-textarea__counter[data-counter='#reason']";
        assert_eq!(textarea.text(counter), counted);
        assert_eq!(
            textarea.has(&format!("{counter}[data-full]")),
            full,
            "{value}"
        );
    }
}

#[test]
fn a_text_can_have_an_end_that_is_not_counted() {
    let textarea = |hint| {
        shown(Textarea {
            label: "Your question",
            hint,
            max_length: Some(8000),
            uncounted: true,
            ..Textarea::default()
        })
    };
    let without = textarea("");
    assert_eq!(without.attribute("textarea", "maxlength"), Some("8000"));
    assert_eq!(without.attribute("textarea", "aria-describedby"), None);
    assert!(!without.has(".or-textarea__footer, .or-textarea__counter"));
    let with_a_hint = textarea("One at a time.");
    assert_eq!(with_a_hint.description("textarea"), "One at a time.");
    assert!(!with_a_hint.has(".or-textarea__counter"));
}

#[test]
fn the_hint_is_said_before_the_count() {
    let textarea = |hint, error| {
        shown(Textarea {
            label: "Reason for visit",
            hint,
            error,
            max_length: Some(140),
            ..Textarea::default()
        })
        .description("textarea")
    };
    assert_eq!(textarea("One sentence.", ""), "One sentence. 0 / 140");
    assert_eq!(
        textarea("One sentence.", "Too short."),
        "Too short. 0 / 140"
    );
}

fn provider(value: &str) -> Shown {
    shown(Select {
        label: "Provider",
        name: "provider",
        value,
        options: vec![
            Choice::new("", "Everybody"),
            Choice::new("p1", "Dr. Okafor"),
            Choice::new(String::from("p2"), format!("Dr. {}", "Lindqvist")),
        ],
        class: "filters__provider",
        ..Select::default()
    })
}

#[test]
fn a_menu_offers_every_option_and_says_which_one_is_chosen() {
    let select = provider("p1");
    assert_eq!(select.name("select[name=provider]"), "Provider");
    assert_eq!(
        select.texts("option"),
        ["Everybody", "Dr. Okafor", "Dr. Lindqvist"]
    );
    let values: Vec<_> = select
        .all("option")
        .iter()
        .map(|one| one.attr("value"))
        .collect();
    assert_eq!(values, [Some(""), Some("p1"), Some("p2")]);
    assert_eq!(select.text("option[selected]"), "Dr. Okafor");
    assert_eq!(provider("").text("option[selected]"), "Everybody");
    assert!(select.has(".or-select.filters__provider"));
    // The arrow is a picture of what the browser says by itself.
    assert!(select.has("select + svg.or-select__chevron[aria-hidden=true]"));
}

#[test]
fn a_menu_can_go_on_in_parts_that_have_a_heading_each() {
    let menu = shown(Select {
        label: "Visit",
        name: "visit",
        value: "v2",
        options: vec![Choice::new("v1", "Testersen")],
        groups: vec![
            ("Earlier", vec![Choice::new("v2", "Newcomer")]),
            ("Later", Vec::new()),
        ],
        ..Select::default()
    });
    assert_eq!(menu.texts("option"), ["Testersen", "Newcomer"]);
    assert_eq!(
        menu.texts("select > optgroup[label=Earlier] > option"),
        ["Newcomer"]
    );
    assert_eq!(menu.text("option[selected]"), "Newcomer");
    // A heading with nothing below it would only be in the way.
    assert_eq!(menu.all("optgroup").len(), 1);
}

#[test]
fn a_field_outside_of_its_form_says_which_one_it_belongs_to() {
    let (label, name, form) = ("Provider", "provider", "filters");
    for field in [
        shown(Select {
            label,
            name,
            form,
            ..Select::default()
        }),
        shown(Input {
            label,
            name,
            form,
            ..Input::default()
        }),
    ] {
        assert!(field.has("[name=provider][form=filters]"));
    }
    assert!(!provider("p1").has("[form]"));
}

#[test]
fn a_menu_does_not_claim_a_value_that_is_not_on_offer() {
    assert!(!provider("p9").has("option[selected]"));
}
