//! `roadmap`: makes `docs/roadmap.md` from the repository, or says that it is out of date.
//!
//! A roadmap that is kept by hand goes wrong on the day a capability ships, and nobody notices. So
//! nothing on that page is written down twice: every figure is counted from the file that owns it.
//!
//! No service is asked. The state of the issues would need a token, and then nobody could make the
//! page on their own machine or review it in a pull request.
//!
//! The page comes out the way the formatter of this repository leaves it. Otherwise the formatter
//! would change it, and `--check` would find a page out of date that has just been formatted.

use crate::Failure;
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::{fs, iter};

const PAGE: &str = "docs/roadmap.md";
const CAPABILITIES: &str = "docs/emr-capabilities.md";

/// How many blocks show how far an area is translated.
const BAR: usize = 18;

/// Everything on the page that is counted.
#[derive(Debug, PartialEq)]
pub struct Facts {
    /// The version of everything in the repository.
    pub version: String,
    /// The rows of the capability map.
    pub capabilities: Vec<Capability>,
    /// The FHIR resource types that are served.
    pub resources: Vec<String>,
    /// How far the languages are.
    pub languages: Languages,
    /// Each folder of workspaces, with their names.
    pub workspaces: Vec<(&'static str, Vec<String>)>,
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
    /// What there is to say about it.
    pub note: String,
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
        resources: resources(&read(root, RESOURCES)?)?,
        languages: languages(root)?,
        workspaces: workspaces(root)?,
    })
}

/// The rows of the capability map.
///
/// A row is told by the bold state in its second cell and not by its place, so that a table with one
/// column more or less still counts.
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
            note: cells.next().unwrap_or_default().trim().to_owned(),
        });
    }
    rows
}

// Where the other figures are kept, and how they are written there. Nothing outside the four
// functions below knows it, so when one of those files moves, its function is all that changes.

const VERSION: &str = "package.json";
const RESOURCES: &str = "apps/api/src/fhir/resources.ts";
const CATALOGUES: &str = "packages/i18n/src/catalogues";

/// A folder of workspaces, the file that describes each of them, and how to find the name in it.
type Group = (&'static str, &'static str, fn(&str) -> Option<String>);
const GROUPS: [Group; 3] = [
    ("apps", "package.json", package_name),
    ("packages", "package.json", package_name),
    ("crates", "Cargo.toml", crate_name),
];

fn version(root: &Path) -> Result<String, Failure> {
    let version = entry(&read(root, VERSION)?, "version");
    version.ok_or_else(|| refused(VERSION, "it has no version"))
}

/// The FHIR resource types that are served, in the order of the list of modules.
///
/// Each module declares its type, and that is what is read. Its name is something else: the module
/// for `AllergyIntolerance` is called after allergies. One whose type cannot be found is refused,
/// because this is the page that tells people what they can call.
pub fn resources(source: &str) -> Result<Vec<String>, Failure> {
    let list = Regex::new(r"(?s)export const SERVED_MODULES[^=]*=\s*\[(?<modules>.*?)\]")?;
    let module = Regex::new(
        r"(?s)const (?<name>\w+) = defineFhirResource\(\{\s*(?:/\*.*?\*/\s*)?type: '(?<type>\w+)'",
    )?;
    let served = list
        .captures(source)
        .and_then(|found| found.name("modules"));
    let served = served.ok_or_else(|| refused(RESOURCES, "SERVED_MODULES not found"))?;
    let types: BTreeMap<_, _> = module
        .captures_iter(source)
        .filter_map(|found| Some((found.name("name")?.as_str(), found.name("type")?.as_str())))
        .collect();
    let names = served
        .as_str()
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let type_of = |name| {
        let unread = || {
            let why = "is in SERVED_MODULES but its resource type could not be read";
            refused(RESOURCES, &format!("{name} {why}"))
        };
        types
            .get(name)
            .map(|found| (*found).to_owned())
            .ok_or_else(unread)
    };
    names.map(type_of).collect()
}

fn languages(root: &Path) -> Result<Languages, Failure> {
    const SOURCE: &str = "en";
    let is_folder = |name: &String| root.join(CATALOGUES).join(name).is_dir();
    let mut names = listed(root, CATALOGUES)?;
    names.retain(is_folder);
    names.sort_by_key(|name| name != SOURCE);
    let mut areas = Vec::new();
    for file in listed(root, &format!("{CATALOGUES}/{SOURCE}"))? {
        let Some(area) = file.strip_suffix(".ts").filter(|area| *area != "index") else {
            continue;
        };
        let count = |language: &String| {
            let catalogue = format!("{CATALOGUES}/{language}/{file}");
            // Nobody has begun to translate an area whose file is not there.
            if !root.join(&catalogue).exists() {
                return Ok(0);
            }
            read(root, &catalogue).map(|catalogue| messages(&catalogue))
        };
        let counts = names.iter().map(count).collect::<Result<_, _>>()?;
        areas.push((area.to_owned(), counts));
    }
    areas.sort_unstable();
    let has_messages = |(_, counts): &(String, Vec<usize>)| counts.first() != Some(&0);
    // Another way of writing the catalogues would otherwise put a nought on a public page.
    if names.len() < 2 || !areas.iter().any(has_messages) {
        return Err(refused(
            CATALOGUES,
            "no messages found, or in one language only",
        ));
    }
    Ok(Languages { names, areas })
}

/// How many messages a catalogue has: the lines that begin with a key in quotes.
fn messages(catalogue: &str) -> usize {
    let quoted = catalogue
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix('\''));
    let entries = quoted.filter_map(|line| line.split_once('\''));
    let keys = entries.filter(|(key, rest)| !key.is_empty() && rest.starts_with(':'));
    keys.map(|(key, _)| key).collect::<BTreeSet<_>>().len()
}

fn workspaces(root: &Path) -> Result<Vec<(&'static str, Vec<String>)>, Failure> {
    let mut groups = Vec::new();
    for (group, manifest, name) in GROUPS {
        let mut names = Vec::new();
        // The last workspace of a group takes the folder with it.
        let folders = if root.join(group).exists() {
            listed(root, group)?
        } else {
            Vec::new()
        };
        for folder in folders {
            let file = format!("{group}/{folder}/{manifest}");
            if root.join(&file).exists() {
                let name = name(&read(root, &file)?);
                names.push(name.ok_or_else(|| refused(&file, "it has no package name"))?);
            }
        }
        if !names.is_empty() {
            groups.push((group, names));
        }
    }
    Ok(groups)
}

fn package_name(manifest: &str) -> Option<String> {
    entry(manifest, "name")
}

/// The name in the `[package]` table, which is not the only name a manifest can have.
pub fn crate_name(manifest: &str) -> Option<String> {
    let table = manifest
        .lines()
        .skip_while(|line| *line != "[package]")
        .skip(1);
    let mut table = table.take_while(|line| !line.starts_with('['));
    let name = table.find_map(|line| line.strip_prefix("name = \"")?.split_once('"'));
    name.map(|(name, _)| name.to_owned())
}

fn entry(json: &str, key: &str) -> Option<String> {
    let json: Value = serde_json::from_str(json).ok()?;
    json.get(key)?.as_str().map(str::to_owned)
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

fn refused(file: &str, why: &str) -> Failure {
    Failure::CouldNotRun(format!("{file}: {why}"))
}

/// The page.
pub fn page(facts: &Facts) -> String {
    let Facts {
        version,
        capabilities,
        resources,
        languages,
        workspaces,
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
    let groups = workspaces
        .iter()
        .map(|(group, names)| format!("**{group}/** {}.\n\n", quoted(names)));

    format!(
        "\
<!-- Generated by scripts/roadmap/build.mjs. Do not edit by hand. -->
<!-- Regenerate with `pnpm roadmap`; CI fails if this file is out of date. -->

# Roadmap

Everything below is counted from this repository at version **{version}**, not maintained alongside \
it. If a capability ships, the table changes on the next commit, because the table is generated from \
the same file the capability map lives in.

**{now} available now. {next} next. {later} later.** {served} FHIR R4 resource types served at the \
boundary. {language_count} languages.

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

{workspace_count} workspaces, all at {version}.

{groups}---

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
        workspace_count = workspaces.iter().map(|(_, names)| names.len()).sum::<usize>(),
        groups = groups.collect::<String>(),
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
fn column(title: &str, is_figure: bool, cells: impl Iterator<Item = String>) -> Vec<String> {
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

fn table(columns: Vec<Vec<String>>) -> String {
    let mut columns: Vec<_> = columns.into_iter().map(Vec::into_iter).collect();
    let rows = iter::from_fn(|| {
        let row: Option<Vec<_>> = columns.iter_mut().map(Iterator::next).collect();
        row
    });
    rows.map(|row| format!("| {} |\n", row.join(" | ")))
        .collect()
}

/// The task. It writes the page, or with `--check` compares it with the one that is there.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let page = page(&facts(root)?);
    if !arguments.iter().any(|argument| argument == "--check") {
        fs::write(root.join(PAGE), page).map_err(|error| refused(PAGE, &error.to_string()))?;
        println!("wrote {PAGE}");
        return Ok(());
    }
    if !fs::read(root.join(PAGE)).is_ok_and(|current| current == page.as_bytes()) {
        let why = "is out of date. Run `cargo xtask roadmap` and commit it.";
        return Err(Failure::Found(format!("{PAGE} {why}")));
    }
    println!("{PAGE} is current.");
    Ok(())
}
