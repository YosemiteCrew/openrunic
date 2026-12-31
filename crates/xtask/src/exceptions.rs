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
//!
//! A word beside a finding that tells a scanner to look away accepts it as well. It is on no list, so it is
//! refused, whatever reason is given with it, and so is a file with another list that a scanner would find by
//! itself. Only `nosec` may stand in Rust code, and it needs its date like an entry.
//!
//! This knows the lists in `SOURCES`, the words in `LOOK_AWAY` and the files in `UNDATED`, and nothing else. There
//! are scanners with another file for what they accept, and it does not ask for a date there.
//! docs/quality-gates.md says where the exceptions of each gate are.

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

/// What tells a scanner to look away from a line or from the ones after it. Capitals make no difference here.
///
/// A pair of brackets that does nothing keeps a word from being found in this list itself.
const LOOK_AWAY: [&str; 9] = [
    r"(?:trivy|tfsec):(?:\S*:)?ignore",
    r"hadolint\s+(?:global\s+)?ignore",
    r"zizmor:\s*ignore",
    r"gitleaks:(?:allow)",
    r"(?:NO)SONAR",
    r"(?:no)sem(?:grep)?\b",
    r"codeql\s*\[",
    r"lgtm\s*\[",
    r"NO-?AIKIDO",
];

/// The end of the name of a file in which a scanner finds more to accept by itself. No date is asked for in one, so none
/// may be there.
const UNDATED: [&str; 3] = ["deny.exceptions.toml", "trivy.yaml", ".gitleaksignore"];

/// Something that was accepted.
struct Accepted {
    file: String,
    line: usize,
    what: &'static str,
    id: String,
    /// When it is looked at again, if the comment above it says so.
    date: Option<Date>,
}

/// Looks at the lists of the scanners, and in every file for what tells one of them to look away.
/// `--today=YYYY-MM-DD` tells what will be due on another day.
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
    let (marked, refused) = marked(root)?;
    accepted.extend(marked);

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
    let mut problems = Vec::new();
    if !due.is_empty() {
        problems.push(format!(
            "exception-expiry: {} exception(s) need attention\n\n{}\
             Re-read each one: is the finding still unreachable, and has a fix been published\n\
             since? Then either delete the exception or renew it with a fresh date and a note\n\
             saying what you checked. Renewing without re-reading is the thing this prevents.",
            due.len(),
            due.concat()
        ));
    }
    if !refused.is_empty() {
        problems.push(format!(
            "exception-expiry: {} place(s) tell a scanner to look away\n\n{}\n\
             Nobody is told when it is time to read such a place again, so none is accepted, whatever\n\
             the reason. Correct what the scanner finds, or accept it where that is done for this\n\
             scanner. docs/quality-gates.md has the list of those places.",
            refused.len(),
            refused.concat()
        ));
    }
    if problems.is_empty() {
        println!(
            "exception-expiry: {} accepted finding(s), all current as of {today}.",
            accepted.len()
        );
        return Ok(());
    }
    Err(Failure::Found(problems.join("\n\n")))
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
///
/// Whatever a line of the list says has to end on it. Otherwise a scanner could still be in the middle of that
/// when a line comes which looks like the next key here, and it would go by the entries after it.
fn listed(text: &str, source: &Source) -> Result<Vec<Accepted>, Failure> {
    let lines: Vec<_> = text.lines().collect();
    let accepts = source.accepts;
    let mut accepted = Vec::new();
    // Whether a line further in is on the list. Before the first key at the top there is no telling.
    let mut is_listed = source.list.is_none().then_some(true);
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
            && (!line.starts_with([' ', '-']) || line.starts_with("---"))
        {
            // A key at the top, and the list goes on until the next one. An entry on the line of the
            // key itself would have no comment above it that is its own, and neither would one on the
            // line of `---`, with which a document can begin.
            key(line).is_some_and(|(name, value)| {
                let is_wanted = name.eq_ignore_ascii_case(list);
                is_listed = Some(is_wanted);
                let value = value.split('#').next().unwrap_or_default().trim();
                !is_wanted || matches!(value, "" | "[]")
            })
        } else if is_listed != Some(true) {
            // More about another key. Without one above it, this is the top itself, written further in.
            is_listed.is_some()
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
            key(about).is_some_and(|(_, value)| ends_here(value))
        };
        if !is_read {
            return Err(not_read(source, number, about));
        }
    }
    Ok(accepted)
}

/// Everything that a list in a TOML file accepts.
///
/// It begins with `name = [`, it ends with `]`, and every entry in between has a line of its own and ends on
/// it. That goes for every other list as well. If the end of one were missed, so would be the beginning of the
/// next. TOML has other ways of writing the same, and none of them is known here.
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
            (Some(_), _) => {
                let item = about.strip_suffix(',').unwrap_or(about);
                is_text(item, '"') || in_braces(item).is_some()
            }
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

/// Whether a value in a YAML file ends on its line. In quotes or in brackets it can go on in the next one, also
/// with something in front of them, as in `&name "` and `!!str "`.
fn ends_here(value: &str) -> bool {
    let value = value.trim();
    let is_plain = !value.starts_with(['"', '\'', '[', '{', '&', '!']);
    is_plain || is_text(value, '"') || is_text(value, '\'')
}

/// Whether this is a text in these quotes and nothing else. With another quote in it, it may end elsewhere.
fn is_text(item: &str, quote: char) -> bool {
    let inside = item.strip_prefix(quote);
    let inside = inside.and_then(|inside| inside.strip_suffix(quote));
    inside.is_some_and(|inside| !inside.contains([quote, '\\']))
}

/// What is in a table in a TOML file, if this is one table and nothing else.
fn in_braces(item: &str) -> Option<&str> {
    let inside = item.strip_prefix('{')?.strip_suffix('}')?;
    // Between three quotes a text can go on in the next line, and the last brace here would belong to it.
    let goes_on = inside.contains(r#"""""#) || inside.contains("'''");
    (!goes_on && !inside.contains(['{', '}'])).then_some(inside)
}

/// `- vulnerability: EXAMPLE-1`
fn vulnerability(line: &str) -> Option<&str> {
    let item = line.trim_start().strip_prefix('-')?.trim_start();
    let id = item.strip_prefix("vulnerability:")?;
    first_word(id).filter(|_| ends_here(id))
}

/// `{ id = "EXAMPLE-1", reason = "why" },`, or a package by the name of `crate`.
fn table(line: &str) -> Option<&str> {
    let line = line.trim();
    let inside = in_braces(line.strip_suffix(',').unwrap_or(line))?;
    let value = |name| Some(inside.split_once(name)?.1.split_once('"')?.0);
    value(" id = \"").or_else(|| value(" crate = \""))
}

/// What a line begins with, unless it is a comment.
fn first_word(line: &str) -> Option<&str> {
    let word = line.split_whitespace().next()?;
    (!word.starts_with('#')).then_some(word)
}

/// Everything that is accepted by a marker in the code, and every line and every file that is refused because it
/// tells a scanner to look away.
///
/// Either can be on any line of any file that is not a binary one. A list of the files would be kept by whoever
/// adds the next one, who is the very person that would have to know of the list.
fn marked(root: &Path) -> Result<(Vec<Accepted>, Vec<String>), Failure> {
    // Only at the start of a comment. A sentence about the marker is not one.
    let marker = Regex::new(r"(?://|/\*)\s*nosec(?-u:\b)")?;
    // It counts wherever it stands on the line, because not every scanner asks whether that is in a comment.
    // In backticks it is a word that a document explains, unless a comment can have begun before it. There a
    // scanner takes no notice of them.
    let words = LOOK_AWAY.join("|");
    let look_away = Regex::new(&format!(r"(?i)(?:(?:#|//|--|/\*).*?|^|[^`])({words})"))?;
    let files = blobs::tracked(root)?;
    let (mut accepted, mut refused) = (Vec::new(), Vec::new());
    for (file, text) in files.iter().zip(blobs::texts(root, &files)?) {
        if UNDATED.iter().any(|name| file.path.ends_with(name)) {
            refused.push(format!("  {}  a list without dates\n", file.path));
        }
        // An example of `nosec` in a document is not one, and `only-rust` refuses a script in any other language.
        let is_code = file.path.ends_with(".rs");
        let text = text.unwrap_or_default();
        let lines: Vec<_> = text.lines().collect();
        for (index, line) in lines.iter().enumerate() {
            let number = index + 1;
            if is_code && marker.is_match(line) {
                accepted.push(Accepted {
                    file: file.path.clone(),
                    line: number,
                    what: "scanner suppression",
                    id: "nosec".to_owned(),
                    date: date_above(&lines, index, "//", |line| marker.is_match(line)),
                });
            }
            if let Some(word) = look_away.captures(line).and_then(|found| found.get(1)) {
                refused.push(format!("  {}:{number}  {}\n", file.path, word.as_str()));
            }
        }
    }
    Ok((accepted, refused))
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
