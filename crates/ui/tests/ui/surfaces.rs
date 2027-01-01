//! What things stand on.

use crate::support::{attributes, classes, shown};
use maud::{Html, html};
use openrunic_ui::{
    Badge, Button, Card, CardTone, Control, Drawer, DrawerWidth, HeadingLevel, Modal, ModalWidth,
    Press,
};

fn text(words: &str) -> Html {
    html! { p { (words) } }
}

#[test]
fn a_card_is_called_by_its_heading() {
    let card = shown(Card {
        title: "Blood pressure",
        body: text("118 / 74 mmHg"),
        ..Card::default()
    });
    assert_eq!(card.name("section"), "Blood pressure");
    assert_eq!(card.text("section > h2.or-card__title"), "Blood pressure");
    assert_eq!(card.text("section > h2 + p"), "118 / 74 mmHg");
}

#[test]
fn a_card_without_a_heading_can_have_a_name_all_the_same() {
    let card = shown(Card {
        label: "Vitals",
        ..Card::default()
    });
    assert_eq!(card.name("section"), "Vitals");
    assert!(!card.has("section *"));
    // What everybody sees is also what a screen reader says.
    let both = shown(Card {
        title: "Blood pressure",
        label: "Vitals",
        ..Card::default()
    });
    assert_eq!(both.name("section"), "Blood pressure");
    // A section without a name is only a box, and a screen reader passes over it.
    assert_eq!(
        attributes(&shown(Card::default()).one("section")),
        ["class"]
    );
}

#[test]
fn a_heading_stands_where_the_outline_needs_it_and_looks_the_same() {
    for (level, tag) in [
        (HeadingLevel::H2, "h2"),
        (HeadingLevel::H3, "h3"),
        (HeadingLevel::H4, "h4"),
        (HeadingLevel::H5, "h5"),
        (HeadingLevel::H6, "h6"),
    ] {
        let card = shown(Card {
            title: "Medications",
            level,
            ..Card::default()
        });
        let heading = card.one("section > :only-child");
        assert_eq!(heading.value().name(), tag);
        assert_eq!(heading.text().collect::<String>(), "Medications");
        assert_eq!(classes(&heading), ["or-h3", "or-card__title"]);
    }
}

#[test]
fn a_heading_can_show_more_than_the_name() {
    let heading = Some(html! { span class="code" { "99213" } " Office visit" });
    let card = shown(Card {
        title: "Office visit",
        heading: heading.clone(),
        ..Card::default()
    });
    assert_eq!(card.name("section"), "Office visit");
    assert_eq!(card.text("h2 > .code"), "99213");
    assert_eq!(card.text("h2"), "99213 Office visit");
    // Without a name the heading is still there.
    let card = shown(Card {
        heading,
        ..Card::default()
    });
    assert_eq!(card.text("h2"), "99213 Office visit");
}

#[test]
fn a_card_shows_what_it_is_made_of_in_the_order_of_reading() {
    let card = shown(Card {
        overline: "Vitals",
        title: "Blood pressure",
        body: text("118 / 74 mmHg"),
        footer: Some(text("Recorded today, 07:12")),
        id: "vitals",
        class: "chart__card",
        raised: true,
        ..Card::default()
    });
    let parts = card.texts("section[id=vitals] > *");
    let wanted = [
        "Vitals",
        "Blood pressure",
        "118 / 74 mmHg",
        "Recorded today, 07:12",
    ];
    assert_eq!(parts, wanted);
    assert!(card.has("section > p.or-overline.or-card__overline:first-child"));
    assert!(card.has("section > .or-card__footer:last-child"));
    assert_eq!(
        classes(&card.one("section")),
        [
            "or-card",
            "or-card--cream",
            "or-card--raised",
            "chart__card"
        ]
    );
}

#[test]
fn a_card_lies_on_one_of_four_papers() {
    for (tone, class) in [
        (CardTone::Cream, "or-card--cream"),
        (CardTone::Bone, "or-card--bone"),
        (CardTone::White, "or-card--white"),
        (CardTone::Inverse, "or-card--inverse"),
    ] {
        let card = shown(Card {
            tone,
            ..Card::default()
        });
        assert_eq!(classes(&card.one("section")), ["or-card", class]);
    }
}

const BACK: Option<Control> = Some(Control {
    label: "Close",
    press: Press::Open("/care-team"),
});

#[test]
fn a_question_is_said_when_it_appears() {
    let modal = shown(Modal {
        title: "Revoke access for Dr. Amara Okafor?",
        description: "She will lose access to your records immediately.",
        ..Modal::default()
    });
    let dialog = "dialog[open][aria-modal=true]";
    assert_eq!(modal.name(dialog), "Revoke access for Dr. Amara Okafor?");
    assert_eq!(
        modal.description(dialog),
        "She will lose access to your records immediately."
    );
    assert!(modal.has("dialog h2"));
    // The browser program puts the focus on it, and nobody gets there with the Tab key.
    assert!(modal.has("dialog[data-modal][tabindex='-1']"));
    // It is a dialog already, so only a warning says that it is more.
    assert!(!modal.has("dialog[role]"));
    let warning = shown(Modal {
        alert: true,
        ..Modal::default()
    });
    assert!(warning.has("dialog[role=alertdialog]"));
}

#[test]
fn a_dialog_can_be_left_the_way_it_says() {
    for dialog in [
        shown(Modal {
            title: "Revoke access?",
            close: BACK,
            ..Modal::default()
        }),
        shown(Modal {
            close: BACK,
            ..Modal::default()
        }),
        shown(Drawer {
            title: "Ridgeview Clinic",
            close: BACK,
            ..Drawer::default()
        }),
    ] {
        // Escape does what this control does.
        assert_eq!(
            dialog.name("dialog a[href='/care-team'][data-close]"),
            "Close"
        );
    }
    let step = Some(Control {
        label: "Close",
        press: Press::SubmitAs {
            name: "step",
            value: "back",
        },
    });
    let form = shown(Modal {
        close: step,
        ..Modal::default()
    });
    let back = "button[name=step][value=back][data-close][formnovalidate]";
    assert_eq!(form.name(back), "Close");
}

#[test]
fn a_question_without_a_way_back_offers_none() {
    let modal = shown(Modal {
        title: "Your session has ended",
        footer: Some(html! { (Button { label: "Sign in", ..Button::default() }) }),
        ..Modal::default()
    });
    assert!(!modal.has("[data-close]"));
    assert_eq!(modal.texts("button, a"), ["Sign in"]);
}

#[test]
fn a_click_beside_a_dialog_closes_only_what_loses_nothing() {
    let drawer = |close| {
        shown(Drawer {
            close,
            ..Drawer::default()
        })
    };
    assert!(drawer(BACK).has("dialog[closedby=any]"));
    // Without a way back a click could only leave the browser and the server of two minds.
    assert!(!drawer(None).has("[closedby], [data-close]"));
    let modal = shown(Modal {
        close: BACK,
        ..Modal::default()
    });
    assert!(!modal.has("[closedby]"));
}

#[test]
fn a_dialog_shows_what_it_is_made_of_in_the_order_of_reading() {
    let modal = shown(Modal {
        title: "Sign this note?",
        description: "It cannot be changed afterwards.",
        body: Some(text("Two diagnoses, one prescription.")),
        footer: Some(text("Back Sign")),
        ..Modal::default()
    });
    assert_eq!(
        modal.texts("dialog > *"),
        [
            "Sign this note?",
            "It cannot be changed afterwards.",
            "Two diagnoses, one prescription.",
            "Back Sign",
        ]
    );
    let least = shown(Modal::default());
    assert!(!least.has("dialog *, [aria-labelledby], [aria-describedby]"));
}

#[test]
fn a_drawer_shows_what_it_is_made_of_in_the_order_of_reading() {
    let drawer = shown(Drawer {
        title: "Ridgeview Clinic",
        description: Some(html! { "Since " time { "2024" } }),
        meta: Some(html! { (Badge { label: "Active", ..Badge::default() }) }),
        body: text("Six rooms."),
        footer: Some(text("Edit")),
        close: BACK,
        ..Drawer::default()
    });
    let dialog = "dialog[open][data-modal][aria-modal=true][tabindex='-1']";
    assert_eq!(drawer.name(dialog), "Ridgeview Clinic");
    assert_eq!(drawer.description(dialog), "Since 2024");
    assert_eq!(
        drawer.texts("dialog > *"),
        ["Ridgeview ClinicSince 2024Active", "Six rooms.", "Edit"]
    );
    assert!(drawer.has(".or-drawer__heading > h2 + p + .or-drawer__meta > .or-badge"));
    // Only what has the focus moves with the arrow keys, and there may be no control in it at all.
    let body = ".or-drawer__body[role=region][tabindex='0']";
    assert_eq!(drawer.name(body), "Ridgeview Clinic");
    let least = shown(Drawer::default());
    assert!(!least.has("p, .or-drawer__meta, .or-drawer__footer, [aria-describedby]"));
}

#[test]
fn a_dialog_is_as_wide_as_what_is_in_it_needs() {
    for (width, class) in [
        (ModalWidth::Question, "or-modal__dialog--question"),
        (ModalWidth::Decision, "or-modal__dialog--decision"),
        (ModalWidth::Form, "or-modal__dialog--form"),
        (ModalWidth::Reading, "or-modal__dialog--reading"),
    ] {
        let modal = shown(Modal {
            width,
            ..Modal::default()
        });
        assert_eq!(classes(&modal.one("dialog")), ["or-modal__dialog", class]);
    }
    for (width, class) in [
        (DrawerWidth::Form, "or-drawer__panel--form"),
        (DrawerWidth::Wide, "or-drawer__panel--wide"),
        (DrawerWidth::Record, "or-drawer__panel--record"),
    ] {
        let drawer = shown(Drawer {
            width,
            ..Drawer::default()
        });
        assert_eq!(classes(&drawer.one("dialog")), ["or-drawer__panel", class]);
    }
}

#[test]
fn a_dialog_in_front_of_another_has_an_id_of_its_own() {
    let page = shown(html! {
        (Drawer { title: "Claim 2041", ..Drawer::default() })
        (Modal { title: "Void this claim?", ..Modal::default() })
        (Modal { title: "Discard it?", id: "discard", ..Modal::default() })
    });
    assert_eq!(page.name("dialog[id=drawer]"), "Claim 2041");
    assert_eq!(page.name("dialog[id=dialog]"), "Void this claim?");
    assert_eq!(page.name("dialog[id=discard]"), "Discard it?");
}
