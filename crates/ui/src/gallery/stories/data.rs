//! [`Badge`], [`DescriptionList`], [`Table`], [`Tag`] and [`VitalStat`].

use super::{Component, Ground, Story};
use maud::{Html, html};
use openrunic_ui::{
    Align, Badge, BadgeTone, Card, CardTone, Checkbox, Column, Control, Description,
    DescriptionList, Icon, Press, StatusTone, Table, Tag, VitalStat,
};

pub fn components() -> Vec<Component> {
    vec![badge(), description_list(), table(), tag(), vital_stat()]
}

const IN_RANGE: Badge = labelled("In range", BadgeTone::Success);
const ABOVE_RANGE: Badge = labelled("Above range", BadgeTone::Danger);
const AWAITING: Badge = labelled("Awaiting lab", BadgeTone::Neutral);

const fn labelled(label: &str, tone: BadgeTone) -> Badge<'_> {
    Badge {
        label,
        tone,
        icon: None,
        text_only: false,
    }
}

fn code(label: &str) -> Tag<'_> {
    Tag {
        label,
        mono: true,
        ..Tag::default()
    }
}

fn badge() -> Component {
    let new_source = labelled("New source", BadgeTone::Accent);
    let self_hosted = labelled("Self-hosted", BadgeTone::Ink);
    let readings = html! {
        div class="gallery-stack gallery-gap-3 gallery-stack--start" {
            p class="or-body" { "Blood glucose, 12 Aug 2026" }
            div class="gallery-row" { span class="or-mono" { "7.4 mmol/L" } (ABOVE_RANGE) }
            div class="gallery-row" { span class="or-mono" { "5.4 %" } (IN_RANGE) }
        }
    };
    Component {
        group: "Data",
        name: "Badge",
        about: "How something is going, in a word.",
        stories: vec![
            Story::new("Default", "", html! { (IN_RANGE) }),
            Story::new(
                "Tones",
                "Olive is as it should be, hazelnut is good to know, red is not as it should be. The \
                 other two say nothing about health.",
                html! {
                    div class="gallery-row" {
                        (IN_RANGE) (AWAITING) (ABOVE_RANGE) (new_source) (self_hosted)
                    }
                },
            ),
            Story::new(
                "Never colour alone",
                "In black and white it still says the same, because the word says it.",
                readings,
            ),
            Story::new(
                "Text only",
                "Without an icon, and never without the word.",
                html! { (Badge { text_only: true, ..AWAITING }) },
            ),
            Story::new(
                "Custom icon",
                "Where another icon says more than the one of the tone.",
                html! {
                    (Badge {
                        label: "Sample received",
                        icon: Some(Icon::FlaskConical),
                        ..Badge::default()
                    })
                },
            ),
            Story {
                ground: Ground::Espresso,
                ..Story::new(
                    "On espresso",
                    "The ink tone is made for a dark band.",
                    html! {
                        div class="gallery-row gallery-paper gallery-paper--inverse" {
                            (self_hosted) (new_source)
                        }
                    },
                )
            },
        ],
    }
}

fn description_list() -> Component {
    let text = |term, value: &str| Description {
        term,
        value: html! { (value) },
        ..Description::default()
    };
    let id = |term, value: &str| Description {
        mono: true,
        ..text(term, value)
    };
    let patient = [
        text("Name", "Testina Patientsson"),
        id("Medical record number", "OR-100482"),
        text("Date of birth", "04 Mar 1988"),
        text("Care team", "Dr. Amara Okafor, Ridgeview Clinic"),
    ];
    let document = [
        text("Source", "Ridgeview Clinic"),
        text("Received", "12 Aug 2026"),
        id(
            "Resource id",
            "DocumentReference/9c1f4a02-7b3e-4d51-a0c8-2f6b19d4e7aa",
        ),
        id("Observation", "Observation/8867-4"),
        Description {
            numeric: true,
            ..text("Result", "7.4 mmol/L")
        },
    ];
    let consent = [
        text("Granted to", "Dr. Amara Okafor"),
        Description {
            term: "Scope",
            value: html! { (code("Observation.read")) },
            ..Description::default()
        },
        Description {
            term: "Status",
            value: html! { (labelled("Active grant", BadgeTone::Success)) },
            ..Description::default()
        },
        text("Granted", "12 Aug 2026"),
        id("Reference", "Consent/4f28a1c6"),
    ];
    let metadata = DescriptionList {
        items: &document,
        caption: "Document metadata",
    };
    let in_card = Card {
        overline: "Patient",
        title: "Testina Patientsson",
        class: "gallery-width-640",
        body: html! { (DescriptionList { items: patient.get(1..).unwrap_or_default(), caption: "" }) },
        ..Card::default()
    };
    let long = [id("Long identifier", &"x".repeat(500))];
    Component {
        group: "Data",
        name: "DescriptionList",
        about: "What is known about one thing.",
        stories: vec![
            Story::new(
                "Default",
                "",
                html! { (DescriptionList { items: &patient, caption: "" }) },
            ),
            Story::new(
                "With caption",
                "The caption is also what a screen reader calls the list.",
                html! { (DescriptionList { items: &patient, caption: "Patient header" }) },
            ),
            Story::new(
                "Mono values",
                "Codes, in which every character counts, and measurements. A long code wraps in its column.",
                html! { (metadata) },
            ),
            Story::new(
                "With nodes",
                "A value can be a badge or a tag.",
                html! { (DescriptionList { items: &consent, caption: "Consent grant" }) },
            ),
            Story::new(
                "In card",
                "It has no paper of its own.",
                html! { (in_card) },
            ),
            Story::responsive(
                "The value stands below its term, and from 768 pixels beside it.",
                html! { div class="gallery-page" { (metadata) } },
            ),
            Story::new(
                "No overflow on long unbroken value",
                "A value without a single space stays inside.",
                html! {
                    div class="gallery-narrow" data-testid="overflow-wrapper" { (DescriptionList { items: &long, caption: "" }) }
                },
            ),
        ],
    }
}

struct Observation {
    test: &'static str,
    value: &'static str,
    range: Badge<'static>,
    taken: &'static str,
    code: &'static str,
}

struct Pressure {
    taken: &'static str,
    systolic: u32,
    diastolic: u32,
}

struct Grant {
    id: &'static str,
    person: &'static str,
    source: &'static str,
    scope: &'static str,
    status: Badge<'static>,
}

fn text(words: &str) -> Html {
    html! { (words) }
}

fn table() -> Component {
    let observation = |test, value, range, taken, code| Observation {
        test,
        value,
        range,
        taken,
        code,
    };
    let results = [
        observation(
            "Blood glucose",
            "7.4 mmol/L",
            ABOVE_RANGE,
            "12 Aug 2026",
            "8867-4",
        ),
        observation("HbA1c", "5.4 %", IN_RANGE, "12 Aug 2026", "4548-4"),
        observation(
            "Total cholesterol",
            "4.9 mmol/L",
            IN_RANGE,
            "12 Aug 2026",
            "2093-3",
        ),
        observation(
            "Urine albumin",
            "18 mg/L",
            AWAITING,
            "13 Aug 2026",
            "14957-5",
        ),
    ];
    let columns: &[Column<'_, Observation>] = &[
        Column {
            header: "Test",
            cell: &|row| text(row.test),
            ..Column::default()
        },
        Column {
            header: "Result",
            cell: &|row| text(row.value),
            numeric: true,
            ..Column::default()
        },
        Column {
            header: "Range",
            cell: &|row| html! { (row.range) },
            ..Column::default()
        },
        Column {
            header: "Taken",
            cell: &|row| text(row.taken),
            ..Column::default()
        },
        Column {
            header: "Code",
            cell: &|row| html! { "Observation/" (row.code) },
            mono: true,
            ..Column::default()
        },
    ];
    let lab_results = |rows, caption| {
        html! {
            (Table {
                rows,
                columns,
                caption,
                row_id: &|row| format!("obs-{}", row.code),
                ..Table::default()
            })
        }
    };
    let caption = "Lab results for Testina Patientsson, MRN OR-100482";

    let pressure = |taken, systolic, diastolic| Pressure {
        taken,
        systolic,
        diastolic,
    };
    let numeric = html! {
        (Table {
            rows: &[
                pressure("12 Aug 2026", 118, 74),
                pressure("11 Aug 2026", 121, 78),
                pressure("10 Aug 2026", 116, 72),
                pressure("09 Aug 2026", 124, 81),
            ],
            caption: "Blood pressure, last four readings",
            columns: &[
                Column { header: "Taken", cell: &|row| text(row.taken), ..Column::default() },
                Column {
                    header: "Systolic",
                    cell: &|row| html! { (row.systolic) },
                    numeric: true,
                    ..Column::default()
                },
                Column {
                    header: "Diastolic",
                    cell: &|row| html! { (row.diastolic) },
                    numeric: true,
                    ..Column::default()
                },
                Column { header: "Code", cell: &|_| text("85354-9"), mono: true, ..Column::default() },
            ],
            ..Table::default()
        })
    };
    let grants = [
        Grant {
            id: "okafor",
            person: "Dr. Okafor",
            source: "Ridgeview Clinic",
            scope: "Observation.read",
            status: labelled("Active grant", BadgeTone::Success),
        },
        Grant {
            id: "ellison",
            person: "Dr. Ellison",
            source: "Northgate Cardiology",
            scope: "DocumentReference.read",
            status: labelled("Invited", BadgeTone::Neutral),
        },
    ];
    let person = Column {
        header: "Person",
        cell: &|row: &Grant| text(row.person),
        ..Column::default()
    };
    let status = Column {
        header: "Status",
        cell: &|row: &Grant| html! { (row.status) },
        ..Column::default()
    };
    let with_nodes = html! {
        (Table {
            rows: &grants,
            caption: "Care team access for Testina Patientsson",
            columns: &[
                person,
                Column { header: "Source", cell: &|row| text(row.source), ..Column::default() },
                Column { header: "Scope", cell: &|row| html! { (code(row.scope)) }, ..Column::default() },
                status,
            ],
            row_id: &|row| row.id.to_owned(),
            ..Table::default()
        })
    };
    let with_choices = html! {
        (Table {
            rows: &grants,
            caption: "Whose access ends today",
            columns: &[
                Column {
                    header: "Ends",
                    cell: &|row| html! {
                        (Checkbox {
                            label: &format!("End the access of {}", row.person),
                            label_hidden: true,
                            name: "ends",
                            value: row.id,
                            checked: row.id == "ellison",
                            ..Checkbox::default()
                        })
                    },
                    ..Column::default()
                },
                Column { header: "Person", cell: &|row| text(row.person), ..Column::default() },
                Column {
                    header: "Status",
                    align: Some(Align::Center),
                    cell: &|row| html! { (row.status) },
                    ..Column::default()
                },
            ],
            row_id: &|row| format!("access-{}", row.id),
            ..Table::default()
        })
    };
    Component {
        group: "Data",
        name: "Table",
        about: "Many records, one below the other.",
        stories: vec![
            Story::new("Default", "", lab_results(&results, caption)),
            Story::new(
                "Without caption",
                "The caption is what a screen reader calls the table, so this one has no name.",
                lab_results(&results, ""),
            ),
            Story::new(
                "Numeric and mono",
                "Measurements stand on the right, digit below digit, and codes in the mono face.",
                numeric,
            ),
            Story::new(
                "With node cells",
                "A cell can be a badge or a tag.",
                with_nodes,
            ),
            Story::new(
                "With choices",
                "The label of a box is hidden where row and column say it to everybody who sees them.",
                with_choices,
            ),
            Story::new(
                "No rows",
                "The headings still say what will stand here.",
                lab_results(&[], "No results in the last 12 months"),
            ),
            Story::responsive(
                "It scrolls sideways inside its frame, and the first column stays.",
                html! { div class="gallery-page--narrow" { (lab_results(&results, caption)) } },
            ),
        ],
    }
}

fn tag() -> Component {
    fn removable(label: &str, mono: bool) -> Html {
        html! {
            (Tag {
                label,
                mono,
                remove: Some(Control {
                    label: &format!("Remove {label}"),
                    press: Press::Open("#records"),
                }),
                ..Tag::default()
            })
        }
    }
    let plain = |label| Tag {
        label,
        ..Tag::default()
    };
    let filters = html! {
        div class="gallery-row gallery-gap-2" {
            (removable("Cardiology", false))
            (removable("Ridgeview Clinic", false))
            (removable("Last 12 months", false))
            (removable("Observation/8867-4", true))
        }
    };
    let metadata = html! {
        div class="gallery-row gallery-gap-2" {
            (plain("Lab result")) (plain("Dr. Okafor")) (plain("12 Aug 2026"))
            (code("Observation/8867-4")) (code("MRN OR-100482"))
        }
    };
    let phone = html! {
        div class="gallery-stack gallery-page--narrow" {
            p class="or-overline gallery-quiet" { "Filters" }
            div class="gallery-row gallery-gap-2" {
                (removable("Cardiology", false))
                (removable("Ridgeview Clinic", false))
                (removable("Last 12 months", false))
            }
            p class="or-overline gallery-quiet" { "Metadata" }
            div class="gallery-row gallery-gap-2" {
                (plain("Lab result")) (code("Observation/8867-4"))
            }
        }
    };
    Component {
        group: "Data",
        name: "Tag",
        about: "What something is, and a filter that is set.",
        stories: vec![
            Story::new("Default", "", html! { (plain("Cardiology")) }),
            Story::new(
                "Mono",
                "A code, in which every character counts.",
                html! { (code("Observation/8867-4")) },
            ),
            Story::new(
                "Removable",
                "The cross is a link to the same page without this filter, and its name says which.",
                removable("Cardiology", false),
            ),
            Story::new("Filter row", "", filters),
            Story::new(
                "Metadata row",
                "A tag never has a colour. What has one is a badge.",
                metadata,
            ),
            Story::responsive(
                "What can be taken away grows to 44 pixels, so that a thumb meets the right cross.",
                phone,
            ),
        ],
    }
}

fn vital_stat() -> Component {
    let heart_rate = || VitalStat {
        label: "Resting heart rate",
        icon: Some(Icon::HeartPulse),
        value: text("58"),
        unit: "bpm",
        state: StatusTone::Success,
        state_label: "In range",
        captured_at: "Today, 07:12",
    };
    let glucose = || VitalStat {
        label: "Blood glucose",
        icon: Some(Icon::Droplet),
        value: text("7.4"),
        unit: "mmol/L",
        state: StatusTone::Danger,
        state_label: "Above range",
        captured_at: "Today, 08:40",
    };
    let pressure = || VitalStat {
        label: "Blood pressure",
        icon: Some(Icon::Activity),
        value: text("118 / 74"),
        unit: "mmHg",
        captured_at: "Today, 07:14",
        ..heart_rate()
    };
    let vitamin_d = VitalStat {
        label: "Vitamin D",
        icon: Some(Icon::Sun),
        value: text("62"),
        unit: "nmol/L",
        state: StatusTone::Neutral,
        state_label: "Awaiting lab review",
        captured_at: "12 Aug 2026",
    };
    let on_white = |stat: VitalStat<'_>| {
        html! { (Card { tone: CardTone::White, body: html! { (stat) }, ..Card::default() }) }
    };
    Component {
        group: "Data",
        name: "VitalStat",
        about: "One number that matters.",
        stories: vec![
            Story::new("Default", "", html! { (heart_rate()) }),
            Story::new(
                "States",
                "Each with its own words. The colour only repeats them.",
                html! {
                    div class="gallery-columns-200 gallery-gap-5" { (heart_rate()) (glucose()) (vitamin_d) }
                },
            ),
            Story::new(
                "No state",
                "Without words there is no state, because a colour alone would say nothing.",
                html! {
                    (VitalStat {
                        state: StatusTone::Neutral,
                        state_label: "",
                        captured_at: "",
                        ..heart_rate()
                    })
                },
            ),
            Story::new("Composite value", "", html! { (pressure()) }),
            Story::new(
                "In cards",
                "",
                html! {
                    div class="gallery-columns-200 gallery-gap-5" { (on_white(heart_rate())) (on_white(glucose())) }
                },
            ),
            Story::responsive(
                "The number stays as large, and one card stands below the other.",
                html! {
                    div class="gallery-stack gallery-page--narrow" {
                        (on_white(pressure())) (on_white(glucose()))
                    }
                },
            ),
        ],
    }
}
