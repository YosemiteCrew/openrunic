//! That the roadmap says what the repository holds, and nothing when it cannot be read.
//!
//! A row that is dropped without a word makes a shorter page that is wrong, and the only sign of it is
//! a number that nobody recognises as low.

use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::Failure;
use openrunic_xtask::roadmap::{Capability, Stage, capabilities, crate_name, facts, resources};
use std::fs;

#[test]
fn a_capability_is_a_row_with_a_bold_state() {
    let map = "\
| Before any heading | **Done** |
## Clinical core

| Capability | State | For | Note |
| ---------- | ----- | --- | ---- |
| Patient registration | **Done** | Hospitals, Patients | Plus identifiers |
| **Referral management** | **Done** | Hospitals | A row that was added lately |
| Formulary check | **Seam only** |  | |
| this is not a capability row |
| neither is this | Done | |
| nor this | **** | |
Some words | **Done** | in a sentence
### Still the same section
| Lab orders | **Done (library)** | All | One | column more |
##Not a heading
##
## Prescribing \t
| Refills | ** Missing** |
";
    let row = |section: &str, name: &str, state: &str, pillars: &str, note: &str| Capability {
        section: section.into(),
        name: name.into(),
        state: state.into(),
        pillars: pillars.into(),
        note: note.into(),
        parts: 0,
    };
    assert_eq!(
        capabilities(map),
        [
            row("", "Before any heading", "Done", "", ""),
            row(
                "Clinical core",
                "Patient registration",
                "Done",
                "Hospitals, Patients",
                "Plus identifiers"
            ),
            row(
                "Clinical core",
                "Referral management",
                "Done",
                "Hospitals",
                "A row that was added lately"
            ),
            row("Clinical core", "Formulary check", "Seam only", "", ""),
            row(
                "Clinical core",
                "Lab orders",
                "Done (library)",
                "All",
                "One"
            ),
            row("Prescribing", "Refills", " Missing", "", ""),
        ]
    );
}

#[test]
fn every_state_is_in_exactly_one_of_the_three_lists() {
    for (state, stage) in [
        ("Done", Stage::Now),
        ("Done (library)", Stage::Now),
        ("Done (codec)", Stage::Now),
        ("Seam only", Stage::Next),
        ("Missing", Stage::Later),
        ("Not startable", Stage::Later),
        // Until somebody says what a new state means, the page promises nothing.
        ("Something new", Stage::Later),
    ] {
        let map = format!("| Capability | **{state}** |");
        assert_eq!(capabilities(&map)[0].stage(), stage, "{state}");
    }
}

const SERVED: &str = "\
//! `Served::of` is what makes one.
pub const RESOURCES: &[Served] = &[
    Served::of::<tables::clinical::AllergyIntolerance>(),
    Served::of::<User>(),
    Served::of::<questionnaire::Row>(),
];
";

const KINDS: &str = "\
impl Resource for User {
    const KIND: &str = \"Practitioner\";
    const NAME: &'static str = \"Other\";
}
impl Resource for Row {
    // It is served once it is published.
    //
    // A draft is not.
    const KIND: &str = \"Questionnaire\";
}
impl Resource for AllergyIntolerance {
    const KIND: &str = \"AllergyIntolerance\";
}
impl Resource for Nobody {
    const KIND: &str = \"Basic\";
}
";

/// The name of a table is not the name of what is served: this one is about users, and people have to ask
/// for `Practitioner`.
#[test]
fn the_resources_are_those_on_the_list_by_the_names_that_fhir_has() {
    let expected = ["AllergyIntolerance", "Practitioner", "Questionnaire"];
    assert_eq!(
        resources(SERVED, KINDS),
        Ok(expected.map(str::to_owned).to_vec())
    );
}

#[test]
fn a_list_of_resources_that_cannot_be_read_is_not_a_short_one() {
    let unknown = SERVED.replace("<User>", "<tables::practice::Mystery>");
    let gone = SERVED.replace("Served::of::", "of::");
    for (list, why) in [
        (unknown, "nothing says what FHIR calls Mystery"),
        (gone, "it names nothing that is served"),
    ] {
        let why = format!("crates/api-fhir/src/resources.rs: {why}");
        assert_eq!(resources(&list, KINDS), Err(Failure::CouldNotRun(why)));
    }
}

#[test]
fn a_crate_is_named_by_its_package_table() {
    let manifest = "name = \"no\"\n[lib]\nname = \"other\"\n\n[package]\nversion = \"1\"\n\
                    name = \"openrunic-pricing\" # and not \"no\"\n\n[[bin]]\nname = \"no\"\n";
    assert_eq!(crate_name(manifest).as_deref(), Some("openrunic-pricing"));
    for nameless in [
        "",
        "[lib]\nname = \"other\"\n",
        "[package]\n[lib]\nname = \"other\"\n",
    ] {
        assert_eq!(crate_name(nameless), None, "{nameless}");
    }
}

const LANGUAGES: &str = "crates/i18n/languages";

/// A small repository with everything in it that the two pages are counted from.
pub fn repository() -> Repository {
    let map = "\
# What it can do

## Clinical core

| Capability | State | For | Note |
| --- | --- | --- | --- |
| Patient registration | **Done** | Hospitals | |
| **Immunisations** | **Done** | Hospitals, Patients | |
| Pictures | **Seam only** | Hospitals | A viewer |

## Prescribing

| Capability | State | For | Note |
| --- | --- | --- | --- |
| Refills | **Done (library)** | Hospitals | |
| EPCS | **Not startable** | Hospitals | _Needs certification_ |
| A second viewer | **Seam only** | Developers | |

## Clinical core

| Allergies | **Done** | All | |
";
    let planned = "\
# What is planned

## Clinical core

| Feature | State | For | Described in |
| --- | --- | --- | --- |
| Goals in the `chart` | **Planned** | Hospitals,Patients | [#7](https://example.org/7) |
| Guided \"workflows\" | **Planned** | Hospitals, Patients, Developers | [#8](https://example.org/8) |

## Studies at sites

| Feature | State | For | Described in |
| --- | --- | --- | --- |
| Consent | **Planned** | Patients, Pharma | [#9](https://example.org/9) |
| Drugs, \"batches\" | **Planned** | Pharma | [#10](https://example.org/10) |

### Consent

- [#11](https://example.org/11) Consent of a child
  - [#12](https://example.org/12) Consent of both parents

### Drugs, \"batches\"

- [#13](https://example.org/13) Recalls
";
    let messages = |count: usize| {
        let lines = (0..count).map(|place| format!("key.{place} = It is: {place}\n"));
        format!(
            "# Whoever translates this\n\n{}  \n",
            lines.collect::<String>()
        )
    };
    let made = Repository::new();
    for (file, contents) in [
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.package]\nversion = \"1.2.3\"\n",
        ),
        ("docs/emr-capabilities.md", map),
        ("docs/planned-features.md", planned),
        ("crates/api-fhir/src/resources.rs", SERVED),
        ("crates/api-fhir/src/resources/kinds.rs", KINDS),
        (
            "crates/api-fhir/Cargo.toml",
            "[package]\nname = \"openrunic-api-fhir\"\n",
        ),
        ("crates/README.md", ""),
        (
            "crates/x12/Cargo.toml",
            "[package]\nname = \"openrunic-x12\"\n",
        ),
        (&format!("{LANGUAGES}/README.md"), ""),
        (&format!("{LANGUAGES}/en/formats.properties"), &messages(9)),
        (
            &format!("{LANGUAGES}/en/currencies.properties"),
            &messages(9),
        ),
        (&format!("{LANGUAGES}/en/notes.md"), &messages(9)),
        (&format!("{LANGUAGES}/en/notes.properties"), ""),
        (&format!("{LANGUAGES}/de/notes.properties"), "# later\n"),
        (
            &format!("{LANGUAGES}/en/chart-notes.properties"),
            &messages(1),
        ),
        (
            &format!("{LANGUAGES}/de/chart-notes.properties"),
            &messages(2),
        ),
        (
            &format!("{LANGUAGES}/es/chart-notes.properties"),
            &messages(3),
        ),
        (&format!("{LANGUAGES}/en/chart.properties"), &messages(8)),
        (&format!("{LANGUAGES}/es/chart.properties"), &messages(1)),
        (&format!("{LANGUAGES}/de/chart.properties"), &messages(8)),
        (
            &format!("{LANGUAGES}/en/orders.properties"),
            &messages(1000),
        ),
        (&format!("{LANGUAGES}/de/orders.properties"), &messages(500)),
    ] {
        write(&made, file, contents);
    }
    made
}

/// Git does not have to know a file for it to be on the page.
pub fn write(made: &Repository, file: &str, contents: &str) {
    let file = made.path().join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, contents).unwrap();
}

const PAGE: &str = "\
<!-- Generated by crates/xtask/src/roadmap.rs. Do not edit by hand. -->
<!-- Regenerate with `cargo xtask roadmap`; CI fails if this file is out of date. -->

# Roadmap

Everything below is counted from this repository at version **1.2.3**, not maintained alongside it. \
If a capability ships, the table changes on the next commit, because the table is generated from the \
same file the capability map lives in.

**4 available now. 2 next. 1 later.** 3 FHIR R4 resource types served at the boundary. 3 languages. \
The [feature map](feature-map.md) shows them by the pillars of the product, with what is planned.

## Available now

4 capabilities are in the current release.

**Clinical core**

- Patient registration
- Immunisations
- Allergies

**Prescribing**

- Refills

## Next

The interface is written and the implementation plugs into it. Each of these becomes available to a \
deployment the moment the content behind it is supplied, without a change to any screen.

| Capability      | Area          | Where it plugs in |
| --------------- | ------------- | ----------------- |
| Pictures        | Clinical core | A viewer          |
| A second viewer | Prescribing   |                   |

## Later

These cannot be started inside this repository. Each needs an external body, and the reason is \
recorded rather than left as an empty cell.

| Capability | Area        | State         | Reason                |
| ---------- | ----------- | ------------- | --------------------- |
| EPCS       | Prescribing | Not startable | _Needs certification_ |

## Standards at the boundary

3 FHIR R4 resource types are served:

`AllergyIntolerance`, `Practitioner`, `Questionnaire`.

## Languages

**de**: 510 of 1009 messages (51%).
**es**: 4 of 1009 messages (0%).

| Area        |   en |  de |  es |                      |
| ----------- | ---: | --: | --: | -------------------- |
| chart       |    8 |   8 |   1 | `██░░░░░░░░░░░░░░░░` |
| chart-notes |    1 |   2 |   3 | `██████████████████` |
| notes       |    0 |   0 |   0 | ``                   |
| orders      | 1000 | 500 |   0 | `░░░░░░░░░░░░░░░░░░` |

## Workspace

2 crates, all at 1.2.3: `openrunic-api-fhir`, `openrunic-x12`.

---

The capability states, and the reason behind every one that is not available, live in \
[emr-capabilities.md](emr-capabilities.md). This page is a view over it.
";

#[test]
fn the_page_is_counted_from_the_repository_and_checked_against_it() {
    let made = repository();
    let run = |arguments: &[&str]| xtask(made.path(), &[&["roadmap"], arguments].concat(), &[]);
    let stale = Ran {
        code: Some(1),
        out: String::new(),
        err: "docs/roadmap.md is out of date. Run `cargo xtask roadmap` and commit it.\n".into(),
    };
    let fine = |out: &str| Ran {
        code: Some(0),
        out: out.into(),
        err: String::new(),
    };
    let page = made.path().join("docs/roadmap.md");

    // Checking does not write, not even a page that is missing.
    assert_eq!(run(&["--check"]), stale);
    assert!(!page.exists());
    let wrote = "wrote docs/roadmap.md\nwrote docs/feature-map.md\n";
    assert_eq!(run(&[]), fine(wrote));
    assert_eq!(fs::read_to_string(&page).unwrap(), PAGE);
    let current = "docs/roadmap.md is current.\ndocs/feature-map.md is current.\n";
    assert_eq!(run(&["--check"]), fine(current));

    let made = made.with(
        "crates/hl7v2/Cargo.toml",
        "[package]\nname = \"openrunic-hl7v2\"\n",
    );
    let ran = xtask(made.path(), &["roadmap", "--check"], &[]);
    assert_eq!(ran, stale);
    assert_eq!(fs::read_to_string(&page).unwrap(), PAGE);
}

/// A page that is wrong because of an ordinary change to one of these files would be published.
#[test]
fn a_file_that_cannot_be_read_stops_the_page() {
    let made = repository();
    let x12 = "crates/x12/Cargo.toml";
    let gone = "No such file or directory (os error 2)";
    for (file, contents, why) in [
        (
            "Cargo.toml",
            Some("[workspace]\n[package]\nversion = \"9\"\n"),
            "it has no version",
        ),
        ("Cargo.toml", None, gone),
        ("docs/emr-capabilities.md", None, gone),
        ("docs/planned-features.md", None, gone),
        (
            "crates/api-fhir/src/resources.rs",
            Some("// moved"),
            "it names nothing that is served",
        ),
        ("crates/api-fhir/src/resources.rs", None, gone),
        (
            x12,
            Some("[lib]\nname = \"x12\"\n"),
            "it has no package name",
        ),
    ] {
        let place = made.path().join(file);
        let before = fs::read_to_string(&place).unwrap();
        match contents {
            Some(contents) => fs::write(&place, contents).unwrap(),
            None => fs::remove_file(&place).unwrap(),
        }
        let why = Failure::CouldNotRun(format!("{file}: {why}"));
        assert_eq!(facts(made.path()), Err(why));
        fs::write(&place, before).unwrap();
    }
    facts(made.path()).unwrap();

    write(&made, "Cargo.toml", "");
    let expected = Ran {
        code: Some(2),
        out: String::new(),
        err: "roadmap could not run: Cargo.toml: it has no version\n".into(),
    };
    assert_eq!(xtask(made.path(), &["roadmap"], &[]), expected);
    assert!(!made.path().join("docs/roadmap.md").exists());
}

#[test]
fn a_page_without_any_messages_is_not_made() {
    let made = repository();
    let languages = made.path().join(LANGUAGES);
    let none = Failure::CouldNotRun(format!(
        "{LANGUAGES}: no messages found, or in one language only"
    ));
    let before = fs::read_to_string(languages.join("en/chart.properties")).unwrap();
    for area in ["chart", "chart-notes", "orders"] {
        let texts = languages.join(format!("en/{area}.properties"));
        fs::write(texts, "# Nothing yet\n\n").unwrap();
    }
    assert_eq!(facts(made.path()), Err(none));

    fs::write(languages.join("en/chart.properties"), before).unwrap();
    facts(made.path()).unwrap();
    for language in ["de", "es"] {
        fs::remove_dir_all(languages.join(language)).unwrap();
    }
    assert!(matches!(facts(made.path()), Err(Failure::CouldNotRun(_))));

    fs::create_dir(languages.join("de")).unwrap();
    facts(made.path()).unwrap();
    fs::remove_dir_all(languages.join("en")).unwrap();
    let gone = format!("{LANGUAGES}/en: No such file or directory (os error 2)");
    assert_eq!(facts(made.path()), Err(Failure::CouldNotRun(gone)));
}
