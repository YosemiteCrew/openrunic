//! [`Alert`], [`EmptyState`], [`Progress`], [`Toast`] and [`Tooltip`].

use super::{Component, Ground, Room, Story};
use maud::{Html, html};
use openrunic_ui::{
    Alert, AlertTone, Button, ButtonVariant, Card, CardTone, EmptyState, Icon, Progress,
    ProgressTone, Side, Size, Toast, ToastTone, Tooltip,
};

pub fn components() -> Vec<Component> {
    vec![alert(), empty_state(), progress(), toast(), tooltip()]
}

fn small(label: &str, variant: ButtonVariant) -> Html {
    html! { (Button { label, variant, size: Size::Small, ..Button::default() }) }
}

fn alert() -> Component {
    let queued = Alert {
        title: "Import queued",
        message: "Ridgeview Clinic is sending 4 documents. They will appear in Records.",
        ..Alert::new(AlertTone::Info, "Information")
    };
    let unverified = Alert {
        title: "Unverified source",
        message: "This record came from an outside clinic. Check the source before you rely on it.",
        ..Alert::new(AlertTone::Caution, "Caution")
    };
    let above_range = Alert {
        title: "Blood glucose is above range",
        message: "7.4 mmol/L for Testina Patientsson, measured 12 Aug 2026. Repeat the reading.",
        ..Alert::new(AlertTone::Danger, "Error")
    };
    let shared = Alert {
        title: "Record shared",
        message: "Dr. Amara Okafor can now view the 2026 labs for MRN OR-100482.",
        ..Alert::new(AlertTone::Success, "Success")
    };
    let with_action = Alert {
        action: Some(small("View the source", ButtonVariant::Ghost)),
        ..unverified.clone()
    };
    let phone = html! {
        div class="gallery-stack gallery-gap-3 gallery-page--narrow" {
            (Alert { close: "Dismiss", ..with_action.clone() })
            (Alert {
                message: "7.4 mmol/L for Testina Patientsson, measured 12 Aug 2026.",
                body: Some(html! { p class="or-small" { "Recorded as Observation/8867-4." } }),
                close: "Dismiss",
                ..above_range.clone()
            })
        }
    };
    Component {
        group: "Feedback",
        name: "Alert",
        about: "A notice that stands in the page for as long as it is true.",
        stories: vec![
            Story::new(
                "Default",
                "",
                html! {
                    (Alert {
                        title: "This record is not verified",
                        message: "Ridgeview Clinic sent it without a signature. Check the source before \
                                  you rely on it.",
                        ..Alert::new(AlertTone::Info, "Information")
                    })
                },
            ),
            Story::new(
                "Info",
                "Worth knowing, and nothing is wrong.",
                html! { (queued) },
            ),
            Story::new(
                "Caution",
                "Look closely before relying on this.",
                html! { (unverified) },
            ),
            Story::new(
                "Danger",
                "The only one for which a screen reader stops what it is saying.",
                html! { (above_range) },
            ),
            Story::new(
                "Success",
                "Something is done and stays done.",
                html! { (shared) },
            ),
            Story::new(
                "With action",
                "One at most, for the step that the message names.",
                html! { (with_action) },
            ),
            Story::new(
                "Dismissible",
                "Only where the fact is over once somebody has read it.",
                html! {
                    (Alert {
                        title: "Export started",
                        message: "The NDJSON bundle for MRN OR-100482 is being prepared.",
                        close: "Dismiss",
                        ..queued.clone()
                    })
                },
            ),
            Story::new(
                "Tones",
                "A word for a screen reader, an icon of its own shape, and only then the colour.",
                html! {
                    div class="gallery-stack gallery-gap-3 gallery-width-640" {
                        (queued) (unverified) (above_range) (shared)
                    }
                },
            ),
            Story::responsive(
                "The control that closes it is 44 pixels wide and high.",
                phone,
            ),
        ],
    }
}

fn empty_state() -> Component {
    let button = |label, variant, icon| {
        let icon = Some(icon);
        Some(html! { (Button { label, variant, icon, ..Button::default() }) })
    };
    let nothing_yet = EmptyState {
        title: "No records yet",
        message: "Connect a clinic or upload a document and it will appear here.",
        action: button("Connect a clinic", ButtonVariant::Primary, Icon::Plus),
        icon: None,
    };
    let no_documents = EmptyState {
        icon: Some(Icon::FileText),
        title: "No documents in this record",
        message: "Upload a PDF or ask Ridgeview Clinic to send one. It will appear here.",
        action: button("Upload a document", ButtonVariant::Secondary, Icon::Upload),
    };
    let no_match = EmptyState {
        icon: Some(Icon::Search),
        title: "No records match \"glucose 2024\"",
        message: "Try a wider date range, or search by code such as Observation/8867-4.",
        action: button("Clear filters", ButtonVariant::Ghost, Icon::RotateCcw),
    };
    let nobody = EmptyState {
        icon: Some(Icon::Users),
        title: "No care team yet",
        message: "Grant access to a clinician and they will be listed here, with every read in your \
                  audit log.",
        action: button("Grant access", ButtonVariant::Primary, Icon::UserPlus),
    };
    let no_instance = EmptyState {
        icon: Some(Icon::Server),
        title: "No instance connected",
        message: "Point the app at your self-hosted openrunic server to start. Nothing leaves it.",
        action: Some(html! {
            (Button {
                label: "Connect an instance",
                variant: ButtonVariant::Inverse,
                icon_after: Some(Icon::ArrowRight),
                ..Button::default()
            })
        }),
    };
    let phone = EmptyState {
        icon: Some(Icon::Inbox),
        title: "No records for Testina Patientsson",
        message: "MRN OR-100482 has nothing filed since 12 August 2026. Connect a source to fill it.",
        action: button("Connect a clinic", ButtonVariant::Primary, Icon::Plus),
    };
    Component {
        group: "Feedback",
        name: "EmptyState",
        about: "What stands where there is nothing yet.",
        stories: vec![
            Story::new(
                "Default",
                "The mark says nothing that the words do not say, so a screen reader passes over it.",
                html! { (nothing_yet) },
            ),
            Story::new(
                "With icon",
                "What kind of thing there is none of.",
                html! { (no_documents) },
            ),
            Story::new(
                "No results",
                "What was looked for, and then the way out.",
                html! { (no_match) },
            ),
            Story::new(
                "Title only",
                "Where there is nothing to do.",
                html! {
                    (EmptyState {
                        icon: Some(Icon::ShieldCheck),
                        title: "No one has access to your records",
                        ..EmptyState::default()
                    })
                },
            ),
            Story::new(
                "Inside card",
                "",
                html! {
                    (Card {
                        overline: "Care team",
                        title: "Grants",
                        body: html! { (nobody) },
                        ..Card::default()
                    })
                },
            ),
            Story {
                ground: Ground::Espresso,
                ..Story::new(
                    "On espresso",
                    "",
                    html! {
                        (Card {
                            tone: CardTone::Inverse,
                            body: html! { (no_instance) },
                            ..Card::default()
                        })
                    },
                )
            },
            Story::responsive(
                "Closer together, with a button of 44 pixels.",
                html! { (phone) },
            ),
        ],
    }
}

fn progress() -> Component {
    let export = Progress {
        value: Some(1284.0),
        max: 2000.0,
        show_value: true,
        ..Progress::new("Export in progress")
    };
    let of_size = |label, size| Progress {
        value: Some(64.0),
        show_value: true,
        size,
        ..Progress::new(label)
    };
    let stopped = html! {
        div class="gallery-stack gallery-gap-5 gallery-width-420" {
            (Progress {
                value: Some(412.0),
                tone: ProgressTone::Danger,
                label: "Export stopped",
                ..export
            })
            p class="or-caption gallery-quiet" {
                "Stopped after 412 of 2,000 records. Check the connection and start the export again."
            }
        }
    };
    let sizes = html! {
        div class="gallery-stack gallery-gap-5 gallery-width-420" {
            (of_size("Export in progress, small track", Size::Small))
            (of_size("Export in progress, medium track", Size::Medium))
            (of_size("Export in progress, large track", Size::Large))
        }
    };
    let card = |bar: Progress<'_>, words: &str| {
        html! {
            (Card {
                tone: CardTone::White,
                body: html! {
                    div class="gallery-stack gallery-gap-3" {
                        (bar)
                        p class="or-caption gallery-quiet" { (words) }
                    }
                },
                ..Card::default()
            })
        }
    };
    let phone = html! {
        div class="gallery-stack gallery-page--narrow" {
            (card(export, "1,284 of 2,000 records for Testina Patientsson, MRN OR-100482."))
            (card(
                Progress { show_value: true, ..Progress::new("Preparing the next batch") },
                "Still counting. The bar reports no percentage until the batch is sized.",
            ))
        }
    };
    Component {
        group: "Feedback",
        name: "Progress",
        about: "How far something has come.",
        stories: vec![
            Story::new(
                "Default",
                "Without words above it only a screen reader knows what it is about.",
                html! { (Progress { value: Some(64.0), ..Progress::new("Export in progress") }) },
            ),
            Story::new(
                "With value",
                "What is running, and how far.",
                html! { (export) },
            ),
            Story::new(
                "Indeterminate",
                "Nobody knows how far, so a short band travels along the track.",
                html! {
                    (Progress {
                        show_value: true,
                        ..Progress::new("Preparing the records bundle")
                    })
                },
            ),
            Story::new(
                "Success",
                "",
                html! {
                    (Progress {
                        label: "Export complete",
                        value: Some(2000.0),
                        tone: ProgressTone::Success,
                        ..export
                    })
                },
            ),
            Story::new("Danger", "First the fact and then the next step.", stopped),
            Story::new("Sizes", "Only the track gets thicker.", sizes),
            Story::responsive("Thicker, because a phone is held further away.", phone),
        ],
    }
}

fn toast() -> Component {
    let shared = Toast {
        title: "Record shared",
        message: "Dr. Okafor can now view your 2026 labs.",
        ..Toast::new(ToastTone::Success, "Success")
    };
    let revoked = Toast {
        title: "Grant revoked",
        message: "Dr. Okafor no longer has access. The change is in your audit log.",
        close: "Dismiss",
        ..Toast::new(ToastTone::Danger, "Error")
    };
    let queued = Toast {
        title: "Import queued",
        message: "Ridgeview Clinic is sending 4 documents. They will appear in Records.",
        ..Toast::new(ToastTone::Info, "Information")
    };
    let failed = Toast {
        title: "Upload failed",
        message: "The file is larger than 25 MB. Try a smaller export.",
        ..Toast::new(ToastTone::Danger, "Error")
    };
    let stack = [
        Toast {
            title: "Ridgeview Clinic connected",
            message: "",
            close: "Dismiss",
            ..shared.clone()
        },
        Toast {
            title: "12 records imported",
            message: "Latest: blood glucose, 12 Aug 2026.",
            close: "Dismiss",
            ..queued.clone()
        },
        Toast {
            title: "One record could not be read",
            message: "The source sent an unsupported format. openrunic kept the rest.",
            close: "Dismiss",
            ..failed.clone()
        },
    ];
    let phone = html! {
        div class="gallery-stack gallery-gap-3 gallery-page--narrow" {
            (Toast {
                message: "Dr. Okafor can now view your 2026 labs for Testina Patientsson, \
                          MRN OR-100482.",
                action: Some(small("View grant", ButtonVariant::Inverse)),
                close: "Dismiss",
                ..shared.clone()
            })
            (Toast {
                title: "Blood glucose is above range",
                message: "7.4 mmol/L - Above range, measured 12 Aug 2026.",
                close: "Dismiss",
                ..failed.clone()
            })
        }
    };
    Component {
        group: "Feedback",
        name: "Toast",
        about: "A confirmation that passes by.",
        stories: vec![
            Story::new(
                "Default",
                "",
                html! { (Toast { close: "Dismiss", ..shared.clone() }) },
            ),
            Story::new(
                "Tones",
                "The words carry the tone.",
                html! {
                    div class="gallery-stack gallery-gap-3 gallery-stack--end" {
                        (queued) (shared) (failed)
                    }
                },
            ),
            Story::new(
                "With action",
                "One at most, for the step that the message names.",
                html! {
                    (Toast {
                        action: Some(small("Undo", ButtonVariant::Inverse)),
                        ..revoked.clone()
                    })
                },
            ),
            Story::new(
                "With quiet action",
                "A quiet button takes the ink of the surface.",
                html! {
                    (Toast { action: Some(small("Undo", ButtonVariant::Ghost)), ..revoked.clone() })
                },
            ),
            Story::new(
                "Without dismiss",
                "It goes by itself after a while.",
                html! {
                    (Toast {
                        title: "Export started",
                        message: "Your NDJSON bundle for MRN OR-100482 is being prepared.",
                        dismiss_after: Some(6),
                        ..queued.clone()
                    })
                },
            ),
            Story::new(
                "Title only",
                "",
                html! {
                    (Toast {
                        title: "Observation/8867-4 saved",
                        message: "",
                        close: "Dismiss",
                        ..shared.clone()
                    })
                },
            ),
            Story::new(
                "Stack",
                "Three at most, the newest last.",
                html! {
                    div class="gallery-stack gallery-gap-3 gallery-stack--end" {
                        @for toast in &stack { (toast) }
                    }
                },
            ),
            Story::responsive("As wide as its place, with a control of 44 pixels.", phone),
        ],
    }
}

fn tooltip() -> Component {
    fn on_button(id: &str, label: &str, side: Side, words: &str, variant: ButtonVariant) -> Html {
        html! {
            (Tooltip {
                id,
                label,
                side,
                trigger: html! {
                    (Button { label: words, variant, described_by: id, ..Button::default() })
                },
            })
        }
    }
    let secondary = ButtonVariant::Secondary;
    let middle = |name, about, body| Story {
        room: Room::Middle,
        ..Story::new(name, about, body)
    };
    let on_identifier = html! {
        p class="or-body" {
            "Latest reading "
            (Tooltip {
                id: "code",
                label: "Fasting glucose, LOINC 2339-0",
                side: Side::Bottom,
                trigger: html! {
                    span class="or-mono" tabindex="0" aria-describedby="code" { "2339-0" }
                },
            })
            " is 7.4 mmol/L - Above range, measured 12 Aug 2026."
        }
    };
    let on_icon = html! {
        (Tooltip {
            id: "export",
            label: "Export NDJSON",
            side: Side::Bottom,
            trigger: html! {
                (Button {
                    name: "Export NDJSON",
                    icon: Some(Icon::Download),
                    variant: ButtonVariant::Ghost,
                    described_by: "export",
                    ..Button::default()
                })
            },
        })
    };
    let sides = html! {
        div class="gallery-sides" {
            (on_button("top", "Above the trigger", Side::Top, "Top", secondary))
            (on_button("bottom", "Below the trigger", Side::Bottom, "Bottom", secondary))
            (on_button("left", "Left of the trigger", Side::Left, "Left", secondary))
            (on_button("right", "Right of the trigger", Side::Right, "Right", secondary))
        }
    };
    let phone = html! {
        div class="gallery-stack gallery-gap-6 gallery-page--wide" {
            p class="or-body" {
                "Testina Patientsson, MRN OR-100482. Blood glucose 7.4 mmol/L - Above range."
            }
            (Tooltip {
                id: "loinc",
                label: "Fasting glucose, LOINC 2339-0",
                side: Side::Bottom,
                trigger: html! {
                    (Button {
                        label: "What is 2339-0?",
                        variant: secondary,
                        full_width: true,
                        described_by: "loinc",
                        ..Button::default()
                    })
                },
            })
        }
    };
    let quiet = ButtonVariant::Ghost;
    let shared = "Shared with Dr. Okafor on 12 Aug 2026";
    Component {
        group: "Feedback",
        name: "Tooltip",
        about: "A few words more, while somebody points at something or has the focus on it.",
        stories: vec![
            middle(
                "Default",
                "Never the only place where something stands.",
                on_button(
                    "glucose",
                    "Fasting glucose",
                    Side::Top,
                    "Observation/8867-4",
                    secondary,
                ),
            ),
            middle("Sides", "Eight pixels away on every side.", sides),
            middle(
                "On an identifier",
                "What it explains can be reached with the keyboard, and stays readable itself.",
                on_identifier,
            ),
            middle(
                "On an icon control",
                "It repeats the name, which the control has as well.",
                on_icon,
            ),
            middle(
                "Long label",
                "Longer than this belongs into the page.",
                on_button("shared", shared, Side::Bottom, "Care team", quiet),
            ),
            Story::responsive(
                "It wraps instead of running off the screen, and a tap opens it.",
                phone,
            ),
        ],
    }
}
