//! No pull request brings in the name of an external product, or a commit that credits an assistant.
//!
//! This repository is public, and there is a list of product names that must never appear in it: not
//! in code, comments, tests, fixtures or documentation, and not in a commit message, the name of a
//! branch or the text of a pull request.
//!
//! # What this never does
//!
//! It never prints a name it found, or a piece of one, or the list. The log of a public repository is
//! published, so a check whose failure shows the names would be worse than none. A finding says which
//! surface, which file and which line. Whoever wrote the line knows what is on it. Only `hide` says what
//! is on the list, to GitHub alone, which shows none of it from then on.
//!
//! # Where the list is
//!
//! In two repository secrets, because committing it would publish what it is there to withhold. One is
//! the pattern. The other is what the pattern has to catch, so that the check can be tried before it is
//! believed. What it has to leave alone names nothing, and is in `forbidden-terms-allowed-prose.txt`.
//!
//! # Failing to look is not finding nothing
//!
//! A secret that is missing or cut short, a surface that is not there, a check that fails its own test:
//! each is exit code 2. Whoever reads that as clean has taken the check away.
//!
//! # How the workflow asks
//!
//! Each step of `forbidden-terms.yml` asks for one thing, in the order in which `run` has them. The
//! program is the one of the commit that a pull request is based on, and the workflow is the one of the
//! pull request. So a step can only ask for what is on `dev` and on `main` already, and nothing here gets
//! another name before both of them know the new one.

mod pull_request;

use crate::Failure;
use openrunic_ci::runner;
use regex::Regex;
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::path::Path;

/// The names that must not appear, as `acme|acme health`, in base64.
const PATTERN: &str = "FORBIDDEN_TERMS_PATTERN_B64";

/// Lines that the pattern has to catch, in base64.
const KNOWN: &str = "FORBIDDEN_TERMS_CORPUS_B64";

/// Lines of this repository that the pattern has to leave alone.
const PROSE: &str = include_str!("forbidden-terms-allowed-prose.txt");

/// What is read, by the name of the file it is in.
///
/// All of it, every time. A caller that can leave one out is a caller that will, and the answer would
/// still be that nothing was found.
const SURFACES: [&str; 6] = ["diff", "names", "messages", "branch", "title", "body"];

/// The one surface that is searched for a line crediting an assistant.
///
/// It holds the messages of the commits that a pull request brings in. The same line in the text of a
/// pull request is a quotation from somebody else's release notes, and only where it stands tells the
/// two apart. A branch that merges commits from elsewhere brings their messages in as well, and then
/// those are found. No branch here does that.
const MESSAGES: &str = "messages";

/// Kept apart from the lines that credit them, so that no line of this file is one.
const ASSISTANTS: &str = "claude|codex|copilot";

const NOT_WORDS: &str =
    "the pattern is not a plain alternation of literal words over [A-Za-z0-9 -]";

/// What a scan leaves beside the surfaces when it has read them all and found nothing.
const SCANNED: &str = "scanned";

/// What the workflow asks for, one after the other.
///
/// - `secrets`: whether both are there, and who can do something about it when they are not.
/// - `hide` has GitHub hide what they say in the log.
/// - `selftest --min-corpus <n>` tries the pattern on what it has to catch and on what it has to leave
///   alone.
/// - `fetch` gets the commits of the pull request, and `collect --dir <directory>` makes that folder and
///   writes down in it what they change and what the pull request says, one file for each surface.
/// - `scan --dir <directory>` reads those files.
/// - `scanned --dir <directory>`: whether that has happened, and nothing was found.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let why = match arguments.as_slice() {
        ["secrets"] => return are_there(),
        ["hide"] => return hide(&secret(PATTERN)?, &secret(KNOWN)?),
        ["selftest", "--min-corpus", least] if let Ok(least @ 1..) = least.parse() => {
            return self_test(&secret(PATTERN)?, &secret(KNOWN)?, PROSE, least);
        }
        ["selftest", ..] => {
            "selftest needs --min-corpus <n>, a positive integer written in the clear."
        }
        ["fetch"] => return pull_request::fetch(root),
        ["collect", "--dir", folder] => return pull_request::collect(root, Path::new(folder)),
        ["collect", ..] => "collect needs --dir <directory>, and makes it.",
        ["scan", "--dir", folder] => return scan(&secret(PATTERN)?, Path::new(folder)),
        ["scan", ..] => "scan needs --dir <directory> holding one file per surface.",
        ["scanned", "--dir", folder] => return was_scanned(Path::new(folder)),
        ["scanned", ..] => "scanned needs --dir <directory>, the one that was given to scan.",
        _ => {
            "Usage: cargo xtask forbidden-terms secrets | hide | selftest --min-corpus <n> | fetch | \
             collect --dir <directory> | scan --dir <directory> | scanned --dir <directory>"
        }
    };
    Err(Failure::CouldNotRun(why.to_owned()))
}

/// Says on the page of the run why this has not looked, since not everybody reads the log.
fn not_looked(why: &str) -> Result<(), Failure> {
    runner::error(why);
    Err(Failure::CouldNotRun(
        "nobody has looked for the names.".to_owned(),
    ))
}

/// Whether both secrets are there. Whoever reads the answer may be somebody from outside, who can do
/// nothing about any of it.
fn are_there() -> Result<(), Failure> {
    if [PATTERN, KNOWN]
        .iter()
        .all(|name| runner::given(name).is_some())
    {
        return Ok(());
    }
    not_looked(pull_request::why_without_secrets()?)
}

/// Has GitHub hide every line of both secrets from here on, and every name by itself.
///
/// By itself GitHub hides a secret as it was saved, and nothing that it says. Nothing else in this file
/// prints any of that, so this is the second lock on the same door.
fn hide(pattern: &str, known: &str) -> Result<(), Failure> {
    // GitHub takes what is printed here for an order, and shows none of it. Anybody else would show it.
    if runner::given("GITHUB_ACTIONS").is_none() {
        let why = "only GitHub hides what it is told to, and this is not a run of a workflow.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    // GitHub takes a carriage return by itself for the end of a line too, and would show what comes after it.
    let lines = [pattern, known].map(|text| text.split(['\n', '\r']));
    for line in lines.into_iter().flatten() {
        let many_names = line.contains('|').then_some(line);
        let texts = line.split('|').chain(many_names).map(trimmed);
        for text in texts.filter(|text| !text.is_empty()) {
            println!("::add-mask::{}", text.replace('%', "%25"));
        }
    }
    Ok(())
}

/// Whether everything in this folder was read, and nothing found.
///
/// A run that was started by hand has no pull request to read, and to end well would say that nothing was
/// found. It would end well too if a mistake in the workflow left the scan out. So what counts is what a
/// scan has left behind.
fn was_scanned(folder: &Path) -> Result<(), Failure> {
    if folder.join(SCANNED).is_file() {
        return Ok(());
    }
    not_looked("Nothing was read in this run, so it cannot say that nothing was found.")
}

/// What a secret says.
///
/// One that is missing or empty is refused. With an empty pattern nothing would ever be found, and
/// every pull request would be green.
fn secret(name: &str) -> Result<String, Failure> {
    let refused = |why: &str| Failure::CouldNotRun(format!("{name} {why}"));
    let encoded = std::env::var(name).unwrap_or_default();
    if encoded.trim().is_empty() {
        return Err(refused(
            "is unset or empty. The gate cannot run without it.",
        ));
    }
    let decoded = decoded(&encoded).ok_or_else(|| refused("is not valid base64."))?;
    let text = String::from_utf8_lossy(&decoded);
    match trimmed(&text) {
        "" => Err(refused(
            "decoded to nothing. A rotated or truncated secret is an error.",
        )),
        text => Ok(text.to_owned()),
    }
}

/// Reads base64 in either of its alphabets, with or without padding, in one line or in many.
fn decoded(encoded: &str) -> Option<Vec<u8>> {
    let letters: String = encoded.split_ascii_whitespace().collect();
    let mut bytes = Vec::new();
    // Every letter is worth six bits. What has not filled a byte yet is held back.
    let (mut held, mut bits) = (0_u32, 0);
    for letter in letters.trim_end_matches('=').bytes() {
        let worth = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        held = held * 64 + u32::from(worth);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push(u8::try_from(held >> bits).ok()?);
            held %= 1 << bits;
        }
    }
    // One letter by itself is less than a byte, so something was cut off.
    (bits != 6).then_some(bytes)
}

/// The text without the space around it. A byte-order mark at the start of a file is space too.
fn trimmed(text: &str) -> &str {
    text.trim_matches(|letter: char| letter.is_whitespace() || letter == '\u{feff}')
}

/// The entries of a list, each with its line. An empty line is not one, and neither is a comment.
fn entries(list: &str) -> impl Iterator<Item = (usize, &str)> {
    let lines = (1..).zip(list.split('\n').map(trimmed));
    lines.filter(|(_, entry)| !entry.is_empty() && !entry.starts_with('#'))
}

/// The names to look for, in small letters.
struct Names(Vec<String>);

impl Names {
    /// Reads a pattern: words of letters, digits, spaces and hyphens, with a `|` between them.
    ///
    /// Anything else is refused. A pattern of this shape finds what `grep -iE` finds with it, and every
    /// name in it can be counted, and tried by itself. A pattern that needs more than this has to
    /// change what is written here, on purpose.
    fn read(pattern: &str) -> Option<Self> {
        let is_plain = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, ' ' | '-');
        let names: Vec<_> = pattern.split('|').map(str::to_ascii_lowercase).collect();
        let are_words = names
            .iter()
            .all(|name| !name.is_empty() && name.chars().all(is_plain));
        are_words.then_some(Self(names))
    }

    /// Whether one of them is in a text, in small or in capital letters.
    ///
    /// Only A to Z have both here. Some letters of other alphabets count as a K or an S in some
    /// programs and not in others, and the pattern has to mean the same to all of them.
    fn are_in(&self, text: &str) -> bool {
        let text = text.to_ascii_lowercase();
        self.0.iter().any(|name| text.contains(name))
    }
}

/// Tries the pattern before anything is said about a pull request.
///
/// Without this a secret that is cut short or out of date is a check that is always green. There have to
/// be at least so many known lines, a number that is written down where everybody can see it.
///
/// What is wrong is told by position and never by what stands there.
pub fn self_test(pattern: &str, known: &str, prose: &str, least: usize) -> Result<(), Failure> {
    let known = known.to_ascii_lowercase();
    let known: Vec<_> = entries(&known).map(|(_, entry)| entry).collect();
    let mut problems = Vec::new();
    if known.len() < least {
        problems.push(format!(
            "the must-block corpus decoded to {} entries, fewer than the {least} this workflow \
             expects: the secret is truncated, rotated or stale",
            known.len()
        ));
    }
    if let Some(names) = Names::read(pattern) {
        // A name that catches no known line is guarded by nothing. It may as well have a typing error
        // in it. Counting cannot see that when three of the lines are for one name.
        let idle = (1..)
            .zip(&names.0)
            .filter(|(_, name)| !known.iter().any(|line| line.contains(*name)));
        if let Some(positions) = numbers(idle.map(|(position, _)| position)) {
            problems.push(format!(
                "the must-block corpus exercises no entry for the pattern's alternative(s) at \
                 position(s) {positions}: nothing checks that they match anything"
            ));
        }
        // One line can hold every name, so this is another question. A line for each is what makes the
        // positions above readable for whoever looks after the two lists.
        if known.len() < names.0.len() {
            problems.push(format!(
                "the pattern claims {} alternatives and the must-block corpus has {} entries, so at \
                 least one alternative is checked by nothing",
                names.0.len(),
                known.len()
            ));
        }
        let missed = (1..).zip(&known).filter(|(_, line)| !names.are_in(line));
        if let Some(positions) = numbers(missed.map(|(position, _)| position)) {
            problems.push(format!(
                "the pattern does not match must-block corpus entries at position(s) {positions}"
            ));
        }
        let tripped = entries(prose).filter(|(_, line)| names.are_in(line));
        if let Some(lines) = numbers(tripped.map(|(line, _)| line)) {
            problems.push(format!(
                "the pattern matches this repository's own prose at \
                 crates/xtask/src/forbidden-terms-allowed-prose.txt line(s) {lines}: it is too broad, \
                 and a gate that fires on ordinary documentation is a gate somebody switches off"
            ));
        }
    } else {
        problems.push(format!(
            "{NOT_WORDS}. Only in that shape can its alternatives be counted and tried one by one, and \
             mean the same to every program that reads it. Rewrite the pattern"
        ));
    }

    if problems.is_empty() {
        println!(
            "forbidden-terms: armed - pattern compiled, {} known positives all matched, {} lines of \
             this repository's own prose all clean.",
            known.len(),
            entries(prose).count()
        );
        return Ok(());
    }
    Err(Failure::CouldNotRun(format!(
        "The guard failed its own self-test and has reported nothing about this pull request.\n\
         forbidden-terms: {}",
        problems.join("\nforbidden-terms: ")
    )))
}

/// These numbers as `2, 3`, or nothing when there are none.
fn numbers(numbers: impl Iterator<Item = usize>) -> Option<String> {
    let numbers: Vec<_> = numbers.map(|number| number.to_string()).collect();
    (!numbers.is_empty()).then(|| numbers.join(", "))
}

/// Where a surface has one of the names in it.
fn named_in(names: &Names, surface: &str, text: &str) -> Result<Vec<String>, Failure> {
    if surface != "diff" {
        return Ok(places(surface, text, |text| names.are_in(text)).collect());
    }
    let lines = added(text)?.into_iter();
    let lines = lines.filter(|(_, _, text)| names.are_in(text));
    let found = lines.map(|(file, line, _)| {
        // The file may be called by one of the names, and then that is not printed either.
        let file = match names.are_in(file) {
            true => "(named after one)",
            false => file,
        };
        format!("  [{surface}] {file}:{line}\n")
    });
    Ok(found.collect())
}

/// The lines of a surface for which this is so.
fn places(surface: &str, text: &str, is_so: impl Fn(&str) -> bool) -> impl Iterator<Item = String> {
    let lines = (1..).zip(text.split('\n'));
    let lines = lines.filter(move |(_, text)| is_so(text));
    lines.map(move |(line, _)| format!("  [{surface}] entry {line}\n"))
}

/// Looks for the names in every surface, and in the messages for a line that credits an assistant. Only
/// when it has read all of them and found nothing does it leave behind that it has.
pub fn scan(pattern: &str, folder: &Path) -> Result<(), Failure> {
    let refused = |why| Err(Failure::CouldNotRun(why));
    let Some(names) = Names::read(pattern) else {
        return refused(format!(
            "{NOT_WORDS}, and this scan will not run an unconstrained expression over pull-request text"
        ));
    };
    // Without a name behind it, `Co-authored-by` thanks a person who worked on the commit.
    let credit = Regex::new(&format!(
        "(?i)co-authored-by:.*(?:{ASSISTANTS})\
         |generated (?:with|by).*(?:{ASSISTANTS})\
         |(?:{ASSISTANTS}) code\
         |made with (?:{ASSISTANTS})\
         |\u{1F916} generated"
    ))?;
    let Some(folder) = folder.canonicalize().ok().filter(|folder| folder.is_dir()) else {
        return refused(format!(
            "Cannot read the surface directory {}.",
            folder.display()
        ));
    };

    let (mut named, mut credited) = (Vec::new(), Vec::new());
    for surface in SURFACES {
        let text = read(&folder, surface)?;
        named.extend(named_in(&names, surface, &text)?);
        if surface == MESSAGES {
            credited.extend(places(surface, &text, |text| credit.is_match(text)));
        }
    }

    // Two things can be wrong, and each is put right somewhere else, so each says which it is.
    let mut blocked = Vec::new();
    if !named.is_empty() {
        blocked.push(format!(
            "forbidden-terms: BLOCKED - a named external product appears on {} line(s).\n\n{}\n\
             This repository is public. The names on this list must not appear in code, comments,\n\
             tests, fixtures, docs, commit messages, branch names or pull-request text.\n\
             Describe the behaviour and the clinical need instead.\n\n\
             The match itself is deliberately not printed: this log is public.",
            named.len(),
            named.concat()
        ));
    }
    if !credited.is_empty() {
        blocked.push(format!(
            "forbidden-terms: BLOCKED - an AI-attribution trailer appears in {} commit-message \
             line(s) this pull request introduces.\n\n{}\n\
             Commits here carry no AI-attribution footer. The line is in a commit MESSAGE, so\n\
             a change to the working tree will not clear it: amend the commit, or rebase the\n\
             branch, and force-push.\n\n\
             The entry number is the line within the '{MESSAGES}' surface, which is\n\
             every introduced commit message concatenated in log order.",
            credited.len(),
            credited.concat()
        ));
    }
    if !blocked.is_empty() {
        return Err(Failure::Found(blocked.join("\n\n")));
    }
    // The last step of the workflow asks for this, and does not go by how the scan ended.
    fs::write(folder.join(SCANNED), "")
        .map_err(|error| Failure::CouldNotRun(format!("{SCANNED} cannot be made: {error}")))?;
    println!(
        "forbidden-terms: clean - {} surfaces read, no named external product on any of them, no \
         AI-attribution trailer on the '{MESSAGES}' surface.",
        SURFACES.len()
    );
    Ok(())
}

/// What a surface says, without its zeros. Some programs save a text with one of them behind every letter.
fn read(folder: &Path, surface: &str) -> Result<String, Failure> {
    let contents = plain(&folder.join(surface));
    let folder = folder.display();
    match contents {
        Ok(Some(contents)) => Ok(String::from_utf8_lossy(&contents).replace('\0', "")),
        Ok(None) => Err(Failure::CouldNotRun(format!(
            "The '{surface}' surface is not a regular file. A surface must be a plain file in {folder}."
        ))),
        Err(error) => Err(Failure::CouldNotRun(format!(
            "Cannot read the '{surface}' surface from {folder}: {error}"
        ))),
    }
}

/// What a plain file holds, and nothing when something else is in its place.
///
/// A link is something else. Following it would be a report on a file that nobody collected, and that
/// may well be clean. The file that is read has to be the one that was looked at, because one can be
/// put in the place of the other in between.
fn plain(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let there = path.symlink_metadata()?;
    if there.is_file() {
        let mut file = File::open(path)?;
        if is_same(&there, &file.metadata()?) {
            let mut contents = Vec::new();
            file.read_to_end(&mut contents)?;
            return Ok(Some(contents));
        }
    }
    Ok(None)
}

#[cfg(unix)]
fn is_same(one: &Metadata, other: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (one.dev(), one.ino()) == (other.dev(), other.ino())
}

/// Elsewhere a file has nothing to be known by, and what cannot be told apart is refused.
#[cfg(not(unix))]
fn is_same(_: &Metadata, _: &Metadata) -> bool {
    false
}

/// The lines that a diff adds, each with its file and the line it is on there.
///
/// A line that is taken out is not one of them. Taking a name out is the remedy.
///
/// The name of a file and an added line can look the same. `+++ b/a.md` is the name of a file, and
/// `+++ a` is also how a line is added that itself starts with `++ `. Where it stands tells them apart:
/// the header of a hunk says how many lines the hunk has, and until all of them have come nothing is a
/// header. Mistaken for one, the line would not be searched, and it would be printed as a file name.
fn added(diff: &str) -> Result<Vec<(&str, u64, &str)>, Failure> {
    const UNKNOWN: &str = "(unknown file)";
    let hunk = Regex::new(r"^@@ -[0-9]+(?:,([0-9]+))? \+([0-9]+)(?:,([0-9]+))? @@")?;
    let mut added = Vec::new();
    let mut file = UNKNOWN;
    // How many lines the hunk still has of the old file and of the new one, and where it is in the new.
    let (mut old, mut new, mut line) = (0_u64, 0_u64, 0_u64);
    for text in diff.split('\n') {
        if let Some(header) = hunk.captures(text) {
            // A number that is left out is one. A number too long to be read is taken for endless,
            // because then everything after it is searched.
            let number = |group| {
                let digits = header.get(group);
                digits.map_or(1, |digits| {
                    digits.as_str().parse().unwrap_or(u32::MAX).into()
                })
            };
            (old, line, new) = (number(1), number(2), number(3));
        } else if old == 0 && new == 0 {
            if let Some(name) = text.strip_prefix("+++ ") {
                let name = name.trim();
                let name = name.strip_prefix("b/").unwrap_or(name);
                file = if matches!(name, "" | "/dev/null") {
                    UNKNOWN
                } else {
                    name
                };
            }
        } else if let Some(text) = text.strip_prefix('+') {
            added.push((file, line, text));
            line += 1;
            new = new.saturating_sub(1);
        } else if text.starts_with('-') {
            old = old.saturating_sub(1);
        } else if !text.starts_with('\\') {
            // A line of both files. One that starts with a backslash is of neither: it is where Git
            // says that a file does not end with a line break.
            line += 1;
            old = old.saturating_sub(1);
            new = new.saturating_sub(1);
        }
    }
    Ok(added)
}
