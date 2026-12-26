//! What somebody presses.

use crate::support::{attributes, classes, shown};
use maud::html;
use openrunic_ui::{Button, ButtonVariant, Icon, IconButton, IconButtonVariant, Press, Size};

#[test]
fn a_button_is_called_what_stands_on_it_and_sends_its_form() {
    let button = shown(Button {
        label: "Sign note",
        ..Button::default()
    });
    assert_eq!(button.name("button"), "Sign note");
    assert_eq!(button.attribute("button", "type"), Some("submit"));
    // And it says nothing that nobody has asked for.
    assert_eq!(attributes(&button.one("button")), ["class", "type"]);
}

#[test]
fn a_button_shows_how_much_it_weighs_and_how_high_it_is() {
    for (variant, class) in [
        (ButtonVariant::Primary, "or-btn--primary"),
        (ButtonVariant::Secondary, "or-btn--secondary"),
        (ButtonVariant::Ghost, "or-btn--ghost"),
        (ButtonVariant::Inverse, "or-btn--inverse"),
        (ButtonVariant::Danger, "or-btn--danger"),
    ] {
        let button = shown(Button {
            variant,
            ..Button::default()
        });
        assert_eq!(
            classes(&button.one("button")),
            ["or-btn", class, "or-btn--md"]
        );
    }
    for (variant, class) in [
        (IconButtonVariant::Primary, "or-icon-btn--primary"),
        (IconButtonVariant::Secondary, "or-icon-btn--secondary"),
        (IconButtonVariant::Ghost, "or-icon-btn--ghost"),
    ] {
        let button = shown(IconButton {
            variant,
            ..IconButton::new(Icon::Plus, "Add")
        });
        assert_eq!(
            classes(&button.one("button")),
            ["or-icon-btn", class, "or-icon-btn--md"]
        );
    }
    // Class, and the icon on a button and on an icon button.
    for (size, class, with_label, alone) in [
        (Size::Small, "sm", "15", "16"),
        (Size::Medium, "md", "18", "19"),
        (Size::Large, "lg", "18", "22"),
    ] {
        let button = shown(Button {
            size,
            icon: Some(Icon::Plus),
            ..Button::default()
        });
        assert!(button.has(&format!(".or-btn--{class} svg[width='{with_label}']")));
        let button = shown(IconButton {
            size,
            ..IconButton::new(Icon::Plus, "Add")
        });
        assert!(button.has(&format!(".or-icon-btn--{class} svg[width='{alone}']")));
    }
}

#[test]
fn a_button_is_as_wide_as_its_place_only_if_it_is_told_to() {
    assert!(!shown(Button::default()).has(".or-btn--full"));
    let button = shown(Button {
        full_width: true,
        ..Button::default()
    });
    assert!(button.has("button.or-btn--full"));
}

#[test]
fn icons_stand_around_the_label_and_are_not_said() {
    let button = shown(Button {
        label: "Export",
        icon: Some(Icon::Download),
        icon_after: Some(Icon::ArrowRight),
        ..Button::default()
    });
    assert_eq!(button.name("button"), "Export");
    assert!(button.has("svg.or-btn__icon.lucide-download:first-child"));
    assert!(button.has("svg.or-btn__icon.lucide-arrow-right:last-child"));
    assert_eq!(button.all("button svg[aria-hidden=true]").len(), 2);
}

#[test]
fn a_button_can_show_more_than_a_text() {
    let button = shown(Button {
        content: Some(html! { span class="code" { "99213" } " Office visit" }),
        icon: Some(Icon::Plus),
        ..Button::default()
    });
    assert_eq!(button.name("button"), "99213 Office visit");
    assert!(button.has("button > svg:first-child + span.code"));
}

#[test]
fn twenty_buttons_that_look_the_same_have_names_that_do_not() {
    let button = shown(Button {
        label: "Insurance",
        name: "Insurance for Testina Patientsson",
        ..Button::default()
    });
    assert_eq!(button.name("button"), "Insurance for Testina Patientsson");
    assert_eq!(button.text("button"), "Insurance");
}

#[test]
fn an_icon_alone_has_a_name_for_everybody() {
    for (press, control) in [
        (Press::Submit, "button[type=submit]"),
        (Press::Open("/patients/12"), "a[href='/patients/12']"),
    ] {
        let shown = shown(IconButton {
            press,
            ..IconButton::new(Icon::X, "Close record")
        });
        assert_eq!(shown.name(control), "Close record");
        // Somebody with a mouse reads it when the pointer rests on it.
        assert_eq!(shown.attribute(control, "title"), Some("Close record"));
        assert_eq!(shown.text(control), "");
        assert!(shown.has(".or-icon-btn > svg.or-icon-btn__icon[aria-hidden=true]"));
    }
}

#[test]
fn a_button_that_cannot_be_pressed_says_so() {
    assert!(!shown(Button::default()).has("[disabled]"));
    assert!(!shown(IconButton::new(Icon::Plus, "Add")).has("[disabled]"));
    let button = shown(Button {
        disabled: true,
        ..Button::default()
    });
    assert!(button.has("button[disabled]"));
    let button = shown(IconButton {
        disabled: true,
        ..IconButton::new(Icon::Plus, "Add")
    });
    assert!(button.has("button[disabled]"));
}

#[test]
fn the_server_learns_which_button_it_was() {
    let press = Press::SubmitAs {
        name: "step",
        value: "confirmed",
    };
    let sent = "button[type=submit][name=step][value=confirmed][form=revoke]";
    assert!(
        shown(Button {
            press,
            form: "revoke",
            ..Button::default()
        })
        .has(sent)
    );
    assert!(
        shown(IconButton {
            press,
            form: "revoke",
            ..IconButton::new(Icon::X, "Close")
        })
        .has(sent)
    );
}

#[test]
fn a_button_with_an_address_is_a_link() {
    let link = shown(Button {
        label: "All patients",
        press: Press::Open("/patients"),
        ..Button::default()
    });
    assert_eq!(link.name("a"), "All patients");
    assert_eq!(attributes(&link.one("a")), ["class", "href"]);
    assert_eq!(link.attribute("a", "href"), Some("/patients"));
    assert_eq!(
        classes(&link.one("a")),
        ["or-btn", "or-btn--primary", "or-btn--md"]
    );
    assert!(!link.has("button"));

    let file = shown(Button {
        press: Press::Download("/exports/12"),
        ..Button::default()
    });
    assert!(file.has("a[href='/exports/12'][download]"));
}

#[test]
fn a_link_that_cannot_be_followed_leads_nowhere_and_says_so() {
    let link = shown(Button {
        label: "All patients",
        press: Press::Open("/patients"),
        disabled: true,
        ..Button::default()
    });
    // Without an address no click, no key and no new tab leads anywhere, and Tab passes over it. But
    // then only the role says that it is a link.
    assert_eq!(
        attributes(&link.one("a")),
        ["aria-disabled", "class", "role"]
    );
    assert!(link.has("a[role=link][aria-disabled=true]"));
}

#[test]
fn a_button_says_whether_what_it_stands_for_is_on() {
    let button = |pressed, press| {
        shown(Button {
            label: "Unread",
            pressed,
            press,
            ..Button::default()
        })
    };
    assert!(button(Some(true), Press::Submit).has("button[aria-pressed=true]"));
    assert!(button(Some(false), Press::Submit).has("button[aria-pressed=false]"));
    assert!(!button(None, Press::Submit).has("[aria-pressed]"));
    // Nothing reads `aria-pressed` on a link.
    let open = Press::Open("/inbox?show=unread");
    assert!(button(Some(true), open).has("a[aria-current=true]:not([aria-pressed])"));
    assert!(!button(Some(false), open).has("[aria-current], [aria-pressed]"));
}

#[test]
fn a_button_says_whether_what_it_opens_is_open() {
    for press in [Press::Submit, Press::Open("/claims?open=12")] {
        let button = |open| {
            shown(Button {
                expanded: Some(open),
                controls: "reason",
                described_by: "why",
                id: "opener",
                press,
                ..Button::default()
            })
        };
        let rest = "[aria-controls=reason][aria-describedby=why][id=opener]";
        assert!(button(true).has(&format!("[aria-expanded=true]{rest}")));
        assert!(button(false).has(&format!("[aria-expanded=false]{rest}")));
    }
}

#[test]
fn a_menu_opens_and_closes_without_the_browser_program() {
    let button = |press| {
        shown(Button {
            press,
            ..Button::default()
        })
    };
    let open = button(Press::Menu("areas"));
    assert!(open.has("button[type=button][popovertarget=areas]"));
    assert!(!open.has("[popovertargetaction], [hidden]"));
    let close = button(Press::CloseMenu("areas"));
    assert!(close.has("button[type=button][popovertarget=areas][popovertargetaction=hide]"));
}

#[test]
fn what_only_the_browser_program_can_do_waits_for_it() {
    let button = |press| {
        shown(Button {
            press,
            ..Button::default()
        })
    };
    for (press, told) in [
        (Press::Print, "[data-print]"),
        (Press::Stop, "[data-stop]"),
        (Press::Commands("note"), "[data-slash-open='#note']"),
    ] {
        assert!(button(press).has(&format!("button[type=button][hidden]{told}")));
    }
    // The program shows what the button is a part of, not the button.
    let part = button(Press::Part("start"));
    assert!(part.has("button[type=button][data-part=start]:not([hidden])"));
    for press in [Press::Submit, Press::Open("/patients")] {
        assert!(!button(press).has("[hidden], [data-print], [data-stop], [data-part]"));
    }
}

#[test]
fn somebody_who_goes_back_has_not_finished_the_form() {
    let button = |press| {
        shown(Button {
            closes: true,
            press,
            ..Button::default()
        })
    };
    let step = Press::SubmitAs {
        name: "step",
        value: "back",
    };
    assert!(button(step).has("button[data-close][formnovalidate]"));
    assert!(button(Press::Submit).has("button[data-close][formnovalidate]"));
    assert!(button(Press::Open("/claims")).has("a[data-close]:not([formnovalidate])"));
    // Every other button has the browser check the form first.
    let sign = shown(Button::default());
    assert!(!sign.has("[data-close], [formnovalidate]"));
}

#[test]
fn a_button_knows_what_to_say_while_its_form_is_on_the_way() {
    let button = shown(Button {
        label: "Book appointment",
        busy: "Booking",
        ..Button::default()
    });
    assert_eq!(button.attribute("button", "data-busy"), Some("Booking"));
}

#[test]
fn a_button_waits_for_the_words_it_would_send() {
    let send = |disabled| {
        shown(Button {
            label: "Send",
            needs: "message",
            disabled,
            ..Button::default()
        })
    };
    // Nobody waits for the browser program: the button works until that has loaded.
    assert!(send(false).has("button[data-needs='#message']:not([disabled])"));
    // The program would enable what has to stay disabled, so it does not hear of it.
    assert!(send(true).has("button[disabled]:not([data-needs])"));
}

#[test]
fn a_button_that_only_a_browser_alone_needs_is_there_until_the_program_hides_it() {
    let show = |alone| {
        shown(Button {
            label: "Show",
            alone,
            ..Button::default()
        })
    };
    assert!(show(true).has("button[type=submit][data-alone]:not([hidden])"));
    assert!(show(false).has("button:not([data-alone])"));
}
