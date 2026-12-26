//! The codec's tests.
//!
//! Most of them compare bytes. X12 is a wire format, the payer sees bytes, and a test that only checks
//! the object graph will happily pass while emitting a document no clearinghouse will accept. See
//! `tests/fixtures/README.md` for where the documents come from and how one may be changed.

mod acknowledgement;
mod authorisation;
mod claim;
mod claim_status;
mod domain;
mod eligibility;
mod envelope;
mod inputs;
mod reader;
mod remittance;
mod writer;

use chrono::{DateTime, NaiveDate, Utc};
use openrunic_x12::{Cents, Error, Segment, read_interchange};

/// What a test returns, so a document that will not read fails with the codec's own message.
type Outcome = Result<(), Error>;

/// Every well-formed document, with the transaction set it carries.
const WELL_FORMED: [(&str, &str); 23] = [
    ("837p-single-line", "837"),
    ("837p-multiple-lines", "837"),
    ("837p-dependent-patient", "837"),
    ("837p-secondary-coverage", "837"),
    ("837p-corrected-claim", "837"),
    ("837p-voided-claim", "837"),
    ("837p-full-provider-loops", "837"),
    ("270-coverage-inquiry", "270"),
    ("270-dependent-inquiry", "270"),
    ("835-full-payment", "835"),
    ("835-partial-payment", "835"),
    ("835-denial", "835"),
    ("835-reversal", "835"),
    ("835-stacked-adjustments", "835"),
    ("835-secondary-payer", "835"),
    ("277-accepted", "277"),
    ("277-rejected", "277"),
    ("999-accepted", "999"),
    ("999-rejected", "999"),
    ("271-active-coverage", "271"),
    ("271-inactive-coverage", "271"),
    ("278-authorisation-request", "278"),
    ("278-authorisation-response", "278"),
];

const MALFORMED: [&str; 3] = [
    "malformed-truncated-isa",
    "malformed-se-count",
    "malformed-control-mismatch",
];

fn fixtures() -> std::path::PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "tests", "fixtures"]
        .iter()
        .collect()
}

/// Reads one fixture verbatim. No trimming: byte-exact means byte-exact.
fn fixture(name: &str) -> String {
    let text = std::fs::read_to_string(fixtures().join(format!("{name}.edi")));
    text.unwrap_or_else(|error| format!("{name}: {error}"))
}

/// Swaps one piece of a document for another, or answers nothing at all when it is not there, so an
/// edit that stopped matching fails its test instead of passing it.
fn edit(document: &str, from: &str, to: &str) -> String {
    if document.contains(from) {
        document.replacen(from, to, 1)
    } else {
        String::new()
    }
}

/// The same, keeping SE01 honest about how many segments the document now has.
fn resize(document: &str, from: &str, to: &str) -> String {
    let edited = edit(document, from, to);
    let body = |text: &str| -> Option<usize> {
        let (_, rest) = text.split_once("~ST*")?;
        Some(rest.split_once("~SE*")?.0.matches('~').count() + 2)
    };
    let (Some(before), Some(after)) = (body(document), body(&edited)) else {
        return String::new();
    };
    edit(&edited, &format!("~SE*{before}*"), &format!("~SE*{after}*"))
}

fn error_of<T>(result: Result<T, Error>) -> String {
    result
        .err()
        .map_or_else(|| "succeeded".into(), |error| error.to_string())
}

fn kind_of<T>(result: Result<T, Error>) -> &'static str {
    result.err().map_or("succeeded", |error| error.kind())
}

/// The dotted path a refused input points at.
fn path_of<T>(result: Result<T, Error>) -> String {
    match result.err() {
        Some(Error::EncodePrecondition { path, .. }) => path,
        other => format!("{other:?}"),
    }
}

/// The value and the place an unreadable element was refused for.
fn invalid<T>(result: Result<T, Error>) -> Option<(String, Option<usize>, String)> {
    match result.err() {
        Some(Error::InvalidElement { at, value, .. }) => {
            Some((at.segment_tag, at.element_position, value))
        }
        _ => None,
    }
}

fn refused(tag: &str, position: usize, value: &str) -> Option<(String, Option<usize>, String)> {
    Some((tag.into(), Some(position), value.into()))
}

fn day(date: &str) -> NaiveDate {
    date.parse().unwrap_or_default()
}

fn instant(at: &str) -> DateTime<Utc> {
    at.parse().unwrap_or_default()
}

/// The body segments of a document's first transaction set.
fn body(document: &str, set: &'static str) -> Result<Vec<Segment>, Error> {
    read_interchange(document)?
        .transaction(set)
        .map(|found| found.segments.clone())
}

fn tagged<'a>(segments: &'a [Segment], tag: &str) -> Vec<&'a Segment> {
    segments
        .iter()
        .filter(|segment| segment.tag == tag)
        .collect()
}

/// One element of every segment with the given tag.
fn column<'a>(segments: &'a [Segment], tag: &str, position: usize) -> Vec<&'a str> {
    let found = tagged(segments, tag).into_iter();
    found.map(|segment| segment.simple(position)).collect()
}

/// One component, of one element, of every segment with the given tag.
fn components<'a>(
    segments: &'a [Segment],
    tag: &str,
    position: usize,
    component: usize,
) -> Vec<&'a str> {
    let found = tagged(segments, tag).into_iter();
    found
        .map(|segment| segment.component(position, component))
        .collect()
}

fn sum(amounts: impl IntoIterator<Item = Cents>) -> Cents {
    amounts.into_iter().sum()
}

/// The README is the only place that says what each document is for, so it has to say it of all of
/// them. Two with the same purpose would be one too many.
#[test]
fn every_fixture_is_documented_and_used() {
    let readme = std::fs::read_to_string(fixtures().join("README.md")).unwrap_or_default();
    let mut on_disk: Vec<String> = std::fs::read_dir(fixtures())
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|name| name.strip_suffix(".edi").map(str::to_owned))
        .collect();
    on_disk.sort();
    let mut listed: Vec<&str> = WELL_FORMED.iter().map(|(name, _)| *name).collect();
    listed.extend(MALFORMED);
    listed.sort_unstable();

    assert_eq!(on_disk, listed);
    let mut purposes = std::collections::BTreeSet::new();
    for name in listed {
        let mut rows = readme.lines().filter_map(|line| {
            let [_, document, _, purpose, _] = line.split('|').collect::<Vec<_>>()[..] else {
                return None;
            };
            (document.trim() == format!("`{name}`")).then(|| purpose.trim())
        });
        let purpose = rows.next().unwrap_or_default();
        assert!(purpose.len() > 40, "{name} has no description");
        assert!(purposes.insert(purpose), "{name} does nothing new");
    }
}
