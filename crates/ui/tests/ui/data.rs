//! What is known.

use crate::support::{attributes, classes, shown};
use maud::{Html, html};
use openrunic_ui::{
    Align, Badge, BadgeTone, Column, Control, Description, DescriptionList, Icon, Press,
    StatusTone, Table, Tag, VitalStat,
};

#[test]
fn a_badge_says_in_a_word_what_its_colour_and_icon_repeat() {
    for (tone, class, icon) in [
        (BadgeTone::Neutral, "or-badge--neutral", "info"),
        (BadgeTone::Success, "or-badge--success", "check"),
        (BadgeTone::Danger, "or-badge--danger", "triangle-alert"),
        (BadgeTone::Accent, "or-badge--accent", "sparkle"),
        (BadgeTone::Ink, "or-badge--ink", "circle"),
    ] {
        let badge = shown(Badge {
            label: "Above range",
            tone,
            ..Badge::default()
        });
        assert_eq!(badge.text("span"), "Above range");
        assert_eq!(classes(&badge.one("span")), ["or-badge", class]);
        let icon = format!("span > svg.or-badge__icon.lucide-{icon}[aria-hidden=true]");
        assert!(badge.has(&icon), "{tone:?}");
    }
}

#[test]
fn a_badge_can_have_another_icon_or_none() {
    let badge = shown(Badge {
        label: "Sample received",
        icon: Some(Icon::FlaskConical),
        ..Badge::default()
    });
    assert_eq!(badge.all("svg").len(), 1);
    assert!(badge.has("svg.lucide-flask-conical"));
    let badge = shown(Badge {
        label: "Draft",
        text_only: true,
        ..Badge::default()
    });
    assert!(!badge.has("svg"));
    assert_eq!(badge.text(".or-badge--neutral"), "Draft");
}

#[test]
fn a_tag_says_what_something_is() {
    let tag = shown(Tag {
        label: "Cardiology",
        ..Tag::default()
    });
    assert_eq!(tag.text("span"), "Cardiology");
    assert_eq!(classes(&tag.one("span")), ["or-tag"]);
    assert!(!tag.has("button, a, svg"));
    let code = shown(Tag {
        label: "Observation/8867-4",
        mono: true,
        class: "claim__code",
        ..Tag::default()
    });
    assert!(code.has(".or-tag.or-tag--mono.claim__code"));
}

#[test]
fn the_control_that_removes_a_tag_says_which_one() {
    let tag = |press| {
        shown(Tag {
            label: "Cardiology",
            remove: Some(Control {
                label: "Remove Cardiology",
                press,
            }),
            ..Tag::default()
        })
    };
    let link = tag(Press::Open("/patients"));
    assert_eq!(
        link.name("a.or-tag__remove[href='/patients']"),
        "Remove Cardiology"
    );
    assert!(link.has(".or-tag--removable > a > svg.lucide-x[aria-hidden=true]"));
    let button = tag(Press::SubmitAs {
        name: "remove",
        value: "cardiology",
    });
    let button_in_it = "button.or-tag__remove[name=remove][value=cardiology]";
    assert_eq!(button.name(button_in_it), "Remove Cardiology");
}

struct Reading {
    code: &'static str,
    value: &'static str,
}

const READINGS: [Reading; 2] = [
    Reading {
        code: "8867-4",
        value: "88",
    },
    Reading {
        code: "8480-6",
        value: "118",
    },
];

fn readings(caption: &str) -> Html {
    html! {
        (Table {
            rows: &READINGS,
            caption,
            columns: &[
                Column {
                    header: "Code",
                    mono: true,
                    cell: &|reading| html! { (reading.code) },
                    ..Column::default()
                },
                Column {
                    header: "Value",
                    numeric: true,
                    cell: &|reading| html! { (reading.value) },
                    ..Column::default()
                },
                Column {
                    header: "State",
                    align: Some(Align::Center),
                    cell: &|_| html! {
                        (Badge { label: "In range", tone: BadgeTone::Success, ..Badge::default() })
                    },
                    ..Column::default()
                },
                Column { header: "Note", ..Column::default() },
            ],
            row_id: &|reading| format!("reading-{}", reading.code),
            id: "readings",
        })
    }
}

#[test]
fn every_value_of_a_table_stands_under_its_heading() {
    let table = shown(readings("Readings of today"));
    assert_eq!(
        table.texts("thead th[scope=col]"),
        ["Code", "Value", "State", "Note"]
    );
    let rows = table.all("tbody tr.or-table__row");
    let rows: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            let cells = row.child_elements();
            cells.map(|cell| cell.text().collect()).collect()
        })
        .collect();
    // A column that shows nothing still has its cell, or everything after it would stand under the
    // wrong heading.
    assert_eq!(rows[0], ["8867-4", "88", "In range", ""]);
    assert_eq!(rows[1], ["8480-6", "118", "In range", ""]);
    assert_eq!(rows.len(), 2);
    assert_eq!(table.all("td > .or-badge--success").len(), 2);
}

#[test]
fn numbers_stand_on_the_right_and_codes_in_mono() {
    let table = shown(readings(""));
    let of = |selector: &str| {
        let cells = table.all(selector);
        cells.iter().map(classes).collect::<Vec<_>>()
    };
    assert_eq!(
        of("th"),
        [
            ["or-table__th", "or-table__cell--left"],
            ["or-table__th", "or-table__cell--right"],
            ["or-table__th", "or-table__cell--center"],
            ["or-table__th", "or-table__cell--left"],
        ]
    );
    let cells = of("tbody tr:first-child td");
    let first_two = ["or-table__cell--mono", "or-table__cell--numeric"];
    assert_eq!(
        cells[0],
        ["or-table__td", "or-table__cell--left", first_two[0]]
    );
    assert_eq!(
        cells[1],
        ["or-table__td", "or-table__cell--right", first_two[1]]
    );
    assert_eq!(cells[2], ["or-table__td", "or-table__cell--center"]);
}

/// What a row is about stays in view while the rest of it is moved, so it has a box that says how much room it may take.
#[test]
fn the_first_cell_of_a_row_has_a_box_for_the_name() {
    let table = shown(readings(""));
    let rows = table.all("tbody tr").len();
    let names = table.all("tbody td:first-child > .or-table__name > div");
    let names: Vec<String> = names.iter().map(|name| name.text().collect()).collect();
    assert_eq!(names, ["8867-4", "8480-6"]);
    // The heading keeps to the same half, and the other columns have no such box.
    assert_eq!(table.all("th:first-child > .or-table__name > div").len(), 1);
    assert_eq!(table.all(".or-table__name").len(), rows + 1);
}

#[test]
fn a_choice_of_side_wins_over_that_of_the_numbers() {
    for (align, class) in [
        (Align::Left, "left"),
        (Align::Center, "center"),
        (Align::Right, "right"),
    ] {
        let table = shown(Table {
            rows: &READINGS,
            columns: &[Column {
                numeric: true,
                align: Some(align),
                ..Column::default()
            }],
            ..Table::default()
        });
        assert_eq!(table.all(&format!("td.or-table__cell--{class}")).len(), 2);
    }
}

#[test]
fn somebody_without_a_mouse_can_scroll_a_table() {
    let table = shown(readings("Readings of today"));
    let frame = ".or-table[id=readings] > .or-table__scroll[tabindex='0']";
    assert_eq!(
        table.name(&format!("{frame}[role=region]")),
        "Readings of today"
    );
    assert_eq!(table.text("table > caption"), "Readings of today");
    // A region without a name would only be noise.
    let table = shown(readings(""));
    assert!(table.has(&format!("{frame}:not([role]):not([aria-label])")));
    assert!(!table.has("caption"));
}

#[test]
fn a_row_is_known_again_by_its_id() {
    let table = shown(readings(""));
    assert_eq!(
        table.text("tr[id='reading-8480-6'] > td:first-child"),
        "8480-6"
    );
    let table = shown(Table {
        rows: &READINGS,
        ..Table::default()
    });
    assert_eq!(table.all("tbody tr:not([id])").len(), 2);
}

#[test]
fn a_table_with_nothing_in_it_still_says_what_would_be() {
    let table = shown(Table::<Reading> {
        columns: &[Column {
            header: "Code",
            ..Column::default()
        }],
        ..Table::default()
    });
    assert_eq!(table.texts("th"), ["Code"]);
    assert!(!table.has("tbody tr"));
}

fn patient(caption: &str) -> Html {
    html! {
        (DescriptionList {
            caption,
            items: &[
                Description {
                    term: "Name",
                    value: html! { "Testina Patientsson" },
                    ..Description::default()
                },
                Description {
                    term: "MRN",
                    value: html! { "OR-100482" },
                    mono: true,
                    ..Description::default()
                },
                Description {
                    term: "Phone",
                    value: html! { "555 0100" },
                    numeric: true,
                    ..Description::default()
                },
                // Two of the same name are two lines.
                Description {
                    term: "Phone",
                    value: html! { (Badge { label: "None", ..Badge::default() }) },
                    ..Description::default()
                },
            ],
        })
    }
}

#[test]
fn every_term_stands_next_to_its_value() {
    let list = shown(patient(""));
    let lines = list.texts("dl.or-description-list > div.or-description-list__pair");
    assert_eq!(
        lines,
        [
            "NameTestina Patientsson",
            "MRNOR-100482",
            "Phone555 0100",
            "PhoneNone"
        ]
    );
    assert_eq!(list.all("div > dt:first-child + dd:last-child").len(), 4);
    assert!(list.has("dd > .or-badge"));
    let kinds: Vec<_> = list
        .all("dd")
        .iter()
        .map(|value| classes(value).len())
        .collect();
    assert_eq!(kinds, [1, 2, 2, 1]);
    assert_eq!(list.text(".or-description-list__value--mono"), "OR-100482");
    assert_eq!(
        list.text(".or-description-list__value--numeric"),
        "555 0100"
    );
}

#[test]
fn a_list_is_called_what_stands_above_it() {
    let list = shown(patient("Patient"));
    assert_eq!(list.name("dl"), "Patient");
    assert_eq!(list.text("p.or-description-list__caption"), "Patient");
    let list = shown(patient(""));
    assert_eq!(attributes(&list.one("dl")), ["class"]);
    assert!(!list.has("p"));
    assert!(!shown(DescriptionList::default()).has("dl *"));
}

#[test]
fn a_measurement_says_in_words_where_it_lies() {
    for (state, class, icon) in [
        (StatusTone::Neutral, "or-vital-stat--neutral", "minus"),
        (StatusTone::Success, "or-vital-stat--success", "check"),
        (
            StatusTone::Danger,
            "or-vital-stat--danger",
            "triangle-alert",
        ),
    ] {
        let stat = |state_label| {
            shown(VitalStat {
                label: "Heart rate",
                value: html! { "88" },
                unit: "bpm",
                state,
                state_label,
                ..VitalStat::default()
            })
        };
        let said = stat("Within range");
        assert_eq!(classes(&said.one("div")), ["or-vital-stat", class]);
        assert_eq!(said.text(".or-vital-stat__state"), "Within range");
        let icon = format!(".or-vital-stat__state > svg.lucide-{icon}[aria-hidden=true]");
        assert!(said.has(&icon), "{state:?}");
        // Without the words the colour would be the only one to say it, so it is left out as well.
        assert!(!stat("").has(".or-vital-stat__state, svg"));
    }
}

#[test]
fn a_measurement_shows_what_is_known_about_it() {
    let stat = shown(VitalStat {
        label: "Blood pressure",
        icon: Some(Icon::HeartPulse),
        value: html! { "118" span { "/74" } },
        unit: "mmHg",
        captured_at: "Today, 07:12",
        ..VitalStat::default()
    });
    assert_eq!(stat.text(".or-vital-stat__label"), "Blood pressure");
    assert!(stat.has(".or-vital-stat__label > svg.lucide-heart-pulse[aria-hidden=true]"));
    assert_eq!(
        stat.text(".or-vital-stat__reading > .or-vital-stat__value"),
        "118/74"
    );
    assert_eq!(
        stat.text(".or-vital-stat__value + .or-vital-stat__unit"),
        "mmHg"
    );
    assert_eq!(stat.text(".or-vital-stat__captured"), "Today, 07:12");
    let least = shown(VitalStat::default());
    assert!(!least.has("svg, .or-vital-stat__unit, .or-vital-stat__captured"));
}
