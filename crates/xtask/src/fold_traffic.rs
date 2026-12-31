//! `fold-traffic`: a record of how often this repository is cloned and viewed.
//!
//! The service that counts keeps fourteen days and nothing else. Two snapshots taken a day apart have
//! thirteen days in common, so adding up their totals would come to about twice the truth, and
//! keeping only the last one would be a record of fourteen days for ever. So the record is kept by
//! date. A snapshot writes each of its days into it, and a day that is there already is replaced and
//! not added to, because the later figure is the more complete one.
//!
//! The totals begin with the day this first ran, and the summary says so. What was before that is
//! gone.
//!
//! The workflow checks the branch with the record out to `traffic-data`. Another job has asked for the
//! snapshots, with `cargo ci traffic ask`, and hands over the folder that they are in. So this has
//! nothing to do with a token.

use crate::Failure;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::{fs, io};

const FOLDER: &str = "traffic-data";

/// The figures of a day.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Day {
    /// How often it happened.
    pub count: u64,
    /// How many did it, on that day.
    pub uniques: u64,
}

/// The figures by date, which is written as `2026-01-31`.
pub type History = BTreeMap<String, Day>;

/// One of the two things that are counted. The badges are in the colours of the other ones in the
/// README of the repository.
struct Counted {
    title: &'static str,
    snapshot: &'static str,
    history: &'static str,
    badge: Badge,
    unique_badge: Badge,
}

struct Badge {
    file: &'static str,
    label: &'static str,
    colour: &'static str,
}

const COUNTED: [Counted; 2] = [
    Counted {
        title: "Clones",
        snapshot: "clones.json",
        history: "history/clones.json",
        badge: Badge {
            file: "badges/clones.json",
            label: "clones",
            colour: "C4552D",
        },
        unique_badge: Badge {
            file: "badges/cloners.json",
            label: "cloners",
            colour: "8C5E3C",
        },
    },
    Counted {
        title: "Views",
        snapshot: "views.json",
        history: "history/views.json",
        badge: Badge {
            file: "badges/views.json",
            label: "views",
            colour: "6B7A4F",
        },
        unique_badge: Badge {
            file: "badges/visitors.json",
            label: "visitors",
            colour: "A9714B",
        },
    },
];

/// Writes every day of a snapshot into a history, and gives how many of them changed it.
///
/// A snapshot that cannot be read has no days, and a day without both figures is left out. Taking
/// either for zero would lose a figure without anybody noticing.
pub fn fold(history: &mut History, snapshot: &str) -> usize {
    let snapshot: Value = serde_json::from_str(snapshot).unwrap_or_default();
    let days = snapshot.get("days").and_then(Value::as_array);
    let days = days.into_iter().flatten().filter_map(|day| {
        let date = day.get("timestamp")?.as_str()?.get(..10)?;
        let figure = |name: &str| day.get(name)?.as_u64();
        let figures = Day {
            count: figure("count")?,
            uniques: figure("uniques")?,
        };
        is_date(date).then(|| (date.to_owned(), figures))
    });
    days.filter(|(date, day)| history.insert(date.clone(), *day) != Some(*day))
        .count()
}

fn is_date(text: &str) -> bool {
    text.bytes().enumerate().all(|(place, letter)| match place {
        4 | 7 => letter == b'-',
        _ => letter.is_ascii_digit(),
    })
}

/// A figure the way a badge has room for it.
pub fn short(figure: u64) -> String {
    let in_tenths = |tenths: u64| format!("{}.{}", tenths / 10, tenths % 10);
    match figure {
        0..1_000 => figure.to_string(),
        1_000..10_000 => in_tenths((figure + 50) / 100) + "k",
        10_000..1_000_000 => format!("{}k", (figure + 500) / 1_000),
        _ => in_tenths((figure + 50_000) / 100_000) + "M",
    }
}

/// The task. It takes the snapshots from `clones.json` and `views.json` in the folder it is given, and
/// rewrites the histories, the badges and the summary in `traffic-data`.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let [snapshots] = arguments else {
        let why = "it needs the folder that clones.json and views.json are in.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    };
    let folder = root.join(FOLDER);
    let failed = |file: &str, why: &dyn std::fmt::Display| {
        Failure::CouldNotRun(format!("{FOLDER}/{file}: {why}"))
    };
    let write = |file: &str, text: String| {
        fs::write(folder.join(file), text).map_err(|error| failed(file, &error))
    };

    // Both are read before anything is written, so that one that cannot be read is still there.
    let mut histories = Vec::new();
    for counted in &COUNTED {
        let mut history = match fs::read_to_string(folder.join(counted.history)) {
            Ok(text) => {
                serde_json::from_str(&text).map_err(|error| failed(counted.history, &error))?
            }
            // There is none before the first run.
            Err(error) if error.kind() == io::ErrorKind::NotFound => History::new(),
            Err(error) => return Err(failed(counted.history, &error)),
        };
        let snapshot = Path::new(snapshots).join(counted.snapshot);
        let snapshot = fs::read_to_string(&snapshot)
            .map_err(|error| Failure::CouldNotRun(format!("{}: {error}", snapshot.display())))?;
        let changed = fold(&mut history, &snapshot);
        histories.push((counted, history, changed));
    }

    let mut rows = String::new();
    for (counted, history, changed) in &histories {
        let count: u64 = history.values().map(|day| day.count).sum();
        let uniques: u64 = history.values().map(|day| day.uniques).sum();
        write(counted.history, format!("{:#}\n", json!(history)))?;
        for (
            Badge {
                file,
                label,
                colour,
            },
            figure,
        ) in [(&counted.badge, count), (&counted.unique_badge, uniques)]
        {
            let badge = json!({
                "schemaVersion": 1,
                "label": label,
                "message": short(figure),
                "color": colour
            });
            write(file, format!("{badge:#}\n"))?;
        }
        let since = history.keys().next().map_or("-", String::as_str);
        let until = history.keys().next_back().map_or("-", String::as_str);
        let (title, days) = (counted.title, history.len());
        rows += &format!("| {title} | {count} | {uniques} | {since} | {until} | {days} |\n");
        let label = format!("{}:", counted.badge.label);
        println!("{label:<8}{count} total over {days} day(s), {changed} updated");
    }
    write("README.md", summary(&rows))
}

fn summary(rows: &str) -> String {
    format!(
        "\
# Traffic history

Generated by `.github/workflows/traffic.yml`. Do not edit by hand: every run rewrites it.

GitHub serves a rolling 14-day traffic window and discards the rest, so these totals start
when the job first ran rather than at the first commit.

| | Total | Daily-unique | First recorded | Last recorded | Days |
| --- | --- | --- | --- | --- | --- |
{rows}
Daily-unique is the sum of GitHub’s per-day unique counts. It is not the number of distinct
people over the whole period: somebody who clones on two days is unique on each of them.
"
    )
}
