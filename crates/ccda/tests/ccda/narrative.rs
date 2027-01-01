use std::time::{Duration, Instant};

use openrunic_ccda::{Document, Gap, Medication, SectionName, read};
use roxmltree::Node;

use crate::support::{
    all, at, attribute, empty, import, look, medication, one, sample, section_called, some,
    statements,
};

const TITLES: [&str; 9] = [
    "Allergies and Intolerances",
    "Medications",
    "Problems",
    "Results",
    "Vital Signs",
    "Immunizations",
    "Encounters",
    "Plan of Treatment",
    "Social History",
];

/// A section's table as somebody reading it sees it.
fn shown(root: Node<'_, '_>, title: &str) -> Vec<String> {
    let table = one(section_called(root, title), "text/table");
    let line = |row: Node<'_, '_>| {
        let cells: Vec<_> = row
            .children()
            .filter(Node::is_element)
            .map(|cell| cell.text().unwrap())
            .collect();
        cells.join(" | ")
    };
    let head = one(table, "thead/tr");
    let rows = all(table, "tbody/tr");
    [head].into_iter().chain(rows).map(line).collect()
}

#[test]
fn shows_everything_a_clinician_needs() {
    look(&sample().write(&[]), |root| {
        let expected: [&[&str]; 9] = [
            &[
                "Substance | Reaction | Criticality | Status | Onset",
                "Penicillin | Anaphylaxis | high | active | 2019-05-04",
                "Shellfish | — | — | active | —",
                "Cow's milk | — | low | completed | —",
            ],
            &[
                "Medication | Instructions | Status | Started | Stopped",
                "Metformin 500 mg oral tablet | One tablet twice daily with food | active | 2025-11-02 | —",
                "Amoxicillin 500 mg | — | completed | 2026-02-01 | 2026-02-11",
            ],
            &[
                "Problem | Status | Onset | Resolved",
                "Type 2 diabetes mellitus without complications | active | 2023-06-01 | —",
                "Sprained ankle | completed | 2024-02-01 | 2024-03-15",
            ],
            &[
                "Panel | Test | Result | Reference range | Date",
                "Comprehensive metabolic panel | Glucose | 6.2 mmol/L | 3.9 - 5.5 mmol/L | 2026-07-01",
                "Comprehensive metabolic panel | Ketones | negative | — | 2026-07-01",
            ],
            &[
                "Panel | Test | Result | Reference range | Date",
                "Vital signs | Systolic blood pressure | 128 mm[Hg] | — | 2026-08-14",
            ],
            &[
                "Vaccine | Date | Status | Lot",
                "Influenza, injectable | 2025-10-12 | completed | LOT-000A",
            ],
            &[
                "Encounter | Facility | Started | Ended",
                "Office visit | Example Family Practice | 2026-08-14 | —",
            ],
            &[
                "Planned activity | Scheduled | Status",
                "Colonoscopy | 2026-11-02 | active",
            ],
            &[
                "Observation | Value | Date",
                "Tobacco smoking status | Never smoked tobacco | 2026-08-14",
            ],
        ];
        for (title, rows) in TITLES.into_iter().zip(expected) {
            assert_eq!(shown(root, title), rows);
        }
    });
}

/// A measurement without a date of its own was taken when its panel was, and the entry says so as well. One
/// without a value has no unit to show either. A panel without measurements is still shown, or nobody would
/// know that it is there.
#[test]
fn shows_a_panel_as_far_as_it_is_filled_in() {
    let mut document = sample();
    let panel = &mut document.results[0];
    panel.observations.remove(1);
    let glucose = &mut panel.observations[0];
    glucose.effective_at = None;
    glucose.value = None;
    let mut bare = panel.clone();
    bare.observations.clear();
    bare.effective_at = at("2026-07-02");
    document.results.push(bare);

    look(&document.write(&[]), |root| {
        assert_eq!(
            shown(root, "Results")[1..],
            [
                "Comprehensive metabolic panel | Glucose | — | 3.9 - 5.5 mmol/L | 2026-07-01",
                "Comprehensive metabolic panel | — | — | — | 2026-07-02",
            ]
        );
        let taken = "component/observation/effectiveTime";
        let taken = one(statements(root, "Results")[0], taken);
        assert_eq!(attribute(taken, "value"), Some("20260701100000+0000"));
    });
}

/// Every row has a name that is in the document once, and every statement that may point at a row points
/// at its own.
#[test]
fn every_entry_points_at_its_row() {
    look(&sample().write(&[]), |root| {
        let mut names = Vec::new();
        for title in TITLES {
            for row in all(section_called(root, title), "text/table/tbody/tr") {
                names.push(attribute(row, "ID").unwrap());
            }
        }
        assert_eq!(
            names,
            [
                "allergy-1",
                "allergy-2",
                "allergy-3",
                "medication-1",
                "medication-2",
                "problem-1",
                "problem-2",
                "result-1",
                "result-2",
                "vital-1",
                "immunisation-1",
                "encounter-1",
                "plan-1",
                "social-1",
            ]
        );

        let mut pointed_at = Vec::new();
        for title in TITLES {
            for statement in statements(root, title) {
                let references = all(statement, "text/reference");
                let within = all(statement, "component/observation/text/reference");
                for reference in references.into_iter().chain(within) {
                    pointed_at.push(attribute(reference, "value").unwrap());
                }
            }
        }
        let expected: Vec<_> = names.iter().map(|name| format!("#{name}")).collect();
        assert_eq!(pointed_at, expected);
    });
}

/// "Nothing is recorded" and "this document does not say" send the next clinician in different
/// directions, and neither is "this person has no allergies".
#[test]
fn a_section_with_nothing_in_it_says_so() {
    let shown = |gaps: &[(SectionName, Gap)]| {
        look(&empty().write(gaps), |root| {
            TITLES.map(|title| {
                let section = section_called(root, title);
                assert_eq!(attribute(section, "nullFlavor"), Some("NI"));
                assert!(all(section, "entry").is_empty());
                one(section, "text/paragraph").text().unwrap().to_owned()
            })
        })
    };
    let mut expected = [
        "No allergies recorded.",
        "No medications recorded.",
        "No problems recorded.",
        "No results recorded.",
        "No vital signs recorded.",
        "No immunizations recorded.",
        "No encounters recorded.",
        "No planned activities recorded.",
        "No social history recorded.",
    ];
    assert_eq!(shown(&[]), expected);

    expected[3] = "Not included in this summary.";
    expected[8] = "Not included in this summary.";
    let left_out = [
        (SectionName::SocialHistory, Gap::Everything),
        (SectionName::Results, Gap::Something),
    ];
    assert_eq!(shown(&left_out), expected);
}

/// Somebody who counts the visits in the table would believe that these are all.
#[test]
fn a_section_with_a_part_of_it_says_that_there_is_more() {
    let xml = sample().write(&[(SectionName::Encounters, Gap::Something)]);
    assert_eq!(read(&xml).unwrap().document, sample());
    look(&xml, |root| {
        for title in TITLES {
            let section = section_called(root, title);
            let said = all(section, "text/paragraph").into_iter();
            let said: Vec<_> = said.map(|paragraph| paragraph.text().unwrap()).collect();
            let expected: &[&str] = match title {
                "Encounters" => &["More is recorded than this summary includes."],
                _ => &[],
            };
            assert_eq!(said, expected, "{title}");
            assert_eq!(attribute(section, "nullFlavor"), None, "{title}");
        }
    });
}

/// What is left out is left out, also when the caller has it.
#[test]
fn a_section_that_is_not_included_gives_nothing_away() {
    let all_but_allergies = [
        SectionName::Medications,
        SectionName::Problems,
        SectionName::Results,
        SectionName::Vitals,
        SectionName::Immunisations,
        SectionName::Encounters,
        SectionName::Plan,
        SectionName::SocialHistory,
    ]
    .map(|section| (section, Gap::Everything));
    let xml = sample().write(&all_but_allergies);
    let expected = Document {
        allergies: sample().allergies,
        ..empty()
    };
    assert_eq!(read(&xml).unwrap().document, expected);
    for word in ["Metformin", "E11.9", "Glucose", "Never smoked"] {
        assert!(!xml.contains(word), "{word}");
    }
    look(&xml, |root| {
        let included = section_called(root, "Allergies and Intolerances");
        assert_eq!(attribute(included, "nullFlavor"), None);
    });
}

/// The instructions of a medicine whose row this is, in a table with this head.
fn instructions(head: &str, row: &str) -> Option<String> {
    let inside = format!(
        r##"<text><table><thead><tr>{head}</tr></thead><tbody>{row}</tbody></table></text><entry><substanceAdministration><text><reference value="#m1"/></text></substanceAdministration></entry>"##
    );
    import("10160-0", &inside).document.medications[0]
        .sig
        .clone()
}

/// The instructions are only in the table, so they are found by what their column is called. The second
/// column of somebody else's table can be anything.
#[test]
fn instructions_are_read_from_the_column_that_has_them() {
    let row = r#"<tr ID="m1"><td>Aspirin</td><td>81 mg</td><td>One daily</td></tr>"#;
    for heading in ["Instructions", "Directions", "SIG", " instructions "] {
        let head = format!("<th>Medication</th><th>Dose</th><th>{heading}</th>");
        assert_eq!(instructions(&head, row), some("One daily"), "{heading}");
    }
    // Where two columns are called that, the first of them has it.
    for second in ["Sig", "Instructions"] {
        let head = format!("<th>Medication</th><th>Instructions</th><th>{second}</th>");
        assert_eq!(instructions(&head, row), some("81 mg"), "{second}");
    }
    let other = "<th>Medication</th><th>Dose</th><th>Comments</th>";
    assert_eq!(instructions(other, row), None);
    // Neither is long enough to say which cell is under which heading.
    assert_eq!(
        instructions("<th>Medication</th><th>Instructions</th>", row),
        None
    );
    assert_eq!(instructions("", row), None);
}

#[test]
fn an_empty_cell_holds_no_instructions() {
    let head = "<th>Medication</th><th>Instructions</th>";
    let cell = |cell: &str| {
        let row = format!(r#"<tr ID="m1"><td>Aspirin</td><td>{cell}</td></tr>"#);
        instructions(head, &row)
    };
    assert_eq!(cell("—"), None);
    assert_eq!(cell(" "), None);
    assert_eq!(cell("One daily"), some("One daily"));
}

/// `Take 1<br/>2 times a day` is not twelve times a day.
#[test]
fn lines_of_instructions_stay_apart() {
    let head = "<th>Medication</th><th>Instructions</th>";
    let cell = |cell: &str| {
        let row = format!(r#"<tr ID="m1"><td>Aspirin</td><td>{cell}</td></tr>"#);
        instructions(head, &row).unwrap()
    };
    assert_eq!(cell("Take 1<br/>2 times a day"), "Take 1\n2 times a day");
    assert_eq!(
        cell("\n  <paragraph>Take 1</paragraph>\n  <paragraph>2 times a day</paragraph>\n"),
        "Take 1\n2 times a day"
    );
    assert_eq!(
        cell("<list><item>One</item><item>Two</item></list>"),
        "One\nTwo"
    );
    // Within a line nothing is taken apart.
    assert_eq!(cell("H<sub>2</sub>O 10<sup>9</sup>"), "H2O 109");
    assert_eq!(
        cell(r#"Take <content styleCode="Bold">one</content> <linkHtml>daily</linkHtml>"#),
        "Take one daily"
    );
}

#[test]
fn a_table_is_found_wherever_the_text_has_it() {
    let sig = |text: &str| {
        let inside = format!(
            r##"<text>{text}</text><entry><substanceAdministration><text><reference value="#m2"/></text></substanceAdministration></entry>"##
        );
        import("10160-0", &inside).document.medications[0]
            .sig
            .clone()
    };
    let head = "<tr><th>Medication</th><th>Instructions</th></tr>";
    let row = r#"<tr ID="m2"><td>Aspirin</td><td>One daily</td></tr>"#;
    let expected = some("One daily");
    assert_eq!(sig(&format!("<table>{head}{row}</table>")), expected);
    let nested = format!("<list><item><table><tbody>{head}{row}</tbody></table></item></list>");
    assert_eq!(sig(&nested), expected);
    // Each table has headings of its own.
    let other = "<table><tr><th>Status</th><th>Medication</th></tr></table>";
    let second = format!("{other}<table><thead>{head}</thead><tbody>{row}</tbody></table>");
    assert_eq!(sig(&second), expected);
    assert_eq!(sig(&format!("<table>{row}</table>{other}")), None);
    assert_eq!(sig(""), None);
}

/// A name is meant to be in a document once. Where it is there twice, a browser goes to the first as well.
#[test]
fn a_reference_leads_to_the_first_row_of_that_name() {
    let head = "<th>Medication</th><th>Instructions</th>";
    let row = |sig: &str| format!(r#"<tr ID="m1"><td>Aspirin</td><td>{sig}</td></tr>"#);
    let twice = [row("One daily"), row("Two daily")].concat();
    assert_eq!(instructions(head, &twice), some("One daily"));

    let again = format!("{}</tbody></table><table><tbody>{twice}", row("One a week"));
    assert_eq!(instructions(head, &again), some("One a week"));
}

/// All of these are ordinary in a document from somewhere else.
#[test]
fn a_reference_that_leads_nowhere_gives_nothing() {
    let sig = |statement: &str| {
        let inside = format!(
            r#"<text><table><thead><tr><th>Instructions</th></tr></thead><tbody><tr ID="m1"><td>One daily</td></tr></tbody></table></text><entry><substanceAdministration>{statement}</substanceAdministration></entry>"#
        );
        import("10160-0", &inside).document.medications[0]
            .sig
            .clone()
    };
    let to = |value: &str| format!(r#"<text><reference value="{value}"/></text>"#);
    assert_eq!(sig(&to("#m1")), some("One daily"));
    assert_eq!(sig(&to("#m2")), None);
    assert_eq!(sig(&to("m1")), None);
    assert_eq!(sig(&to("https://example.invalid/#m1")), None);
    assert_eq!(sig(&to("")), None);
    assert_eq!(sig("<text><reference/></text>"), None);
    assert_eq!(sig("<text>One daily</text>"), None);
    assert_eq!(sig(""), None);
}

/// Entries may share a row. What they get out of one all together stays within what a document can hold.
#[test]
fn a_long_row_is_not_read_out_over_and_over() {
    let long = "x".repeat(1_000_000);
    let entry = r##"<entry><substanceAdministration><text><reference value="#m1"/></text></substanceAdministration></entry>"##;
    let inside = format!(
        r#"<text><table><thead><tr><th>Instructions</th></tr></thead><tbody><tr ID="m1"><td>{long}</td></tr></tbody></table></text>{}"#,
        entry.repeat(20)
    );
    let read = import("10160-0", &inside).document.medications;
    assert_eq!(read.len(), 20);
    let given = read.iter().filter(|medication| medication.sig.is_some());
    assert_eq!(given.count(), 8);
}

/// Somebody else decides how many headings a table has, and how many entries point at it.
#[test]
fn a_long_head_is_not_gone_through_for_every_entry() {
    let head = "<th/>".repeat(40_000);
    let entry = r##"<entry><substanceAdministration><text><reference value="#m1"/></text></substanceAdministration></entry>"##;
    let inside = format!(
        r#"<text><table><tr ID="m1">{head}</tr></table></text>{}"#,
        entry.repeat(10_000)
    );
    let started = Instant::now();
    let read = import("10160-0", &inside).document.medications;
    assert!(read.iter().all(|medication| medication.sig.is_none()));
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// Instructions come back exactly as somebody wrote them.
#[test]
fn instructions_survive_the_journey() {
    for sig in [
        "Take <1> tablet & rest",
        "One daily\nWith food",
        "½ tablet, twice — no more",
        "\"As needed\"",
    ] {
        let document = Document {
            medications: vec![Medication {
                sig: some(sig),
                ..medication("Aspirin")
            }],
            ..Document::default()
        };
        assert_eq!(read(&document.write(&[])).unwrap().document, document);
    }
}
