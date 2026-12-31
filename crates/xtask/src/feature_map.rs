//! The feature map: every feature there is and every one that is planned, and which pillars of the product it is for.
//!
//! `cargo xtask roadmap` draws it beside the roadmap, from the capability map and from the page of what is planned. A
//! feature moves on it when its row moves, so nobody has to draw anything, and nothing stands on this page alone.
//!
//! The pictures are Mermaid, which GitHub draws where the page is read. Whatever a colour says, a mark says as well.

use crate::Failure;
use crate::roadmap::{CAPABILITIES, Capability, PLANNED, Stage, column, refused, table};

/// Whom a part of the product is for.
#[derive(Clone, Copy, PartialEq)]
enum Pillar {
    Hospitals,
    Patients,
    Developers,
    Pharma,
}

impl Pillar {
    const EVERY: [Self; 4] = [
        Self::Hospitals,
        Self::Patients,
        Self::Developers,
        Self::Pharma,
    ];

    /// Those that have something to use already. What is for `All` is for these.
    const TODAY: [Self; 3] = [Self::Hospitals, Self::Patients, Self::Developers];

    fn name(self) -> &'static str {
        match self {
            Self::Hospitals => "Hospitals",
            Self::Patients => "Patients",
            Self::Developers => "Developers",
            Self::Pharma => "Pharma",
        }
    }

    fn is_for(self) -> &'static str {
        match self {
            Self::Hospitals => "Care teams and the front desk, in the staff app",
            Self::Patients => "Patients and those who look after them, in the portal",
            Self::Developers => "Everybody who builds on top, through open standards",
            Self::Pharma => {
                "Those who develop, test, make and supply medicines, in a workspace to come"
            }
        }
    }
}

/// How far a feature is.
#[derive(Clone, Copy, PartialEq)]
enum State {
    Now,
    Next,
    Later,
    Planned,
}

impl State {
    const EVERY: [Self; 4] = [Self::Now, Self::Next, Self::Later, Self::Planned];

    fn mark(self) -> &'static str {
        match self {
            Self::Now => "●",
            Self::Next => "◐",
            Self::Later => "○",
            Self::Planned => "◇",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Now => "Available now",
            Self::Next => "Next",
            Self::Later => "Later",
            Self::Planned => "Planned",
        }
    }

    /// The name of its colours in a picture.
    fn class(self) -> &'static str {
        match self {
            Self::Now => "now",
            Self::Next => "next",
            Self::Later => "later",
            Self::Planned => "planned",
        }
    }

    fn means(self) -> &'static str {
        match self {
            Self::Now => "In the current release. What stands after a colon says how far it goes",
            Self::Next => {
                "The place where it plugs in is there. What plugs in mostly needs a licence or a certificate"
            }
            Self::Later => "Waits for a body outside of this repository",
            Self::Planned => "Described and not there yet",
        }
    }

    /// The mark with its name, for whoever does not see the mark or does not know it yet.
    fn words(self) -> String {
        format!("{} {}", self.mark(), self.name())
    }
}

/// A feature with everything the map says about it.
struct Feature<'a> {
    area: &'a str,
    /// What it is called, and how far it goes where that is not all the way.
    name: String,
    state: State,
    pillars: Vec<Pillar>,
    /// Where somebody can read more, as a link.
    source: String,
    /// How many parts it has that are described one by one.
    parts: usize,
}

impl Feature<'_> {
    /// Its name in a picture, where nobody can follow a link to its parts.
    fn drawn(&self) -> String {
        let parts = match self.parts {
            0 => String::new(),
            parts => format!(" (+{parts})"),
        };
        format!("{} {}{parts}", self.state.mark(), plain(&self.name))
    }

    fn is_for(&self, pillar: Pillar) -> bool {
        self.pillars.contains(&pillar)
    }

    /// Whether it carries everything there is today, so that it is drawn once and not three times.
    fn is_shared(&self) -> bool {
        self.state != State::Planned && Pillar::TODAY.iter().all(|pillar| self.is_for(*pillar))
    }
}

/// A row of the capability map.
fn capability(row: &Capability) -> Result<Feature<'_>, Failure> {
    let how_far = row.state.strip_prefix("Done (");
    let how_far = how_far.and_then(|rest| rest.strip_suffix(')'));
    Ok(Feature {
        area: &row.section,
        name: match how_far {
            Some(how_far) => format!("{}: {how_far}", row.name),
            None => row.name.clone(),
        },
        state: match row.stage() {
            Stage::Now => State::Now,
            Stage::Next => State::Next,
            Stage::Later => State::Later,
        },
        pillars: pillars(CAPABILITIES, row)?,
        source: format!(
            "[capability map](emr-capabilities.md#{})",
            anchor(&row.section)
        ),
        parts: row.parts,
    })
}

/// Where GitHub puts a heading on its page.
fn anchor(heading: &str) -> String {
    let stays = |next: &char| next.is_alphanumeric() || matches!(next, ' ' | '-' | '_');
    let heading = heading.to_lowercase().replace(' ', "-");
    heading.chars().filter(stays).collect()
}

/// A row of the page of what is planned.
fn plan(row: &Capability) -> Result<Feature<'_>, Failure> {
    let Capability { name, state, .. } = row;
    // Whoever marks a feature as done here instead of moving it would leave it on the map as planned.
    if state != "Planned" {
        let why = format!("“{name}” is “{state}” and not planned. Move it to {CAPABILITIES}");
        return Err(refused(PLANNED, &why));
    }
    // Without a link nobody can find out what is meant.
    if !row.note.contains("](") {
        return Err(refused(PLANNED, &format!("nothing describes “{name}”")));
    }
    Ok(Feature {
        area: &row.section,
        name: name.clone(),
        state: State::Planned,
        pillars: pillars(PLANNED, row)?,
        source: match row.parts {
            0 => row.note.clone(),
            1 => format!(
                "{}, [1 part](planned-features.md#{})",
                row.note,
                anchor(name)
            ),
            parts => format!(
                "{}, [{parts} parts](planned-features.md#{})",
                row.note,
                anchor(name)
            ),
        },
        parts: row.parts,
    })
}

/// The pillars that a row names. One that fits none would be missing from the map without a word, so it is refused.
fn pillars(file: &str, row: &Capability) -> Result<Vec<Pillar>, Failure> {
    if row.pillars == "All" {
        return Ok(Pillar::TODAY.to_vec());
    }
    let named = |word: &str| {
        let mut every = Pillar::EVERY.into_iter();
        every.find(|pillar| pillar.name() == word.trim())
    };
    let pillars: Option<Vec<_>> = row.pillars.split(',').map(named).collect();
    pillars.ok_or_else(|| {
        let every = Pillar::EVERY.map(Pillar::name).join(", ");
        let Capability { name, pillars, .. } = row;
        let why = format!("“{name}” is for “{pillars}”. Write All, or some of {every}");
        refused(file, &why)
    })
}

/// The page.
pub(crate) fn page(there: &[Capability], planned: &[Capability]) -> Result<String, Failure> {
    let there = there.iter().map(capability);
    let mut features: Vec<_> = there
        .chain(planned.iter().map(plan))
        .collect::<Result<_, _>>()?;
    // What is planned stands with what is there, and the areas have the same order in every pillar.
    let order = areas(&features.iter().collect::<Vec<_>>());
    features.sort_by_key(|one| order.iter().position(|area| *area == one.area));
    let shared: Vec<_> = features.iter().filter(|one| one.is_shared()).collect();
    let of_pillars = Pillar::EVERY.map(|pillar| {
        let its = features.iter().filter(|one| !one.is_shared());
        let its: Vec<_> = its.filter(|one| one.is_for(pillar)).collect();
        let (name, is_for) = (pillar.name(), pillar.is_for());
        format!("## {name}\n\n{is_for}.\n\n{}\n", diagram(name, &its))
    });

    Ok(format!(
        "\
<!-- Generated by crates/xtask/src/feature_map.rs. Do not edit by hand. -->
<!-- Regenerate with `cargo xtask roadmap`; CI fails if this file is out of date. -->

# Feature map

What openrunic can do, what is planned, and which of its pillars each feature is for. The map is drawn from the
[capability map](emr-capabilities.md) and from [what is planned](planned-features.md): a feature moves on it when its row
moves there.

{legend}
What is planned has {parts} parts besides, each with an issue of its own. A figure such as (+3) in a picture says how many
a feature has, and [what is planned](planned-features.md) lists them.

## At a glance

{glance}
The figures say how many features of an area are available now. A feature that is for several pillars counts in each of
them.

{overview}
## How the pillars fit together

{TOGETHER}
What is drawn with dashes is planned.

## What today's pillars stand on

The same for hospitals, patients and developers.

{shared}
{pillars}## Every feature and its pillars

{every}",
        legend = legend(&features),
        parts = features.iter().map(|one| one.parts).sum::<usize>(),
        glance = glance(&features),
        overview = overview(&features),
        shared = diagram("All of them", &shared),
        pillars = of_pillars.concat(),
        every = every(&features),
    ))
}

/// What the marks mean, and how many features have each.
fn legend(features: &[Feature<'_>]) -> String {
    let count = |state| features.iter().filter(|one| one.state == state).count();
    let every = State::EVERY.into_iter();
    table(vec![
        column("State", false, every.clone().map(State::words)),
        column(
            "Meaning",
            false,
            every.clone().map(|one| one.means().to_owned()),
        ),
        column("Features", true, every.map(|one| count(one).to_string())),
    ])
}

/// The colours of the picture of everything. The ones it would get by itself cannot be told from a dark page.
const COLOURS: &str = "%%{init: {\"theme\": \"base\", \"themeVariables\": {\
    \"git0\": \"#8A5A2B\", \"gitBranchLabel0\": \"#FFFFFF\", \
    \"cScale1\": \"#2F7D4A\", \"cScaleLabel1\": \"#FFFFFF\", \
    \"cScale2\": \"#3B6EA8\", \"cScaleLabel2\": \"#FFFFFF\", \
    \"cScale3\": \"#7A5195\", \"cScaleLabel3\": \"#FFFFFF\", \
    \"cScale4\": \"#A3462F\", \"cScaleLabel4\": \"#FFFFFF\"}}}%%";

/// The pillars and their areas around the product, with how much of each is there.
fn glance(features: &[Feature<'_>]) -> String {
    let mut lines = [COLOURS, "mindmap", "  root((openrunic))"]
        .map(str::to_owned)
        .to_vec();
    for pillar in Pillar::EVERY {
        let its: Vec<_> = features.iter().filter(|one| one.is_for(pillar)).collect();
        lines.push(format!("    {}", pillar.name()));
        for area in areas(&its) {
            let of_area = || its.iter().filter(|one| one.area == area);
            let there = of_area().filter(|one| one.state == State::Now).count();
            lines.push(format!("      {area}, {there} of {}", of_area().count()));
        }
    }
    drawn(&lines)
}

/// The areas of some features, each once, in the order in which they come.
fn areas<'a>(features: &[&Feature<'a>]) -> Vec<&'a str> {
    let mut areas = Vec::new();
    for feature in features {
        if !areas.contains(&feature.area) {
            areas.push(feature.area);
        }
    }
    areas
}

/// The pillars, whom they are for, and how many features each has in every state.
fn overview(features: &[Feature<'_>]) -> String {
    let words = |title, of: fn(Pillar) -> &'static str| {
        let cells = Pillar::EVERY.into_iter();
        column(title, false, cells.map(|one| of(one).to_owned()))
    };
    let counts = State::EVERY.into_iter().map(|state| {
        let count = |pillar| {
            let its = features.iter().filter(|one| one.is_for(pillar));
            its.filter(|one| one.state == state).count().to_string()
        };
        column(state.name(), true, Pillar::EVERY.into_iter().map(count))
    });
    let first = [
        words("Pillar", Pillar::name),
        words("Whom it is for", Pillar::is_for),
    ];
    table(first.into_iter().chain(counts).collect())
}

/// What goes from one pillar to another. This is how the product is built and not how far it is, so it stands here and
/// nothing counts it.
const TOGETHER: &str = "\
```mermaid
%%{init: {\"flowchart\": {\"wrappingWidth\": 300}}}%%
flowchart TB
  hospitals[\"Hospitals<br/>the staff app\"]:::now
  patients[\"Patients<br/>the patient portal\"]:::now
  developers[\"Developers<br/>the API and its standards\"]:::now
  pharma[\"Pharma<br/>a workspace of its own\"]:::planned
  shared[\"What they stand on<br/>sign-in, permissions, separate practices, the audit trail, self-hosting\"]:::area
  hospitals -->|\"record, visits, messages, forms, bills\"| patients
  patients -->|\"answers, filled-in forms\"| hospitals
  developers <-->|\"FHIR R4, SMART apps, CDS Hooks, HL7 v2, X12, C-CDA\"| hospitals
  hospitals -.->|\"visits and results of a study\"| pharma
  pharma -.->|\"consent, questionnaires\"| patients
  pharma -.->|\"events, webhooks, exports\"| developers
  hospitals --- shared
  patients --- shared
  developers --- shared
  classDef area fill:#F3EFE6,stroke:#8A8272,color:#2B2A26
  classDef now fill:#E3F1E5,stroke:#2F7D4A,color:#12351B
  classDef planned fill:#E6EEF8,stroke:#3B6EA8,color:#14304F,stroke-dasharray:5 4
```
";

/// How the boxes of a pillar look. Each says what its words are drawn on and in, so that they can be read on a dark page.
const CLASSES: [&str; 6] = [
    "  classDef pillar fill:#2B2A26,stroke:#8A8272,color:#FFFFFF",
    "  classDef area fill:#F3EFE6,stroke:#8A8272,color:#2B2A26",
    "  classDef now fill:#E3F1E5,stroke:#2F7D4A,color:#12351B",
    "  classDef next fill:#FBF0D9,stroke:#A8741A,color:#3D2A08",
    "  classDef later fill:#ECECEC,stroke:#6B6B6B,color:#2B2B2B",
    "  classDef planned fill:#E6EEF8,stroke:#3B6EA8,color:#14304F,stroke-dasharray:5 4",
];

/// The features of a pillar as a tree: its areas, and in each what is there, what is next and what is planned.
fn diagram(title: &str, features: &[&Feature<'_>]) -> String {
    let mut lines = vec![
        // The name of a feature that is broken in two looks like two features.
        "%%{init: {\"flowchart\": {\"wrappingWidth\": 520}}}%%".to_owned(),
        "flowchart LR".to_owned(),
        format!("  pillar([\"{title}\"]):::pillar"),
    ];
    for (number, area) in areas(features).into_iter().enumerate() {
        lines.push(format!("  pillar --- a{number}[\"{area}\"]:::area"));
        for state in State::EVERY {
            let its = features.iter().filter(|one| one.area == area);
            let names = its.filter(|one| one.state == state).map(|one| one.drawn());
            let names: Vec<_> = names.collect();
            if !names.is_empty() {
                let (class, names) = (state.class(), names.join("<br/>"));
                let line = if state == State::Planned {
                    "-.-"
                } else {
                    "---"
                };
                lines.push(format!(
                    "  a{number} {line} a{number}{class}[\"{names}\"]:::{class}"
                ));
            }
        }
    }
    lines.extend(CLASSES.map(str::to_owned));
    drawn(&lines)
}

/// A name as it can stand between the quotes of a picture, where the marks of Markdown would be shown.
fn plain(name: &str) -> String {
    name.replace('`', "").replace('"', "#quot;")
}

fn drawn(lines: &[String]) -> String {
    format!("```mermaid\n{}\n```\n", lines.join("\n"))
}

/// A table for each area, which says of every feature how far it is and whom it is for.
fn every(features: &[Feature<'_>]) -> String {
    let all: Vec<_> = features.iter().collect();
    let tables = areas(&all).into_iter().map(|area| {
        let its = || features.iter().filter(move |one| one.area == area);
        let of_pillars = Pillar::EVERY.into_iter().map(|pillar| {
            let mark = move |one: &Feature<'_>| if one.is_for(pillar) { "✓" } else { "" };
            column(pillar.name(), false, its().map(mark).map(str::to_owned))
        });
        let first = [
            column("Feature", false, its().map(|one| one.name.clone())),
            column("State", false, its().map(|one| one.state.words())),
        ];
        let last = column("Described in", false, its().map(|one| one.source.clone()));
        let columns = first.into_iter().chain(of_pillars).chain([last]);
        format!("### {area}\n\n{}", table(columns.collect()))
    });
    tables.collect::<Vec<_>>().join("\n")
}
