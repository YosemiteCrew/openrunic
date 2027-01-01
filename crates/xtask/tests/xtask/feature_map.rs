//! That the feature map shows every feature of both pages, with how far it is and whom it is for.
//!
//! A map is believed. A feature that is missing from it is thought not to exist, and one with the wrong mark is promised
//! to somebody.

use crate::roadmap::{repository, write};
use crate::support::{Ran, Repository, xtask};
use std::fs;

const MAP: &str = "docs/feature-map.md";

/// The part of the page below a heading, up to the next one of the same kind.
fn below(page: &str, heading: &str) -> String {
    let (_, rest) = page.split_once(&format!("\n{heading}\n\n")).unwrap();
    let level = heading.split(' ').next().unwrap();
    let end = rest.find(&format!("\n{level} "));
    rest[..end.unwrap_or(rest.len())].trim_end().to_owned()
}

fn drawn(made: &Repository) -> String {
    let ran = xtask(made.path(), &["roadmap"], &[]);
    assert_eq!(ran.code, Some(0), "{}", ran.err);
    fs::read_to_string(made.path().join(MAP)).unwrap()
}

/// The picture without the lines that are the same in each.
fn picture(section: &str) -> Vec<&str> {
    let (_, picture) = section.split_once("```mermaid\n").unwrap();
    let (picture, _) = picture.split_once("\n```").unwrap();
    let is_its_own = |line: &&str| !line.starts_with("%%{") && !line.starts_with("  classDef ");
    picture.lines().filter(is_its_own).collect()
}

#[test]
fn a_feature_stands_in_the_table_of_its_area_with_every_pillar_it_is_for() {
    let page = drawn(&repository());
    let areas: Vec<_> = page
        .lines()
        .filter_map(|line| line.strip_prefix("### "))
        .collect();
    assert_eq!(areas, ["Clinical core", "Prescribing", "Studies at sites"]);
    assert_eq!(
        below(&page, "### Clinical core"),
        "\
| Feature              | State           | Hospitals | Patients | Developers | Pharma | Described in                                        |
| -------------------- | --------------- | --------- | -------- | ---------- | ------ | --------------------------------------------------- |
| Patient registration | ● Available now | ✓         |          |            |        | [capability map](emr-capabilities.md#clinical-core) |
| Immunisations        | ● Available now | ✓         | ✓        |            |        | [capability map](emr-capabilities.md#clinical-core) |
| Pictures             | ◐ Next          | ✓         |          |            |        | [capability map](emr-capabilities.md#clinical-core) |
| Allergies            | ● Available now | ✓         | ✓        | ✓          |        | [capability map](emr-capabilities.md#clinical-core) |
| Goals in the `chart` | ◇ Planned       | ✓         | ✓        |            |        | [#7](https://example.org/7)                         |
| Guided \"workflows\"   | ◇ Planned       | ✓         | ✓        | ✓          |        | [#8](https://example.org/8)                         |"
    );
    assert_eq!(
        below(&page, "### Prescribing"),
        "\
| Feature          | State           | Hospitals | Patients | Developers | Pharma | Described in                                      |
| ---------------- | --------------- | --------- | -------- | ---------- | ------ | ------------------------------------------------- |
| Refills: library | ● Available now | ✓         |          |            |        | [capability map](emr-capabilities.md#prescribing) |
| EPCS             | ○ Later         | ✓         |          |            |        | [capability map](emr-capabilities.md#prescribing) |
| A second viewer  | ◐ Next          |           |          | ✓          |        | [capability map](emr-capabilities.md#prescribing) |"
    );
    assert_eq!(
        below(&page, "### Studies at sites"),
        "\
| Feature          | State     | Hospitals | Patients | Developers | Pharma | Described in                                                               |
| ---------------- | --------- | --------- | -------- | ---------- | ------ | -------------------------------------------------------------------------- |
| Consent          | ◇ Planned |           | ✓        |            | ✓      | [#9](https://example.org/9), [2 parts](planned-features.md#consent)        |
| Drugs, \"batches\" | ◇ Planned |           |          |            | ✓      | [#10](https://example.org/10), [1 part](planned-features.md#drugs-batches) |"
    );
}

#[test]
fn the_picture_of_a_pillar_has_its_features_by_area_and_by_how_far_they_are() {
    let page = drawn(&repository());
    let of = |heading| below(&page, heading);
    assert_eq!(
        picture(&of("## Hospitals")),
        [
            "flowchart LR",
            "  pillar([\"Hospitals\"]):::pillar",
            "  pillar --- a0[\"Clinical core\"]:::area",
            "  a0 --- a0now[\"● Patient registration<br/>● Immunisations\"]:::now",
            "  a0 --- a0next[\"◐ Pictures\"]:::next",
            "  a0 -.- a0planned[\"◇ Goals in the chart<br/>◇ Guided #quot;workflows#quot;\"]:::planned",
            "  pillar --- a1[\"Prescribing\"]:::area",
            "  a1 --- a1now[\"● Refills: library\"]:::now",
            "  a1 --- a1later[\"○ EPCS\"]:::later",
        ]
    );
    assert_eq!(
        picture(&of("## Developers")),
        [
            "flowchart LR",
            "  pillar([\"Developers\"]):::pillar",
            "  pillar --- a0[\"Clinical core\"]:::area",
            "  a0 -.- a0planned[\"◇ Guided #quot;workflows#quot;\"]:::planned",
            "  pillar --- a1[\"Prescribing\"]:::area",
            "  a1 --- a1next[\"◐ A second viewer\"]:::next",
        ]
    );
    assert_eq!(
        picture(&of("## Pharma")),
        [
            "flowchart LR",
            "  pillar([\"Pharma\"]):::pillar",
            "  pillar --- a0[\"Studies at sites\"]:::area",
            "  a0 -.- a0planned[\"◇ Consent (+2)<br/>◇ Drugs, #quot;batches#quot; (+1)\"]:::planned",
        ]
    );
    // What is for all of them would otherwise be drawn three times.
    assert_eq!(
        picture(&of("## What today's pillars stand on")),
        [
            "flowchart LR",
            "  pillar([\"All of them\"]):::pillar",
            "  pillar --- a0[\"Clinical core\"]:::area",
            "  a0 --- a0now[\"● Allergies\"]:::now",
        ]
    );
    assert!(!picture(&of("## Patients")).concat().contains("Allergies"));
}

#[test]
fn the_figures_count_a_feature_in_each_pillar_it_is_for() {
    let page = drawn(&repository());
    let (_, page) = page.split_once("moves there.\n\n").unwrap();
    let (legend, _) = page.split_once("\n\n").unwrap();
    let last_cells: Vec<_> = legend
        .lines()
        .map(|row| {
            let cells: Vec<_> = row.split('|').map(str::trim).collect();
            (cells[1], cells[3])
        })
        .collect();
    assert_eq!(
        last_cells[2..],
        [
            ("● Available now", "4"),
            ("◐ Next", "2"),
            ("○ Later", "1"),
            ("◇ Planned", "4"),
        ]
    );
    let glance = below(page, "## At a glance");
    assert_eq!(
        picture(&glance),
        [
            "mindmap",
            "  root((openrunic))",
            "    Hospitals",
            "      Clinical core, 3 of 6",
            "      Prescribing, 1 of 2",
            "    Patients",
            "      Clinical core, 2 of 4",
            "      Studies at sites, 0 of 1",
            "    Developers",
            "      Clinical core, 1 of 2",
            "      Prescribing, 0 of 1",
            "    Pharma",
            "      Studies at sites, 0 of 2",
        ]
    );
    let figures = |pillar: &str| {
        let row = glance
            .lines()
            .find(|line| line.starts_with(&format!("| {pillar} ")));
        let cells: Vec<_> = row.unwrap().split('|').map(str::trim).collect();
        cells[3..7].join(" ")
    };
    assert_eq!(figures("Pillar"), "Available now Next Later Planned");
    assert_eq!(figures("Hospitals"), "4 1 1 2");
    assert_eq!(figures("Patients"), "2 0 0 3");
    assert_eq!(figures("Developers"), "1 1 0 1");
    assert_eq!(figures("Pharma"), "0 0 0 2");
    assert!(page.contains("\n\nWhat is planned has 3 parts besides, "));
}

/// Everything here would leave a feature off the map, or show it as something that it is not.
#[test]
fn a_row_that_the_map_cannot_show_is_refused() {
    let done = "docs/emr-capabilities.md";
    let planned = "docs/planned-features.md";
    let every = "Write All, or some of Hospitals, Patients, Developers, Pharma";
    for (file, row, instead, why) in [
        (
            done,
            "| Patient registration | **Done** | Hospitals |",
            "| Patient registration | **Done** | Hospitals, Clinics |",
            format!("“Patient registration” is for “Hospitals, Clinics”. {every}"),
        ),
        (
            done,
            "| EPCS | **Not startable** | Hospitals |",
            "| EPCS | **Not startable** | |",
            format!("“EPCS” is for “”. {every}"),
        ),
        (
            planned,
            "| Consent | **Planned** | Patients, Pharma |",
            "| Consent | **Planned** | Patients, All |",
            format!("“Consent” is for “Patients, All”. {every}"),
        ),
        (
            planned,
            "| Consent | **Planned** |",
            "| Consent | **Done** |",
            format!("“Consent” is “Done” and not planned. Move it to {done}"),
        ),
        (
            planned,
            "| [#9](https://example.org/9) |",
            "| Later |",
            "nothing describes “Consent”".to_owned(),
        ),
        // The feature was given another name, and the list of its parts was forgotten.
        (
            planned,
            "\n### Consent\n",
            "\n### Agreement\n",
            "“[#11](https://example.org/11) Consent of a child” stands under no feature. Its heading has to be the name of \
             one"
                .to_owned(),
        ),
    ] {
        let made = repository();
        let before = fs::read_to_string(made.path().join(file)).unwrap();
        assert!(before.contains(row), "{row}");
        write(&made, file, &before.replace(row, instead));
        let expected = Ran {
            code: Some(2),
            out: String::new(),
            err: format!("roadmap could not run: {file}: {why}\n"),
        };
        assert_eq!(xtask(made.path(), &["roadmap"], &[]), expected);
        // Half of it would be worse than nothing.
        assert!(!made.path().join("docs/roadmap.md").exists());
        assert!(!made.path().join(MAP).exists());
    }
}

/// The roadmap does not say what is planned, so it stays current when a plan changes.
#[test]
fn a_map_without_the_newest_plan_is_out_of_date() {
    let made = repository();
    let before = drawn(&made);
    let planned = made.path().join("docs/planned-features.md");
    let rows = fs::read_to_string(&planned).unwrap();
    fs::write(
        &planned,
        rows.replace("| Guided \"workflows\" |", "| Guided on paper |"),
    )
    .unwrap();
    let ran = xtask(made.path(), &["roadmap", "--check"], &[]);
    let stale = Ran {
        code: Some(1),
        out: "docs/roadmap.md is current.\n".into(),
        err: "docs/feature-map.md is out of date. Run `cargo xtask roadmap` and commit it.\n"
            .into(),
    };
    assert_eq!(ran, stale);
    assert_eq!(fs::read_to_string(made.path().join(MAP)).unwrap(), before);
    assert!(drawn(&made).contains("| Guided on paper "));
}
