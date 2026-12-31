//! What GitHub gives to a step, and where it reads what a step has to say.

use crate::Failure;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

/// A variable that the workflow may have set. An empty one was not: that is what a secret looks like that nobody has set.
#[must_use]
pub fn given(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// A variable that the workflow has to have set.
pub fn needed(name: &str) -> Result<String, Failure> {
    given(name).ok_or_else(|| Failure::CouldNotRun(format!("{name} is not set.")))
}

/// Tells the steps after this one something, as `steps.<id>.outputs.<name>`.
pub fn output(name: &str, value: &str) -> Result<(), Failure> {
    tell("GITHUB_OUTPUT", &entry(name, value)?)
}

/// Sets a variable for the steps after this one.
pub fn variable(name: &str, value: &str) -> Result<(), Failure> {
    tell("GITHUB_ENV", &entry(name, value)?)
}

/// Has the steps after this one look for programs in this folder first.
pub fn path(folder: &Path) -> Result<(), Failure> {
    tell("GITHUB_PATH", &format!("{}\n", folder.display()))
}

/// Adds Markdown to the page of this run.
pub fn summary(markdown: &str) -> Result<(), Failure> {
    tell("GITHUB_STEP_SUMMARY", &format!("{markdown}\n"))
}

/// A line break in a value would begin another entry, whatever its author wanted to say with it.
fn entry(name: &str, value: &str) -> Result<String, Failure> {
    if value.contains(['\n', '\r']) {
        let why = format!("The value of {name} has more than one line.");
        return Err(Failure::CouldNotRun(why));
    }
    Ok(format!("{name}={value}\n"))
}

/// Adds to the file whose place is in this variable.
fn tell(place: &str, text: &str) -> Result<(), Failure> {
    let file = needed(place)?;
    let opened = OpenOptions::new().create(true).append(true).open(&file);
    opened
        .and_then(|mut opened| opened.write_all(text.as_bytes()))
        .map_err(|error| Failure::CouldNotRun(format!("{place}: {error}")))
}

/// Says what is wrong, so that GitHub shows it on the page of the run.
pub fn error(text: &str) {
    println!("::error::{}", in_one_line(text));
}

/// The same about a file.
pub fn error_in(file: &str, text: &str) {
    let file = in_one_line(file).replace(':', "%3A").replace(',', "%2C");
    println!("::error file={file}::{}", in_one_line(text));
}

/// Says something that is worth knowing and not wrong.
pub fn notice(text: &str) {
    println!("::notice::{}", in_one_line(text));
}

/// GitHub reads one line, and puts the line breaks back.
fn in_one_line(text: &str) -> String {
    text.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}
