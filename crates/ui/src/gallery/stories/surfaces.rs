//! [`Card`], [`Drawer`] and [`Modal`].

use super::{Component, Room, Story};
use maud::{Html, html};
use openrunic_ui::{
    Badge, BadgeTone, Button, ButtonVariant, Card, CardTone, Control, Description, DescriptionList,
    Drawer, DrawerWidth, Icon, Input, Modal, ModalWidth, Press, Size,
};

pub fn components() -> Vec<Component> {
    vec![card(), drawer(), modal()]
}

fn quiet(label: &str) -> Html {
    html! { (Button { label, variant: ButtonVariant::Ghost, ..Button::default() }) }
}

fn card() -> Component {
    let words = |words: &str| html! { p class="or-body" { (words) } };
    let pressure = || Card {
        overline: "Vitals",
        title: "Blood pressure",
        body: words("118 / 74 mmHg, measured this morning. Within range."),
        ..Card::default()
    };
    let history = html! {
        (Button {
            label: "History",
            variant: ButtonVariant::Ghost,
            size: Size::Small,
            icon_after: Some(Icon::ArrowRight),
            ..Button::default()
        })
    };
    let small = |overline, title, text| Card {
        overline,
        title,
        body: words(text),
        ..Card::default()
    };
    let tones = html! {
        div class="gallery-columns-260 gallery-gap-4" {
            (small("Vitals", "Blood pressure", "118 / 74 mmHg, in range."))
            (Card {
                tone: CardTone::Bone,
                ..small("Source", "Ridgeview Clinic", "Connected 12 August 2026.")
            })
            (Card {
                tone: CardTone::White,
                overline: "Identifier",
                title: "Observation",
                body: html! { p class="or-mono" { "Observation/8867-4" } },
                ..Card::default()
            })
            (Card {
                tone: CardTone::Inverse,
                ..small(
                    "Self-hosted",
                    "Your instance",
                    "Every clinical rule is published. Nothing leaves your server.",
                )
            })
        }
    };
    let nested = Card {
        overline: "Care team",
        title: "Access granted",
        body: html! {
            p class="or-body" {
                "Dr. Okafor can read records for Testina Patientsson, MRN OR-100482."
            }
            (Card {
                tone: CardTone::White,
                class: "gallery-gap-2",
                body: html! {
                    p class="or-caption gallery-quiet" { "Last read" }
                    p class="or-mono" { "12 Aug 2026, 07:12 - Observation/8867-4" }
                },
                ..Card::default()
            })
        },
        ..Card::default()
    };
    let order = Card {
        title: "Lipid panel 57698-3",
        heading: Some(html! { "Lipid panel " span class="or-mono gallery-quiet" { "57698-3" } }),
        body: words("Fasting. Drawn at the clinic."),
        ..Card::default()
    };
    let phone = html! {
        div class="gallery-columns-240 gallery-gap-3 gallery-page--narrow" {
            (small("Today", "Blood glucose", "7.4 mmol/L - Above range"))
            (small("Today", "Resting heart rate", "62 bpm - In range"))
            (Card {
                footer: Some(html! {
                    (Button {
                        label: "Open records",
                        variant: ButtonVariant::Ghost,
                        size: Size::Small,
                        full_width: true,
                        ..Button::default()
                    })
                }),
                ..small("Records", "Ridgeview Clinic", "4 new documents since 12 August 2026.")
            })
        }
    };
    Component {
        group: "Surfaces",
        name: "Card",
        about: "A part of the page that belongs together.",
        stories: vec![
            Story::new("Default", "", html! { (pressure()) }),
            Story::new(
                "With footer",
                "",
                html! { (Card { footer: Some(history), ..pressure() }) },
            ),
            Story::new(
                "With a code in its heading",
                "The heading shows more than text, and the card is called by all of it.",
                html! { (order) },
            ),
            Story::new(
                "Tones",
                "Bone is the page, cream lies on it, white is for fields and tables, and espresso stands \
                 out.",
                tones,
            ),
            Story::new(
                "Raised",
                "One per screen may throw a shadow.",
                html! { (Card { raised: true, ..pressure() }) },
            ),
            Story::new(
                "Nested data surface",
                "The one card that may lie in another is a white one with a table or fields.",
                html! { (nested) },
            ),
            Story::new(
                "No overflow on long unbroken title",
                "A title without a single space stays inside.",
                html! {
                    div class="gallery-narrow" data-testid="overflow-wrapper" {
                        (Card {
                            title: &"x".repeat(500),
                            overline: "Overflow guard",
                            ..Card::default()
                        })
                    }
                },
            ),
            Story::responsive("16 pixels of room inside, and 24 from 768.", phone),
        ],
    }
}

/// The way back, which in the gallery leads to the story with this address.
const fn close(to: &str) -> Control<'_> {
    Control {
        label: "Close",
        press: Press::Open(to),
    }
}

fn drawer() -> Component {
    let close = Some(close("surfaces-drawer--default.html"));
    let form = Drawer {
        title: "Edit facility",
        description: Some(html! { "Changes apply to appointments booked from now on." }),
        close,
        body: html! {
            div class="gallery-stack" {
                (Input {
                    label: "Name",
                    name: "name",
                    value: "Ridgeview Clinic",
                    ..Input::default()
                })
                (Input {
                    label: "Telephone",
                    name: "telephone",
                    value: "555 0100",
                    ..Input::default()
                })
            }
        },
        footer: Some(html! {
            (quiet("Cancel"))
            (Button { label: "Save changes", ..Button::default() })
        }),
        ..Drawer::default()
    };
    let line = |term, value: &str| Description {
        term,
        value: html! { (value) },
        ..Description::default()
    };
    let record = Drawer {
        title: "Claim CLM-2041",
        description: Some(html! { "Testina Patientsson, visit of 12 Aug 2026" }),
        meta: Some(html! {
            (Badge { label: "Denied", tone: BadgeTone::Danger, ..Badge::default() })
            (Badge { label: "2 of 3 lines", ..Badge::default() })
        }),
        close,
        width: DrawerWidth::Record,
        body: html! {
            (DescriptionList {
                caption: "Claim",
                items: &[
                    line("Payer", "Harbour Health Plan"),
                    line("Charged", "$ 180.00"),
                    line("Reason", "The payer has no referral on file."),
                ],
            })
        },
        footer: Some(html! { (Button { label: "Send again", ..Button::default() }) }),
        ..Drawer::default()
    };
    let over_the_page = |name, about, drawer: &Drawer<'_>| Story {
        room: Room::All,
        ..Story::new(name, about, html! { (drawer) })
    };
    Component {
        group: "Surfaces",
        name: "Drawer",
        about: "One record next to the list it came from.",
        stories: vec![
            over_the_page("Default", "480 pixels, for a form.", &form),
            over_the_page(
                "Wide",
                "640 pixels, for a form with something next to it.",
                &Drawer {
                    width: DrawerWidth::Wide,
                    ..form.clone()
                },
            ),
            over_the_page(
                "With a record",
                "720 pixels, with how it is going below the title.",
                &record,
            ),
            Story::responsive(
                "The whole screen, with the buttons in view.",
                html! { (record) },
            ),
        ],
    }
}

fn modal() -> Component {
    let danger = Button {
        label: "Revoke access",
        variant: ButtonVariant::Danger,
        icon: Some(Icon::ShieldOff),
        ..Button::default()
    };
    let revoke = || Modal {
        title: "Revoke access for Dr. Amara Okafor?",
        description: "She will lose access to your records immediately. You can grant it again later.",
        close: Some(close("surfaces-modal--from-a-trigger.html")),
        footer: Some(html! { (quiet("Cancel")) (danger) }),
        ..Modal::default()
    };
    let grant = Modal {
        width: ModalWidth::Decision,
        title: "Grant access to Ridgeview Clinic?",
        description: "They can read the records below until 12 November 2026. You can end it sooner.",
        body: Some(html! {
            (Card {
                tone: CardTone::White,
                overline: "Scope",
                title: "Testina Patientsson",
                body: html! {
                    p class="or-small gallery-quiet" { "MRN OR-100482" }
                    p class="or-body" {
                        "Observations, medications and clinic letters from 12 August 2026 onward."
                    }
                    p class="or-mono" { "Observation/8867-4" }
                },
                ..Card::default()
            })
        }),
        footer: Some(html! {
            (quiet("Not now"))
            (Button { label: "Grant access", icon: Some(Icon::Check), ..Button::default() })
        }),
        ..revoke()
    };
    let expired = Modal {
        title: "Your session expired",
        description: "Sign in again to keep reading records. Nothing you entered was lost.",
        close: None,
        footer: Some(html! {
            (Button {
                label: "Sign in again",
                icon_after: Some(Icon::ArrowRight),
                ..Button::default()
            })
        }),
        ..Modal::default()
    };
    let revoked = Modal {
        title: "Grant revoked",
        description: "Dr. Okafor no longer has access. The change is in your audit log.",
        footer: None,
        ..revoke()
    };
    let export = Modal {
        width: ModalWidth::Reading,
        title: "Export your records",
        description: "The export is an NDJSON bundle of every FHIR resource on this instance.",
        body: Some(html! {
            (Card {
                tone: CardTone::White,
                overline: "Bundle",
                title: "128 records across 6 sources",
                body: html! {
                    p class="or-body" { "Last built 12 Aug 2026, 07:12. Ready in about a minute." }
                },
                ..Card::default()
            })
        }),
        footer: Some(html! {
            (quiet("Cancel"))
            (Button { label: "Export NDJSON", icon: Some(Icon::Download), ..Button::default() })
        }),
        ..revoke()
    };
    let form = Modal {
        width: ModalWidth::Form,
        title: "Book an appointment",
        description: "",
        body: Some(html! {
            div class="gallery-stack" {
                (Input {
                    label: "Reason",
                    name: "reason",
                    autofocus: true,
                    ..Input::default()
                })
            }
        }),
        footer: Some(html! {
            (quiet("Cancel"))
            (Button { label: "Book appointment", busy: "Booking", ..Button::default() })
        }),
        ..revoke()
    };
    let over_the_page = |name, about, modal: &Modal<'_>| Story {
        room: Room::All,
        ..Story::new(name, about, html! { (modal) })
    };
    let from_a_button = html! {
        div class="gallery-page--wide" {
            (Button { press: Press::Open("surfaces-modal--default.html"), ..danger.clone() })
        }
    };
    Component {
        group: "Surfaces",
        name: "Modal",
        about: "A question that has to be answered before anything else.",
        stories: vec![
            over_the_page(
                "Default",
                "The way back first, and the step itself last.",
                &revoke(),
            ),
            over_the_page(
                "Warning",
                "A screen reader says all of it at once.",
                &Modal {
                    alert: true,
                    ..revoke()
                },
            ),
            over_the_page(
                "With content",
                "What there is to look at lies on white.",
                &grant,
            ),
            over_the_page("Form", "The focus starts in its first field.", &form),
            over_the_page(
                "Required decision",
                "Without a way back: there is no control in the corner, and Escape does nothing.",
                &expired,
            ),
            over_the_page("Copy only", "Nothing to do but to read it.", &revoked),
            over_the_page("Wide", "720 pixels, for something to read.", &export),
            Story {
                room: Room::All,
                ..Story::new(
                    "From a trigger",
                    "It leads to the same page with the question in it, and closing leads back here.",
                    from_a_button,
                )
            },
            Story {
                room: Room::Phone,
                ..over_the_page(
                    "Responsive",
                    "The whole screen, with buttons as wide as it.",
                    &revoke(),
                )
            },
        ],
    }
}
