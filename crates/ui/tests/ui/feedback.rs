//! What is going on.

use crate::support::{attributes, classes, shown};
use maud::html;
use openrunic_ui::{
    Alert, AlertTone, Button, EmptyState, Icon, IconButton, Press, Progress, ProgressTone, Side,
    Size, Toast, ToastTone, Tooltip,
};

#[test]
fn a_notice_says_how_serious_it_is_to_everybody() {
    // Only danger interrupts a screen reader. If everything did, nobody would listen.
    for (tone, class, role, icon) in [
        (AlertTone::Info, "or-alert--info", "status", "info"),
        (
            AlertTone::Caution,
            "or-alert--caution",
            "status",
            "triangle-alert",
        ),
        (
            AlertTone::Danger,
            "or-alert--danger",
            "alert",
            "octagon-alert",
        ),
        (AlertTone::Success, "or-alert--success", "status", "check"),
    ] {
        let alert = shown(Alert {
            title: "Unverified source",
            message: "Check it before you rely on it.",
            ..Alert::new(tone, "The word for it")
        });
        assert_eq!(classes(&alert.one("div[role]")), ["or-alert", class]);
        assert_eq!(alert.attribute("div[role]", "role"), Some(role));
        assert!(alert.has(&format!("div > svg.lucide-{icon}[aria-hidden=true]")));
        assert_eq!(
            alert.texts(".or-alert > .or-alert__tone, .or-alert__body > span"),
            [
                "The word for it",
                "Unverified source",
                "Check it before you rely on it."
            ]
        );
        // As long as the fact stands, nobody can take the notice away.
        assert!(!alert.has("button"));
    }
}

#[test]
fn a_confirmation_says_what_became_of_it_to_everybody() {
    for (tone, class, role, icon) in [
        (ToastTone::Info, "or-toast--info", "status", "info"),
        (ToastTone::Success, "or-toast--success", "status", "check"),
        (
            ToastTone::Danger,
            "or-toast--danger",
            "alert",
            "triangle-alert",
        ),
    ] {
        let toast = shown(Toast {
            title: "Record shared",
            message: "Dr. Okafor can now view it.",
            ..Toast::new(tone, "The word for it")
        });
        assert_eq!(classes(&toast.one("div[role]")), ["or-toast", class]);
        assert_eq!(toast.attribute("div[role]", "role"), Some(role));
        assert!(toast.has(&format!("div > svg.lucide-{icon}[aria-hidden=true]")));
        assert_eq!(
            toast.texts(".or-toast > .or-toast__tone, .or-toast__body > span"),
            [
                "The word for it",
                "Record shared",
                "Dr. Okafor can now view it."
            ]
        );
        assert!(!toast.has("button, [data-dismiss-after]"));
    }
}

#[test]
fn a_message_leaves_out_what_it_was_not_given() {
    let alert = shown(Alert::new(AlertTone::Info, "Note"));
    assert!(!alert.has(".or-alert__body *"));
    assert_eq!(attributes(&alert.one("div[role]")), ["class", "role"]);
    let toast = shown(Toast::new(ToastTone::Info, "Note"));
    assert!(!toast.has(".or-toast__body *"));
    assert_eq!(attributes(&toast.one("div[role]")), ["class", "role"]);
}

#[test]
fn a_message_can_have_more_in_it() {
    let action = html! {
        (Button { label: "View the source", press: Press::Open("/documents/12"), ..Button::default() })
    };
    let alert = shown(Alert {
        message: "This record came from an outside clinic.",
        body: Some(html! { ul { li { "Received yesterday" } } }),
        action: Some(action.clone()),
        icon: Some(Icon::WifiOff),
        id: "source",
        class: "chart__notice",
        ..Alert::new(AlertTone::Caution, "Caution")
    });
    assert!(alert.has(".or-alert__body > .or-alert__message + ul + a[href='/documents/12']"));
    assert_eq!(alert.all("svg").len(), 1);
    assert!(alert.has(".or-alert--caution.chart__notice[id=source] > svg.lucide-wifi-off"));
    let toast = shown(Toast {
        message: "It is on its way.",
        action: Some(action),
        id: "sent",
        ..Toast::new(ToastTone::Info, "Note")
    });
    assert!(toast.has("[id=sent] .or-toast__message + a[href='/documents/12']"));
}

#[test]
fn a_message_can_be_taken_away_once_the_browser_program_is_there() {
    let messages = [
        shown(Alert {
            close: "Dismiss",
            ..Alert::new(AlertTone::Info, "Note")
        }),
        shown(Toast {
            close: "Dismiss",
            ..Toast::new(ToastTone::Info, "Note")
        }),
    ];
    for message in messages {
        // It must not send a form that it happens to stand in, and without the program it would do
        // nothing at all.
        assert_eq!(
            message.name("[role] > button:last-child[type=button][data-dismiss][hidden]"),
            "Dismiss"
        );
        assert!(message.has("button > svg.lucide-x[aria-hidden=true]"));
    }
}

#[test]
fn a_confirmation_can_pass_by_on_its_own() {
    let toast = shown(Toast {
        dismiss_after: Some(6),
        ..Toast::new(ToastTone::Success, "Success")
    });
    assert_eq!(
        toast.attribute("[role=status]", "data-dismiss-after"),
        Some("6")
    );
}

#[test]
fn where_there_is_nothing_yet_stands_what_to_do_next() {
    let empty = shown(EmptyState {
        title: "No records match \"glucose 2024\"",
        message: "Try a wider date range.",
        action: Some(html! {
            (Button { label: "Clear filters", press: Press::Open("/records"), ..Button::default() })
        }),
        icon: Some(Icon::Search),
    });
    // Most of them stand right below the title of a page, and no level may be left out there.
    assert_eq!(empty.text("h2.or-h3"), "No records match \"glucose 2024\"");
    assert_eq!(empty.text("h2 + p"), "Try a wider date range.");
    assert!(empty.has(".or-empty-state__action > a[href='/records']"));
    assert!(empty.has("svg.or-empty-state__icon.lucide-search[aria-hidden=true][width='32']"));
}

#[test]
fn where_there_is_nothing_yet_the_mark_is_only_decoration() {
    let empty = shown(EmptyState {
        title: "No records yet",
        ..EmptyState::default()
    });
    assert!(empty.has("span.or-empty-state__glyph[aria-hidden=true]"));
    assert!(!empty.has("svg, p, .or-empty-state__action"));
}

#[test]
fn a_bar_says_how_far_something_has_come() {
    let bar = Progress {
        value: Some(1284.0),
        max: 2000.0,
        ..Progress::new("Export in progress")
    };
    let quiet = shown(bar);
    let track = "[role=progressbar][aria-valuemin='0'][aria-valuemax='2000'][aria-valuenow='1284']";
    assert_eq!(quiet.name(track), "Export in progress");
    // In whole percent, because "1284 of 2000" is no answer to how far it is.
    assert_eq!(quiet.attribute(track, "aria-valuetext"), Some("64%"));
    assert_eq!(
        quiet.attribute("svg.or-progress__fill", "width"),
        Some("64%")
    );
    assert!(!quiet.has(".or-progress__header, .or-progress--indeterminate"));
    let loud = shown(Progress {
        show_value: true,
        ..bar
    });
    assert_eq!(
        loud.texts(".or-progress__header > span"),
        ["Export in progress", "64%"]
    );
    assert_eq!(loud.name(track), "Export in progress");
}

#[test]
fn a_bar_never_leaves_its_scale() {
    // The value, the scale, and what a screen reader is told of both.
    for (value, max, now, most, percent) in [
        (-5.0, 100.0, "0", "100", "0%"),
        (-0.0, 100.0, "0", "100", "0%"),
        (250.0, 200.0, "200", "200", "100%"),
        (0.4, 1.0, "0.4", "1", "40%"),
        // Nothing can be measured on a scale that is none.
        (50.0, 0.0, "50", "100", "50%"),
        (50.0, -20.0, "50", "100", "50%"),
        (50.0, f64::NAN, "50", "100", "50%"),
        (50.0, f64::INFINITY, "50", "100", "50%"),
    ] {
        let bar = shown(Progress {
            value: Some(value),
            max,
            ..Progress::new("Import")
        });
        let bar = bar.one("[role=progressbar]");
        let said = ["aria-valuenow", "aria-valuemax", "aria-valuetext"].map(|name| bar.attr(name));
        assert_eq!(
            said,
            [Some(now), Some(most), Some(percent)],
            "{value} of {max}"
        );
    }
}

#[test]
fn a_bar_does_not_invent_how_far_something_has_come() {
    for value in [None, Some(f64::NAN), Some(f64::INFINITY)] {
        let bar = shown(Progress {
            value,
            show_value: true,
            ..Progress::new("Import")
        });
        assert!(bar.has(".or-progress--indeterminate"));
        assert!(!bar.has("[aria-valuenow], [aria-valuetext], .or-progress__value, svg[width]"));
        assert_eq!(bar.text(".or-progress__label"), "Import");
    }
}

#[test]
fn a_bar_has_a_colour_and_a_height() {
    for (tone, class) in [
        (ProgressTone::Accent, "accent"),
        (ProgressTone::Success, "success"),
        (ProgressTone::Danger, "danger"),
    ] {
        let bar = shown(Progress {
            tone,
            value: Some(1.0),
            ..Progress::new("Import")
        });
        let wanted = ["or-progress".to_owned(), format!("or-progress--{class}")];
        assert_eq!(classes(&bar.one(".or-progress"))[..2], wanted);
    }
    for (size, class) in [
        (Size::Small, "sm"),
        (Size::Medium, "md"),
        (Size::Large, "lg"),
    ] {
        let bar = shown(Progress {
            size,
            ..Progress::new("Import")
        });
        assert!(bar.has(&format!(".or-progress--{class}")));
    }
}

#[test]
fn the_words_of_a_tooltip_are_said_whether_they_show_or_not() {
    for (side, class) in [
        (Side::Top, "top"),
        (Side::Bottom, "bottom"),
        (Side::Left, "left"),
        (Side::Right, "right"),
    ] {
        let tooltip = shown(Tooltip {
            id: "format",
            label: "One record per line",
            side,
            trigger: html! {
                (IconButton { described_by: "format", ..IconButton::new(Icon::Download, "Export") })
            },
        });
        assert_eq!(tooltip.name("button"), "Export");
        assert_eq!(tooltip.description("button"), "One record per line");
        let bubble = format!(".or-tooltip > button + [role=tooltip].or-tooltip__bubble--{class}");
        // The stylesheet opens it. `hidden` would take it away from a screen reader as well.
        assert!(tooltip.has(&format!("{bubble}:not([hidden]):not([aria-hidden])")));
    }
    // Two of them on one page would share an empty id.
    assert!(!shown(Tooltip::default()).has("[id]"));
}
