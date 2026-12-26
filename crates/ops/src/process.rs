//! Runs other programs.
//!
//! None is started through a shell, so a file name or the name of a database can never be read as a
//! command. What one complains about is cleared of secrets before it becomes an error.

use std::{
    io::{self, Write, pipe},
    process::{Command, Stdio},
    thread,
};

use crate::Error;

/// What a secret comes after: the address of a database, or a setting with such a name.
const BEFORE_A_SECRET: [&str; 5] = [
    "postgresql://",
    "postgres://",
    "password=",
    "secret=",
    "token=",
];

/// Runs a program and answers with what it said. When it fails, `meaning` and what it complained
/// about become the error.
pub(crate) fn run(command: &mut Command, meaning: &'static str) -> Result<String, Error> {
    let output = command.output().map_err(not_started(command))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(failed(meaning, &output.stderr))
    }
}

/// Runs a program and passes on what it says while it says it, because five silent minutes look
/// like a hang. Answers whether it succeeded. `broken` is what it means when `output` takes no more.
pub(crate) fn stream(
    mut command: Command,
    output: &mut dyn Write,
    complaints: &mut (dyn Write + Send),
    broken: impl FnOnce(io::Error) -> Error,
) -> Result<bool, Error> {
    let started = pipe().and_then(|(says, out)| {
        let (complains, err) = pipe()?;
        command.stdin(Stdio::null()).stdout(out).stderr(err);
        Ok((says, complains, command.spawn()?))
    });
    let (mut says, mut complains, mut child) = started.map_err(not_started(&command))?;
    // It holds the other end of both pipes, so without this neither would ever end.
    drop(command);
    // When nobody listens any more, the program has to find out. Otherwise it would wait for ever. So
    // each pipe is closed as soon as what is in it cannot be passed on.
    let copied = thread::scope(|scope| {
        scope.spawn(move || io::copy(&mut complains, complaints));
        let copied = io::copy(&mut says, output);
        drop(says);
        copied
    });
    let ended = child.wait();
    copied.map_err(broken)?;
    Ok(ended.is_ok_and(|status| status.success()))
}

/// For `map_err`: this program could not be started.
pub(crate) fn not_started(command: &Command) -> impl FnOnce(io::Error) -> Error + use<> {
    let program = command.get_program().to_string_lossy().into_owned();
    |cause| Error::NotStarted(program, cause)
}

/// The error for a program that failed and said this about it.
pub(crate) fn failed(meaning: &'static str, complaint: &[u8]) -> Error {
    let complaint = redact(&String::from_utf8_lossy(complaint));
    Error::Failed(meaning, complaint.trim().to_owned())
}

/// A text without the secrets in it: the address of a database, and what a password, a secret or a
/// token is set to.
#[must_use]
pub fn redact(text: &str) -> String {
    let mut redacted = String::new();
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        let is_here = |before: &&&str| {
            let here = rest.get(..before.len());
            here.is_some_and(|here| here.eq_ignore_ascii_case(before))
        };
        let secret = BEFORE_A_SECRET.iter().find(is_here);
        let (shown, after) = rest.split_at(secret.map_or(next.len_utf8(), |before| before.len()));
        redacted.push_str(shown);
        rest = after;
        if secret.is_some() {
            redacted.push_str("<redacted>");
            rest = after_value(after);
        }
    }
    redacted
}

/// What comes after the value at the start of the text. One in quotes ends where they do, any other
/// at a blank or a quote. What is never closed takes everything with it.
fn after_value(text: &str) -> &str {
    let is_quote = |character: char| matches!(character, '"' | '\'');
    if let Some(quote) = text.chars().next().filter(|first| is_quote(*first)) {
        return text.splitn(3, quote).nth(2).unwrap_or_default();
    }
    let end = text.find(|next: char| next.is_whitespace() || is_quote(next));
    text.split_at(end.unwrap_or(text.len())).1
}
