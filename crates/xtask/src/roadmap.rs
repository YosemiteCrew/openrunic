//! `roadmap`: makes `docs/roadmap.md` and `docs/feature-map.md` from the repository, or says that they are out of date.
//!
//! A roadmap that is kept by hand goes wrong on the day a capability ships, and nobody notices. So
//! nothing on these pages is written down twice: every figure is counted from the file that owns it. What is planned is
//! on a page of its own, `docs/planned-features.md`, until its row moves to the capability map.
//!
//! No service is asked. The state of the issues would need a token, and then nobody could make the
//! page on their own machine or review it in a pull request.
//!
//! The pages come out the way the formatter of this repository leaves them. Otherwise the formatter
//! would change them, and `--check` would find a page out of date that has just been formatted.

use crate::{Failure, feature_map};
use regex::{Captures, Regex};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::{fs, iter};

const PAGE: &str = "docs/roadmap.md";
const MAP: &str = "docs/feature-map.md";
pub(crate) const CAPABILITIES: &str = "docs/emr-capabilities.md";
pub(crate) const PLANNED: &str = "docs/planned-features.md";

/// How many blocks show how far an area is translated.
const BAR: usize = 18;

/// Everything on the page that is counted.
#[derive(Debug, PartialEq)]
pub struct Facts {
    /// The version of everything in the repository.
    pub version: String,
    /// The rows of the capability map.
    pub capabilities: Vec<Capability>,
    /// The rows of the page about what is planned, which are written in the same way.
    pub planned: Vec<Capability>,
    /// The FHIR resource types that are served.
    pub resources: Vec<String>,
    /// How far the languages are.
    pub languages: Languages,
    /// The names of the crates.
    pub crates: Vec<String>,
}

/// A row of the capability map.
#[derive(Debug, PartialEq)]
pub struct Capability {
    /// The heading it is under.
    pub section: String,
    /// What the product can do.
    pub name: String,
    /// How far that is, in the words of the map.
    pub state: String,
    /// The pillars of the product it is for, in the words of the map.
    pub pillars: String,
    /// What there is to say about it.
    pub note: String,
    /// How many parts are listed under its name. Only what is planned has any.
    pub parts: usize,
}

/// When somebody can use a capability.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    /// It is in the current release.
    Now,
    /// The place where it plugs in is there, and what plugs in is not.
    Next,
    /// It cannot be started in this repository.
    Later,
}

impl Capability {
    /// When it can be used. A state that nobody has seen before is later, because a page may promise
    /// too little and must not promise too much.
    pub fn stage(&self) -> Stage {
        match self.state.as_str() {
            state if state.starts_with("Done") => Stage::Now,
            "Seam only" => Stage::Next,
            _ => Stage::Later,
        }
    }
}

/// How many messages there are in each language.
///
/// They are counted by area, because that is what somebody takes on. To translate the chart is a job,
/// and to translate 745 messages is not.
#[derive(Debug, PartialEq)]
pub struct Languages {
    /// The languages. The first one is what all others are translated from.
    pub names: Vec<String>,
    /// The areas of the product, with the number of messages in each language in the same order.
    pub areas: Vec<(String, Vec<usize>)>,
}

/// Counts everything the page says.
pub fn facts(root: &Path) -> Result<Facts, Failure> {
    Ok(Facts {
        version: version(root)?,
        capabilities: capabilities(&read(root, CAPABILITIES)?),
        planned: planned(&read(root, PLANNED)?)?,
        resources: resources(&read(root, SERVED)?, &kinds(root)?)?,
        languages: languages(root)?,
        crates: crates(root)?,
    })
}

/// The rows of the capability map.
///
/// A row is told by the bold state in its second cell and not by its place, so that a table with one
/// column more or less still counts. The pillars it is for stand in the third, and the note in the fourth.
pub fn capabilities(map: &str) -> Vec<Capability> {
    let mut section = "";
    let mut rows = Vec::new();
    for line in map.lines() {
        let heading = line
            .strip_prefix("##")
            .filter(|rest| rest.starts_with(char::is_whitespace));
        if let Some(heading) = heading.map(str::trim).filter(|heading| !heading.is_empty()) {
            section = heading;
        }
        let mut cells = line
            .strip_prefix('|')
            .into_iter()
            .flat_map(|row| row.split('|'));
        let (Some(name), Some(state)) = (cells.next(), cells.next()) else {
            continue;
        };
        let state = state
            .trim()
            .strip_prefix("**")
            .and_then(|state| state.strip_suffix("**"));
        let Some(state) = state.filter(|state| !state.is_empty()) else {
            continue;
        };
        rows.push(Capability {
            section: section.to_owned(),
            // A row that was added lately has its name in bold, which is not part of it.
            name: name.replace("**", "").trim().to_owned(),
            state: state.to_owned(),
            pillars: cells.next().unwrap_or_default().trim().to_owned(),
            note: cells.next().unwrap_or_default().trim().to_owned(),
            parts: 0,
        });
    }
    rows
}

/// The rows of the page about what is planned, each with how many parts it has.
///
/// The parts of a feature are a list below its table, under a heading with the name of the feature. One that is a part
/// of nothing would be missing from the map without a word, so it is refused.
fn planned(page: &str) -> Result<Vec<Capability>, Failure> {
    let mut rows = capabilities(page);
    let mut whole = "";
    for line in page.lines().map(str::trim) {
        if let Some(heading) = line.strip_prefix('#') {
            whole = heading.trim_start_matches('#').trim();
        } else if let Some(part) = line.strip_prefix("- ") {
            let row = rows.iter_mut().find(|row| row.name == whole);
            let why = || {
                format!("“{part}” stands under no feature. Its heading has to be the name of one")
            };
            row.ok_or_else(|| refused(PLANNED, &why()))?.parts += 1;
        }
    }
    Ok(rows)
}

// Where the other figures are kept, and how they are written there. Nothing outside the functions
// below knows it, so when one of those files moves, its function is all that changes.

const MANIFEST: &str = "Cargo.toml";
const SERVED: &str = "crates/api-fhir/src/resources.rs";
const KINDS: &str = "crates/api-fhir/src/resources";
const LANGUAGES: &str = "crates/i18n/languages";
const CRATES: &str = "crates";

/// The version that every crate inherits.
fn version(root: &Path) -> Result<String, Failure> {
    let version = entry(&read(root, MANIFEST)?, "[workspace.package]", "version");
    version.ok_or_else(|| refused(MANIFEST, "it has no version"))
}

/// What the file about each FHIR resource type says, one after the other.
fn kinds(root: &Path) -> Result<String, Failure> {
    let files = listed(root, KINDS)?;
    files
        .iter()
        .map(|file| read(root, &format!("{KINDS}/{file}")))
        .collect()
}

/// The FHIR resource types that are served, in the order of the list of them.
///
/// The list names the rows that each is made from, and the file about it says what FHIR calls it. The
/// two are not the same: a `Practitioner` is made from a user. One whose type cannot be found is refused,
/// because this is the page that tells people what they can call.
pub fn resources(list: &str, kinds: &str) -> Result<Vec<String>, Failure> {
    let row = Regex::new(r"Served::of::<(?:\w+::)*(?<row>\w+)>")?;
    let kind = Regex::new(
        r#"impl Resource for (?<row>\w+) \{\s*(?://.*\s*)*const KIND: &str = "(?<kind>\w+)";"#,
    )?;
    let kinds: BTreeMap<_, _> = kind
        .captures_iter(kinds)
        .filter_map(|found| Some((found.name("row")?.as_str(), found.name("kind")?.as_str())))
        .collect();
    let type_of = |found: Captures<'_>| {
        let row = &found["row"];
        let unread = || refused(SERVED, &format!("nothing says what FHIR calls {row}"));
        kinds
            .get(row)
            .map(|kind| (*kind).to_owned())
            .ok_or_else(unread)
    };
    let served: Vec<_> = row
        .captures_iter(list)
        .map(type_of)
        .collect::<Result<_, _>>()?;
    if served.is_empty() {
        return Err(refused(SERVED, "it names nothing that is served"));
    }
    Ok(served)
}

fn languages(root: &Path) -> Result<Languages, Failure> {
    const SOURCE: &str = "en";
    /// How a language writes a number or a currency is not something that somebody translates.
    const NO_AREAS: [&str; 2] = ["currencies", "formats"];
    let is_folder = |name: &String| root.join(LANGUAGES).join(name).is_dir();
    let mut names = listed(root, LANGUAGES)?;
    names.retain(is_folder);
    names.sort_by_key(|name| name != SOURCE);
    let mut areas = Vec::new();
    for file in listed(root, &format!("{LANGUAGES}/{SOURCE}"))? {
        let area = file.strip_suffix(".properties");
        let Some(area) = area.filter(|area| !NO_AREAS.contains(area)) else {
            continue;
        };
        let count = |language: &String| {
            let texts = format!("{LANGUAGES}/{language}/{file}");
            // Nobody has begun to translate an area whose file is not there.
            if !root.join(&texts).exists() {
                return Ok(0);
            }
            read(root, &texts).map(|texts| messages(&texts))
        };
        let counts = names.iter().map(count).collect::<Result<_, _>>()?;
        areas.push((area.to_owned(), counts));
    }
    areas.sort_unstable();
    let has_messages = |(_, counts): &(String, Vec<usize>)| counts.first() != Some(&0);
    // Another way of writing them down would otherwise put a nought on a public page.
    if names.len() < 2 || !areas.iter().any(has_messages) {
        return Err(refused(
            LANGUAGES,
            "no messages found, or in one language only",
        ));
    }
    Ok(Languages { names, areas })
}

/// How many messages an area has in a language: the lines that are not empty and not a note.
fn messages(texts: &str) -> usize {
    let lines = texts.lines().map(str::trim);
    lines
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .count()
}

fn crates(root: &Path) -> Result<Vec<String>, Failure> {
    let mut names = Vec::new();
    for folder in listed(root, CRATES)? {
        let file = format!("{CRATES}/{folder}/{MANIFEST}");
        if root.join(&file).exists() {
            let name = crate_name(&read(root, &file)?);
            names.push(name.ok_or_else(|| refused(&file, "it has no package name"))?);
        }
    }
    Ok(names)
}

/// The name in the `[package]` table, which is not the only name a manifest can have.
pub fn crate_name(manifest: &str) -> Option<String> {
    entry(manifest, "[package]", "name")
}

/// What a table of a manifest says about this.
fn entry(manifest: &str, table: &str, key: &str) -> Option<String> {
    let lines = manifest.lines().skip_while(|line| *line != table).skip(1);
    let mut lines = lines.take_while(|line| !line.starts_with('['));
    let value = lines.find_map(|line| {
        let value = line.strip_prefix(key)?.strip_prefix(" = \"")?;
        value.split_once('"')
    });
    value.map(|(value, _)| value.to_owned())
}

fn read(root: &Path, file: &str) -> Result<String, Failure> {
    fs::read_to_string(root.join(file)).map_err(|error| refused(file, &error.to_string()))
}

/// The names of everything in a folder, in order.
fn listed(root: &Path, folder: &str) -> Result<Vec<String>, Failure> {
    let names = fs::read_dir(root.join(folder)).and_then(|entries| {
        let names = entries.map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()));
        names.collect::<Result<BTreeSet<_>, _>>()
    });
    let names = names.map_err(|error| refused(folder, &error.to_string()))?;
    Ok(names.into_iter().collect())
}

pub(crate) fn refused(file: &str, why: &str) -> Failure {
    Failure::CouldNotRun(format!("{file}: {why}"))
}

/// The page.
pub fn page(facts: &Facts) -> String {
    let Facts {
        version,
        capabilities,
        planned: _,
        resources,
        languages,
        crates,
    } = facts;
    let at = |stage| capabilities.iter().filter(move |one| one.stage() == stage);
    let capability_column = |title, stage, cell: fn(&Capability) -> &String| {
        column(title, false, at(stage).map(|one| cell(one).clone()))
    };
    let mut sections: Vec<(&str, String)> = Vec::new();
    for Capability { section, name, .. } in at(Stage::Now) {
        let line = format!("- {name}\n");
        match sections.iter_mut().find(|(known, _)| known == section) {
            Some((_, lines)) => *lines += &line,
            None => sections.push((section, line)),
        }
    }
    let sections = sections
        .iter()
        .map(|(section, lines)| format!("**{section}**\n\n{lines}\n"));
    let quoted = |names: &[String]| {
        let names: Vec<_> = names.iter().map(|name| format!("`{name}`")).collect();
        names.join(", ")
    };

    format!(
        "\
<!-- Generated by crates/xtask/src/roadmap.rs. Do not edit by hand. -->
<!-- Regenerate with `cargo xtask roadmap`; CI fails if this file is out of date. -->

# Roadmap

Everything below is counted from this repository at version **{version}**, not maintained alongside \
it. If a capability ships, the table changes on the next commit, because the table is generated from \
the same file the capability map lives in.

**{now} available now. {next} next. {later} later.** {served} FHIR R4 resource types served at the \
boundary. {language_count} languages. The [feature map](feature-map.md) shows them by the pillars of the product, \
with what is planned.

## Available now

{now} capabilities are in the current release.

{sections}## Next

The interface is written and the implementation plugs into it. Each of these becomes available to a \
deployment the moment the content behind it is supplied, without a change to any screen.

{next_table}
## Later

These cannot be started inside this repository. Each needs an external body, and the reason is \
recorded rather than left as an empty cell.

{later_table}
## Standards at the boundary

{served} FHIR R4 resource types are served:

{resources}.

## Languages

{progress}
{language_table}
## Workspace

{crate_count} crates, all at {version}: {crate_names}.

---

The capability states, and the reason behind every one that is not available, live in \
[emr-capabilities.md](emr-capabilities.md). This page is a view over it.
",
        now = at(Stage::Now).count(),
        next = at(Stage::Next).count(),
        later = at(Stage::Later).count(),
        served = resources.len(),
        language_count = languages.names.len(),
        sections = sections.collect::<String>(),
        next_table = table(vec![
            capability_column("Capability", Stage::Next, |one| &one.name),
            capability_column("Area", Stage::Next, |one| &one.section),
            capability_column("Where it plugs in", Stage::Next, |one| &one.note),
        ]),
        later_table = table(vec![
            capability_column("Capability", Stage::Later, |one| &one.name),
            capability_column("Area", Stage::Later, |one| &one.section),
            capability_column("State", Stage::Later, |one| &one.state),
            capability_column("Reason", Stage::Later, |one| &one.note),
        ]),
        resources = quoted(resources),
        progress = progress(languages),
        language_table = language_table(languages),
        crate_count = crates.len(),
        crate_names = quoted(crates),
    )
}

/// The number of messages in each language, over all areas.
fn progress(languages: &Languages) -> String {
    let in_all = |place: usize| -> usize {
        languages
            .areas
            .iter()
            .filter_map(|(_, counts)| counts.get(place))
            .sum()
    };
    let all = in_all(0);
    let others = languages
        .names
        .iter()
        .enumerate()
        .skip(1)
        .map(|(place, name)| {
            let done = in_all(place);
            format!(
                "**{name}**: {done} of {all} messages ({}%).\n",
                share(done, all, 100)
            )
        });
    others.collect()
}

fn language_table(Languages { names, areas }: &Languages) -> String {
    let counts = names.iter().enumerate().map(|(place, name)| {
        let of_language = areas.iter().filter_map(|(_, counts)| counts.get(place));
        column(name, true, of_language.map(usize::to_string))
    });
    let first = column("Area", false, areas.iter().map(|(area, _)| area.clone()));
    let last = column("", false, areas.iter().map(|(_, counts)| bar(counts)));
    table(iter::once(first).chain(counts).chain([last]).collect())
}

/// How far an area is in the language that is furthest behind.
fn bar(counts: &[usize]) -> String {
    let (all, others) = counts.split_first().unwrap_or((&0, &[]));
    let width = if *all == 0 { 0 } else { BAR };
    let done = share(others.iter().copied().min().unwrap_or_default(), *all, BAR).min(width);
    format!("`{}{}`", "█".repeat(done), "░".repeat(width - done))
}

/// How much of a whole is done, when the whole is this many parts.
fn share(done: usize, all: usize, parts: usize) -> usize {
    (done as f64 / all as f64 * parts as f64).round() as usize
}

/// A column of a table, as wide as its widest cell and at least three. Figures stand to the right.
pub(crate) fn column(
    title: &str,
    is_figure: bool,
    cells: impl Iterator<Item = String>,
) -> Vec<String> {
    let cells: Vec<_> = iter::once(title.to_owned()).chain(cells).collect();
    let width = cells
        .iter()
        .map(|cell| cell.chars().count())
        .fold(3, usize::max);
    let padded = cells.iter().map(|cell| {
        if is_figure {
            format!("{cell:>width$}")
        } else {
            format!("{cell:<width$}")
        }
    });
    let mut column: Vec<_> = padded.collect();
    let rule = "-".repeat(width - 1) + if is_figure { ":" } else { "-" };
    column.insert(1, rule);
    column
}

pub(crate) fn table(columns: Vec<Vec<String>>) -> String {
    let mut columns: Vec<_> = columns.into_iter().map(Vec::into_iter).collect();
    let rows = iter::from_fn(|| {
        let row: Option<Vec<_>> = columns.iter_mut().map(Iterator::next).collect();
        row
    });
    rows.map(|row| format!("| {} |\n", row.join(" | ")))
        .collect()
}

/// The task. It writes both pages, or with `--check` compares them with those that are there.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let facts = facts(root)?;
    let map = feature_map::page(&facts.capabilities, &facts.planned)?;
    let pages = [(PAGE, page(&facts)), (MAP, map)];
    if !arguments.iter().any(|argument| argument == "--check") {
        for (file, page) in pages {
            fs::write(root.join(file), page).map_err(|error| refused(file, &error.to_string()))?;
            println!("wrote {file}");
        }
        return Ok(());
    }
    for (file, page) in pages {
        if !fs::read(root.join(file)).is_ok_and(|current| current == page.as_bytes()) {
            let why = "is out of date. Run `cargo xtask roadmap` and commit it.";
            return Err(Failure::Found(format!("{file} {why}")));
        }
        println!("{file} is current.");
    }
    Ok(())
}
