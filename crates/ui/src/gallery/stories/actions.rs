//! [`Button`] and [`IconButton`].

use super::{Component, Ground, Story};
use maud::html;
use openrunic_ui::{
    Button, ButtonVariant, Card, Icon, IconButton, IconButtonVariant, Input, Press, Size,
};

pub fn components() -> Vec<Component> {
    vec![button(), icon_button()]
}

fn button() -> Component {
    let variants = html! {
        div class="gallery-row" {
            (Button {
                label: "Connect a clinic",
                icon_after: Some(Icon::ArrowRight),
                ..Button::default()
            })
            (Button { label: "Read the docs", variant: ButtonVariant::Secondary, ..Button::default() })
            (Button {
                label: "Export NDJSON",
                variant: ButtonVariant::Ghost,
                icon: Some(Icon::Download),
                ..Button::default()
            })
            (Button {
                label: "Revoke access",
                variant: ButtonVariant::Danger,
                icon: Some(Icon::ShieldOff),
                ..Button::default()
            })
        }
    };
    let sizes = html! {
        div class="gallery-row" {
            (Button {
                label: "Export",
                size: Size::Small,
                icon: Some(Icon::Download),
                ..Button::default()
            })
            (Button { label: "Add a record", ..Button::default() })
            (Button {
                label: "Get started",
                size: Size::Large,
                icon_after: Some(Icon::ArrowRight),
                ..Button::default()
            })
        }
    };
    let inverse = html! {
        div class="gallery-row gallery-paper gallery-paper--inverse" {
            (Button {
                label: "Self-host openrunic",
                variant: ButtonVariant::Inverse,
                ..Button::default()
            })
        }
    };
    let disabled = html! {
        div class="gallery-row" {
            (Button { label: "Revoke access", disabled: true, ..Button::default() })
            (Button {
                label: "Read the docs",
                variant: ButtonVariant::Secondary,
                disabled: true,
                ..Button::default()
            })
            (Button {
                label: "Revoke access",
                variant: ButtonVariant::Danger,
                icon: Some(Icon::ShieldOff),
                disabled: true,
                ..Button::default()
            })
        }
    };
    let states = html! {
        div class="gallery-row" {
            (Button { label: "Book appointment", busy: "Booking", ..Button::default() })
            (Button {
                label: "Unread",
                variant: ButtonVariant::Secondary,
                size: Size::Small,
                pressed: Some(true),
                ..Button::default()
            })
            (Button {
                label: "All",
                variant: ButtonVariant::Ghost,
                size: Size::Small,
                pressed: Some(false),
                ..Button::default()
            })
            (Button {
                label: "Reason for the denial",
                variant: ButtonVariant::Ghost,
                expanded: Some(true),
                controls: "reason",
                ..Button::default()
            })
        }
        p id="reason" class="or-body gallery-below" { "The payer has no referral on file." }
        div class="gallery-stack gallery-width-420 gallery-below" {
            (Input { label: "Message to the care team", name: "message", ..Input::default() })
            div class="gallery-row" {
                (Button {
                    label: "Send",
                    icon: Some(Icon::Send),
                    needs: "message",
                    ..Button::default()
                })
            }
        }
    };
    let phone = html! {
        div class="gallery-stack gallery-gap-3 gallery-page" {
            p class="or-small gallery-quiet" {
                "Consent request for Testina Patientsson, MRN OR-100482, care team of Dr. Okafor."
            }
            (Button {
                label: "Grant access",
                full_width: true,
                icon: Some(Icon::Check),
                ..Button::default()
            })
            (Button {
                label: "Not now",
                full_width: true,
                variant: ButtonVariant::Secondary,
                ..Button::default()
            })
            (Button {
                label: "Revoke access",
                full_width: true,
                variant: ButtonVariant::Danger,
                icon: Some(Icon::ShieldOff),
                ..Button::default()
            })
        }
    };
    Component {
        group: "Actions",
        name: "Button",
        about: "What somebody presses, and the link that looks the same.",
        stories: vec![
            Story::new(
                "Default",
                "One primary button per view.",
                html! { (Button { label: "Connect a clinic", ..Button::default() }) },
            ),
            Story::new(
                "Variants",
                "Primary for the action the view is about, danger for what cannot be undone.",
                variants,
            ),
            Story::new("Sizes", "32, 40 and 48 pixels.", sizes),
            Story {
                ground: Ground::Espresso,
                ..Story::new(
                    "Inverse",
                    "For espresso bands only: bone is the fill there, and espresso the ink.",
                    inverse,
                )
            },
            Story::new("Disabled", "Paler, in the same colours.", disabled),
            Story::new(
                "As link",
                "It opens in a new tab as well, if somebody wants that.",
                html! {
                    (Button {
                        label: "Read the docs",
                        variant: ButtonVariant::Secondary,
                        icon_after: Some(Icon::ExternalLink),
                        press: Press::Open("#docs"),
                        ..Button::default()
                    })
                },
            ),
            Story::new(
                "Disabled link",
                "It has no address then, so no click, no key and no new tab leads anywhere.",
                html! {
                    (Button {
                        label: "All patients",
                        variant: ButtonVariant::Ghost,
                        press: Press::Open("#patients"),
                        disabled: true,
                        ..Button::default()
                    })
                },
            ),
            Story::new(
                "Says what it does",
                "While its form is on the way, while what it switches is on, while what it opens is \
                 open, and until there is something to send. The browser program does the first and \
                 the last.",
                states,
            ),
            Story::new(
                "With icons",
                "An icon repeats what the words say and never takes their place.",
                html! {
                    (Button {
                        label: "Open Testina Patientsson",
                        icon: Some(Icon::FileText),
                        icon_after: Some(Icon::ArrowRight),
                        ..Button::default()
                    })
                },
            ),
            Story::responsive(
                "At least 44 pixels high, and as wide as the page at the end of a form.",
                phone,
            ),
        ],
    }
}

fn icon_button() -> Component {
    let new_record = IconButton {
        variant: IconButtonVariant::Primary,
        ..IconButton::new(Icon::Plus, "New record")
    };
    let export = IconButton {
        variant: IconButtonVariant::Secondary,
        ..IconButton::new(Icon::Download, "Export NDJSON")
    };
    let more = IconButton::new(Icon::Ellipsis, "More actions");
    let edit = |size| IconButton {
        size,
        variant: IconButtonVariant::Secondary,
        ..IconButton::new(Icon::Pencil, "Edit vitals")
    };
    let small = |icon, label, variant| IconButton {
        size: Size::Small,
        variant,
        ..IconButton::new(icon, label)
    };
    let quiet = IconButtonVariant::Ghost;
    let outlined = IconButtonVariant::Secondary;
    let in_toolbar = Card {
        overline: "Observation / 8867-4",
        title: "Heart rate",
        class: "gallery-width-420",
        body: html! {
            div class="gallery-row gallery-row--spread" {
                p class="or-body" { "Testina Patientsson, MRN OR-100482" }
                div class="gallery-row gallery-gap-1" {
                    (small(Icon::Pencil, "Edit observation", quiet))
                    (small(Icon::Share2, "Share with care team", quiet))
                    (small(Icon::Ellipsis, "More actions", quiet))
                }
            }
            p class="or-body gallery-below" { "88 bpm - Within range" }
        },
        footer: Some(html! {
            span class="or-small gallery-quiet" { "Recorded 12 Aug 2026 by Dr. Okafor" }
        }),
        ..Card::default()
    };
    let phone = html! {
        div class="gallery-stack gallery-page" {
            header class="gallery-row gallery-row--spread" {
                h2 class="or-h3" { "Heart rate" }
                (IconButton {
                    size: Size::Large,
                    variant: outlined,
                    ..IconButton::new(Icon::X, "Close record")
                })
            }
            p class="or-small gallery-quiet" {
                "Testina Patientsson, MRN OR-100482, care team of Dr. Okafor."
            }
            div class="gallery-row gallery-gap-2" {
                (small(Icon::Pencil, "Edit observation", outlined))
                (small(Icon::Share2, "Share with care team", outlined))
                (small(Icon::Printer, "Print summary", outlined))
                (small(Icon::Plus, "New record", IconButtonVariant::Primary))
            }
        }
    };
    Component {
        group: "Actions",
        name: "IconButton",
        about: "A square control that shows an icon and has a name.",
        stories: vec![
            Story::new(
                "Default",
                "The name is what a screen reader says and what appears when somebody points at it.",
                html! { (IconButton::new(Icon::X, "Close")) },
            ),
            Story::new(
                "Variants",
                "There is no danger among them: an icon alone never says enough for that.",
                html! { div class="gallery-row" { (new_record) (export) (more) } },
            ),
            Story::new(
                "Sizes",
                "32, 40 and 48 pixels. What is pressed with a finger is large.",
                html! {
                    div class="gallery-row" {
                        (edit(Size::Small)) (edit(Size::Medium)) (edit(Size::Large))
                    }
                },
            ),
            Story::new(
                "Disabled",
                "Paler, in the same colours, and still with its name.",
                html! {
                    div class="gallery-row" {
                        (IconButton { disabled: true, ..new_record })
                        (IconButton { disabled: true, ..export })
                        (IconButton { disabled: true, ..more })
                    }
                },
            ),
            Story::new(
                "In toolbar",
                "Quiet until somebody points at them.",
                html! { (in_toolbar) },
            ),
            Story::responsive(
                "Every one is 44 pixels wide and high, the small ones too.",
                phone,
            ),
        ],
    }
}
