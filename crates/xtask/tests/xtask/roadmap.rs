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

| Capability | State | Note |
| ---------- | ----- | ---- |
| Patient registration | **Done** | Plus identifiers |
| **Referral management** | **Done** | A row that was added lately |
| Formulary check | **Seam only** |  |
| this is not a capability row |
| neither is this | Done | |
| nor this | **** | |
Some words | **Done** | in a sentence
### Still the same section
| Lab orders | **Done (library)** | One | column more |
##Not a heading
##
## Prescribing \t
| Refills | ** Missing** |
";
    let row = |section: &str, name: &str, state: &str, note: &str| Capability {
        section: section.into(),
        name: name.into(),
        state: state.into(),
        note: note.into(),
    };
    assert_eq!(
        capabilities(map),
        [
            row("", "Before any heading", "Done", ""),
            row(
                "Clinical core",
                "Patient registration",
                "Done",
                "Plus identifiers"
            ),
            row(
                "Clinical core",
                "Referral management",
                "Done",
                "A row that was added lately"
            ),
            row("Clinical core", "Formulary check", "Seam only", ""),
            row("Clinical core", "Lab orders", "Done (library)", "One"),
            row("Prescribing", "Refills", " Missing", ""),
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

const RESOURCES: &str = "
const patientModule = defineFhirResource({ type: 'Patient', search: [] });
const allergyModule = defineFhirResource({
  type: 'AllergyIntolerance',
});
const questionnaireModule = defineFhirResource({
  /* PUBLISHED only.
     Drafts are not. */
  type: 'Questionnaire',
});
export const SERVED_MODULES: readonly FhirResourceModule[] = [
  allergyModule,
  patientModule,
  questionnaireModule,
];
const names = [patientModule];
";

/// The name of a module is not the name of what it serves: this one is about allergies, and people
/// have to ask for `AllergyIntolerance`.
#[test]
fn the_resources_are_those_that_the_served_modules_declare() {
    let served = resources(RESOURCES);
    let expected = ["AllergyIntolerance", "Patient", "Questionnaire"];
    assert_eq!(served, Ok(expected.map(str::to_owned).to_vec()));
}

#[test]
fn a_list_of_resources_that_cannot_be_read_is_not_a_short_one() {
    let unknown = RESOURCES.replace("  patientModule,\n", "  mysteryModule,\n");
    let gone = RESOURCES.replace("SERVED_MODULES", "OTHER");
    for (source, why) in [
        (
            unknown,
            "mysteryModule is in SERVED_MODULES but its resource type could not be read",
        ),
        (gone, "SERVED_MODULES not found"),
    ] {
        let why = format!("apps/api/src/fhir/resources.ts: {why}");
        assert_eq!(resources(&source), Err(Failure::CouldNotRun(why)));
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

const CATALOGUES: &str = "packages/i18n/src/catalogues";

/// A small repository with everything in it that the page is counted from.
fn repository() -> Repository {
    let map = "\
# What it can do

## Clinical core

| Capability | State | Note |
| --- | --- | --- |
| Patient registration | **Done** | |
| **Immunisations** | **Done** | |
| Pictures | **Seam only** | A viewer |

## Prescribing

| Capability | State | Note |
| --- | --- | --- |
| Refills | **Done (library)** | |
| EPCS | **Not startable** | _Needs certification_ |
| A second viewer | **Seam only** | |

## Clinical core

| Allergies | **Done** | |
";
    let messages = |count: usize| {
        let lines = (0..count).map(|place| format!("  'key.{place}': 'It is: {place}',\n"));
        format!(
            "export const catalogue = {{\n{}  'key.0': 'Twice',\n  plain: 'x',\n}};\n",
            { lines.collect::<String>() }
        )
    };
    let nothing = "export const catalogue = {\n  '': 'x',\n  'no colon',\n};\n";
    let made = Repository::new();
    for (file, contents) in [
        (
            "package.json",
            "{ \"name\": \"openrunic\", \"version\": \"1.2.3\" }",
        ),
        ("docs/emr-capabilities.md", map),
        ("apps/api/src/fhir/resources.ts", RESOURCES),
        ("apps/web/package.json", "{ \"name\": \"web\" }"),
        ("apps/api/package.json", "{ \"name\": \"api\" }"),
        (
            "packages/i18n/package.json",
            "{ \"name\": \"@openrunic/i18n\" }",
        ),
        ("packages/README.md", ""),
        (
            "crates/x12/Cargo.toml",
            "[package]\nname = \"openrunic-x12\"\n",
        ),
        (&format!("{CATALOGUES}/index.ts"), ""),
        (&format!("{CATALOGUES}/en/index.ts"), &messages(9)),
        (&format!("{CATALOGUES}/en/notes.md"), &messages(9)),
        (&format!("{CATALOGUES}/en/notes.ts"), ""),
        (&format!("{CATALOGUES}/de/notes.ts"), nothing),
        (&format!("{CATALOGUES}/en/chart-notes.ts"), &messages(1)),
        (&format!("{CATALOGUES}/de/chart-notes.ts"), &messages(2)),
        (&format!("{CATALOGUES}/es/chart-notes.ts"), &messages(3)),
        (&format!("{CATALOGUES}/en/chart.ts"), &messages(8)),
        (&format!("{CATALOGUES}/es/chart.ts"), &messages(1)),
        (&format!("{CATALOGUES}/de/chart.ts"), &messages(8)),
        (&format!("{CATALOGUES}/en/orders.ts"), &messages(1000)),
        (&format!("{CATALOGUES}/de/orders.ts"), &messages(500)),
    ] {
        write(&made, file, contents);
    }
    made
}

/// Git does not have to know a file for it to be on the page.
fn write(made: &Repository, file: &str, contents: &str) {
    let file = made.path().join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, contents).unwrap();
}

const PAGE: &str = "\
<!-- Generated by scripts/roadmap/build.mjs. Do not edit by hand. -->
<!-- Regenerate with `pnpm roadmap`; CI fails if this file is out of date. -->

# Roadmap

Everything below is counted from this repository at version **1.2.3**, not maintained alongside it. \
If a capability ships, the table changes on the next commit, because the table is generated from the \
same file the capability map lives in.

**4 available now. 2 next. 1 later.** 3 FHIR R4 resource types served at the boundary. 3 languages.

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

`AllergyIntolerance`, `Patient`, `Questionnaire`.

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

4 workspaces, all at 1.2.3.

**apps/** `api`, `web`.

**packages/** `@openrunic/i18n`.

**crates/** `openrunic-x12`.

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
    assert_eq!(run(&[]), fine("wrote docs/roadmap.md\n"));
    assert_eq!(fs::read_to_string(&page).unwrap(), PAGE);
    assert_eq!(run(&["--check"]), fine("docs/roadmap.md is current.\n"));

    let made = made.with(
        "crates/hl7v2/Cargo.toml",
        "[package]\nname = \"openrunic-hl7v2\"\n",
    );
    let ran = xtask(made.path(), &["roadmap", "--check"], &[]);
    assert_eq!(ran, stale);
    assert_eq!(fs::read_to_string(&page).unwrap(), PAGE);
}

#[test]
fn a_kind_of_workspace_that_is_gone_is_not_on_the_page() {
    let made = repository();
    fs::remove_dir_all(made.path().join("crates")).unwrap();
    for app in ["web", "api"] {
        fs::remove_file(made.path().join(format!("apps/{app}/package.json"))).unwrap();
    }
    assert_eq!(xtask(made.path(), &["roadmap"], &[]).code, Some(0));
    let page = fs::read_to_string(made.path().join("docs/roadmap.md")).unwrap();
    let end = "\n1 workspaces, all at 1.2.3.\n\n**packages/** `@openrunic/i18n`.\n\n---\n";
    assert!(page.contains(end), "{page}");
}

/// A page that is wrong because of an ordinary change to one of these files would be published.
#[test]
fn a_file_that_cannot_be_read_stops_the_page() {
    let made = repository();
    let (web, x12) = ("apps/web/package.json", "crates/x12/Cargo.toml");
    let gone = "No such file or directory (os error 2)";
    for (file, contents, why) in [
        (
            "package.json",
            Some("{ \"name\": \"openrunic\" }"),
            "it has no version",
        ),
        ("package.json", None, gone),
        ("docs/emr-capabilities.md", None, gone),
        (
            "apps/api/src/fhir/resources.ts",
            Some("// moved"),
            "SERVED_MODULES not found",
        ),
        (web, Some("{ name: web }"), "it has no package name"),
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

    write(&made, "package.json", "{}");
    let expected = Ran {
        code: Some(2),
        out: String::new(),
        err: "roadmap could not run: package.json: it has no version\n".into(),
    };
    assert_eq!(xtask(made.path(), &["roadmap"], &[]), expected);
    assert!(!made.path().join("docs/roadmap.md").exists());
}

#[test]
fn a_page_without_any_messages_is_not_made() {
    let made = repository();
    let catalogues = made.path().join(CATALOGUES);
    let none = Failure::CouldNotRun(format!(
        "{CATALOGUES}: no messages found, or in one language only"
    ));
    let before = fs::read_to_string(catalogues.join("en/chart.ts")).unwrap();
    for area in ["chart", "chart-notes", "orders"] {
        // Another kind of quotes, which this does not know.
        fs::write(
            catalogues.join(format!("en/{area}.ts")),
            "\"key\": \"x\",\n",
        )
        .unwrap();
    }
    assert_eq!(facts(made.path()), Err(none));

    fs::write(catalogues.join("en/chart.ts"), before).unwrap();
    facts(made.path()).unwrap();
    for language in ["de", "es"] {
        fs::remove_dir_all(catalogues.join(language)).unwrap();
    }
    assert!(matches!(facts(made.path()), Err(Failure::CouldNotRun(_))));

    fs::create_dir(catalogues.join("de")).unwrap();
    facts(made.path()).unwrap();
    fs::remove_dir_all(catalogues.join("en")).unwrap();
    let gone = format!("{CATALOGUES}/en: No such file or directory (os error 2)");
    assert_eq!(facts(made.path()), Err(Failure::CouldNotRun(gone)));
}
