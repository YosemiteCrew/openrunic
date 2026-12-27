//! Every finding that was accepted and not fixed is looked at again by the date it was given.
//!
//! Whoever accepts a finding writes a comment above it with a reason, an owner and a date. Without this
//! check nobody asks for the date. The comment says November, nobody is told when November comes, and
//! the finding stays accepted for longer than the reason for it holds. That is worse than having no
//! date at all, because it looks as if somebody were keeping count. So a date that has passed fails the
//! build, and so does one that is missing, or the next entry would simply leave it out.
//!
//! A date that has passed does not say that the entry has to go. It says that somebody has to read it
//! again. Is the finding still out of reach, and is there a fix by now? Then the entry goes, or it gets
//! another date and a note of what was looked at.
//!
//! What this cannot read it refuses, and never passes over. An entry that a scanner goes by and this
//! check does not see is accepted for ever.

use crate::{Failure, blobs};
use jiff::{Timestamp, civil::Date, tz::Offset};
use regex::Regex;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// A file in which a scanner is told what to accept.
struct Source {
    file: &'static str,
    /// What an entry in it is.
    what: &'static str,
    /// The key that the list stands under, in a file that has more in it than one list.
    list: Option<&'static str>,
    /// What a line accepts, if it is an entry.
    accepts: fn(&str) -> Option<&str>,
}

/// All of them. A scanner that is no longer used takes its entry here along.
const SOURCES: [Source; 4] = [
    Source {
        file: ".grype.yaml",
        what: "vulnerability exception",
        list: Some("ignore"),
        accepts: vulnerability,
    },
    Source {
        file: ".trivyignore",
        what: "misconfiguration exception",
        list: None,
        accepts: first_word,
    },
    Source {
        file: "deny.toml",
        what: "vulnerability exception",
        list: Some("ignore"),
        accepts: table,
    },
    Source {
        file: "deny.toml",
        what: "licence exception",
        list: Some("exceptions"),
        accepts: table,
    },
];

/// How the files end in which a scanner looks for a marker. An example of one in a document is not one.
const CODE: [&str; 7] = ["rs", "ts", "tsx", "js", "jsx", "mjs", "cjs"];

/// Something that was accepted.
struct Accepted {
    file: String,
    line: usize,
    what: &'static str,
    id: String,
    /// When it is looked at again, if the comment above it says so.
    date: Option<Date>,
}

/// Looks at the lists of the scanners and at the markers in the code. `--today=YYYY-MM-DD` tells what
/// will be due on another day.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let today = match arguments {
        // The same day for everybody, wherever this runs.
        [] => Offset::UTC.to_datetime(Timestamp::now()).date(),
        [day]
            if let Some(day) = day.strip_prefix("--today=")
                && day.len() == "YYYY-MM-DD".len()
                && let Some(day) = date(day) =>
        {
            day
        }
        _ => {
            return Err(Failure::CouldNotRun(
                "the one thing it can be told is --today, and that must be YYYY-MM-DD".to_owned(),
            ));
        }
    };

    let mut accepted = Vec::new();
    for source in &SOURCES {
        let text = read(root, source.file)?;
        accepted.extend(match source.list {
            Some(list) if source.file.ends_with(".toml") => in_brackets(&text, source, list)?,
            _ => listed(&text, source)?,
        });
    }
    accepted.extend(marked(root)?);

    let mut due = Vec::new();
    for entry in &accepted {
        let why = match entry.date {
            Some(date) if date >= today => continue,
            Some(date) => format!("was due for re-review on {date}"),
            None => "carries no `Re-review by: YYYY-MM-DD` in the comment above it".to_owned(),
        };
        due.push(format!(
            "  {}:{}  {}\n    This {} {why}.\n\n",
            entry.file, entry.line, entry.id, entry.what
        ));
    }
    if due.is_empty() {
        println!(
            "exception-expiry: {} accepted finding(s), all current as of {today}.",
            accepted.len()
        );
        return Ok(());
    }
    Err(Failure::Found(format!(
        "exception-expiry: {} exception(s) need attention\n\n{}\
         Re-read each one: is the finding still unreachable, and has a fix been published\n\
         since? Then either delete the exception or renew it with a fresh date and a note\n\
         saying what you checked. Renewing without re-reading is the thing this prevents.",
        due.len(),
        due.concat()
    )))
}

/// What one of the lists says.
///
/// One that is not there is refused. It would look like one with nothing in it, and a list that was
/// given another name would never be looked at again.
fn read(root: &Path, file: &str) -> Result<String, Failure> {
    let path = root.join(file);
    fs::read_to_string(&path).map_err(|error| {
        // A link to nowhere is there. Somebody put it there, and what it led to is gone.
        let there = path.symlink_metadata();
        let is_gone = there.is_err_and(|error| error.kind() == ErrorKind::NotFound);
        Failure::CouldNotRun(if is_gone {
            format!(
                "{file} is named in SOURCES but is not in {}. Either the file was renamed and the \
                 list was not, or the scanner was dropped and its entry should go with it. A source \
                 that names nothing is not a source with no exceptions.",
                root.display()
            )
        } else {
            format!("cannot read {file}: {error}")
        })
    })
}

/// Everything that one of the lists accepts.
fn listed(text: &str, source: &Source) -> Result<Vec<Accepted>, Failure> {
    let lines: Vec<_> = text.lines().collect();
    let accepts = source.accepts;
    let mut accepted = Vec::new();
    let mut is_listed = source.list.is_none();
    for (index, line) in lines.iter().enumerate() {
        let about = line.trim();
        let number = index + 1;
        // A scanner may end a line at each of these as well. What stands behind one in a comment is an
        // entry to it, and would be a part of the comment here.
        if about.contains(['\r', '\u{85}', '\u{2028}', '\u{2029}']) {
            return Err(Failure::CouldNotRun(format!(
                "cannot parse {}:{number} - there is a line break in it that is not a plain one",
                source.file
            )));
        }
        if about.is_empty() || about.starts_with('#') {
            continue;
        }
        let is_read = if let Some(list) = source.list
            && !line.starts_with([' ', '-'])
        {
            // A key at the top, and the list goes on until the next one. An entry on the line of the
            // key itself would have no comment above it that is its own.
            key(line).is_some_and(|(name, value)| {
                is_listed = name.eq_ignore_ascii_case(list);
                let value = value.split('#').next().unwrap_or_default().trim();
                !is_listed || matches!(value, "" | "[]")
            })
        } else if !is_listed {
            true
        } else if let Some(id) = accepts(line) {
            accepted.push(Accepted {
                file: source.file.to_owned(),
                line: number,
                what: source.what,
                id: id.to_owned(),
                date: date_above(&lines, index, "#", |line| accepts(line).is_some()),
            });
            true
        } else {
            // More about the entry above, like `    fix-state: unknown`.
            key(about).is_some()
        };
        if !is_read {
            return Err(not_read(source, number, about));
        }
    }
    Ok(accepted)
}

/// Everything that a list in a TOML file accepts.
///
/// It begins with `name = [`, it ends with `]`, and every entry in between has a line of its own. TOML
/// has other ways of writing the same, and none of them is known here.
fn in_brackets(text: &str, source: &Source, wanted: &str) -> Result<Vec<Accepted>, Failure> {
    let lines: Vec<_> = text.lines().collect();
    let mut accepted = Vec::new();
    let mut list = None;
    for (index, line) in lines.iter().enumerate() {
        let about = line.trim();
        if about.is_empty() || about.starts_with('#') {
            continue;
        }
        let number = index + 1;
        let is_read = match (list, line.split_once(" = ")) {
            (Some(_), _) if *line == "]" => {
                list = None;
                true
            }
            (Some(list), _) if list == wanted => (source.accepts)(line).is_some_and(|id| {
                accepted.push(Accepted {
                    file: source.file.to_owned(),
                    line: number,
                    what: source.what,
                    id: id.to_owned(),
                    date: date_above(&lines, index, "#", |line| (source.accepts)(line).is_some()),
                });
                true
            }),
            (Some(_), _) => about.starts_with(['"', '{']),
            (None, Some((name, "["))) => {
                list = Some(name);
                is_name(name)
            }
            (None, Some((name, value))) => {
                is_name(name) && !value.starts_with('{') && (name != wanted || value == "[]")
            }
            (None, None) => {
                let section = line
                    .strip_prefix('[')
                    .and_then(|line| line.strip_suffix(']'));
                section.is_some_and(|section| section.split('.').all(is_name))
            }
        };
        if !is_read {
            return Err(not_read(source, number, about));
        }
    }
    Ok(accepted)
}

fn not_read(source: &Source, number: usize, about: &str) -> Failure {
    Failure::CouldNotRun(format!("cannot parse {}:{number} - {about}", source.file))
}

/// The two sides of a line like `name: value`. Another way of writing a key is not known here.
fn key(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once(':')?;
    is_name(name).then_some((name, value))
}

fn is_name(text: &str) -> bool {
    let is_plain = |letter: char| letter.is_ascii_alphanumeric() || letter == '-';
    text.starts_with(char::is_alphabetic) && text.chars().all(is_plain)
}

/// `- vulnerability: EXAMPLE-1`
fn vulnerability(line: &str) -> Option<&str> {
    let item = line.trim_start().strip_prefix('-')?.trim_start();
    first_word(item.strip_prefix("vulnerability:")?)
}

/// `{ id = "EXAMPLE-1", reason = "why" },`, or a package by the name of `crate`.
fn table(line: &str) -> Option<&str> {
    let line = line.trim();
    let inside = line.strip_suffix(',').unwrap_or(line);
    let inside = inside.strip_prefix('{')?.strip_suffix('}')?;
    let value = |name| Some(inside.split_once(name)?.1.split_once('"')?.0);
    let id = value(" id = \"").or_else(|| value(" crate = \""))?;
    // With another one on the same line, only the first would be found.
    (!inside.contains(['{', '}'])).then_some(id)
}

/// What a line begins with, unless it is a comment.
fn first_word(line: &str) -> Option<&str> {
    let word = line.split_whitespace().next()?;
    (!word.starts_with('#')).then_some(word)
}

/// Everything that is accepted by a marker in the code.
///
/// It can be on any line of any file. A list of the files would be kept by whoever adds the next one,
/// who is the very person that would have to know of the list.
fn marked(root: &Path) -> Result<Vec<Accepted>, Failure> {
    // Only at the start of a comment. A sentence about the marker is not one.
    let marker = Regex::new(r"(?://|/\*)\s*nosec(?-u:\b)")?;
    let mut files = blobs::tracked(root)?;
    files.retain(|file| {
        let ending = file.path.rsplit_once('.');
        ending.is_some_and(|(_, ending)| CODE.contains(&ending))
    });
    let mut accepted = Vec::new();
    for (file, text) in files.iter().zip(blobs::texts(root, &files)?) {
        let text = text.unwrap_or_default();
        let lines: Vec<_> = text.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            if marker.is_match(line) {
                accepted.push(Accepted {
                    file: file.path.clone(),
                    line: index + 1,
                    what: "scanner suppression",
                    id: "nosec".to_owned(),
                    date: date_above(&lines, index, "//", |line| marker.is_match(line)),
                });
            }
        }
    }
    Ok(accepted)
}

/// The date in the comment right above an entry.
///
/// Entries with nothing between them were accepted together, and what stands above the first is for
/// all of them. Anything else ends that, such as an empty line or another comment. Otherwise an entry
/// with a date would speak for whatever comes to stand below it.
fn date_above(
    lines: &[&str],
    index: usize,
    comment: &str,
    is_entry: impl Fn(&str) -> bool,
) -> Option<Date> {
    let above = lines.iter().take(index).rev();
    let comments = above
        .skip_while(|line| is_entry(line))
        .take_while(|line| line.trim_start().starts_with(comment));
    // Read from the top. This goes up, so that is the last one it comes to.
    let dates = comments.filter_map(|line| line.split("Re-review by:").skip(1).find_map(date));
    dates.last()
}

/// The date that a text begins with. One that is written in another way is none, and neither is one
/// that is in no calendar.
fn date(text: &str) -> Option<Date> {
    let text = text.trim_start().get(.."YYYY-MM-DD".len())?;
    let date: Date = text.parse().ok()?;
    (date.to_string() == text).then_some(date)
}
