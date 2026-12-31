//! Running another program.

use crate::Failure;
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;

/// Runs a program with this on its standard input, and gives what it printed, or in its own words
/// why it failed.
///
/// The input is written while the output is read. A program that waits for its output to be read
/// does not read its input either, and two that wait for each other never end.
pub fn feed(program: &mut Command, input: &[u8]) -> Result<Vec<u8>, String> {
    let name = program.get_program().display().to_string();
    let mut running = program
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{name} did not start: {error}"))?;
    let stdin = running.stdin.take();
    let (told, ended) = thread::scope(|scope| {
        let telling = scope.spawn(move || stdin.map_or(Ok(()), |mut stdin| stdin.write_all(input)));
        let ended = running.wait_with_output();
        (telling.join(), ended)
    });
    let ended = ended.map_err(|error| format!("{name}: {error}"))?;
    if !ended.status.success() {
        let why = String::from_utf8_lossy(&ended.stderr);
        return Err(match why.trim() {
            "" => format!("{name}: {}", ended.status),
            why => why.to_owned(),
        });
    }
    match told {
        Ok(Ok(())) => Ok(ended.stdout),
        _ => Err(format!("{name} did not take all it was given")),
    }
}

/// What `jq` reads out of JSON: a text as it is, and anything else as JSON in one line.
pub fn jq(filter: &str, json: &[u8]) -> Result<String, Failure> {
    let mut jq = Command::new("jq");
    jq.args(["--raw-output", "--compact-output", filter]);
    let value = feed(&mut jq, json).map_err(Failure::CouldNotRun)?;
    Ok(String::from_utf8_lossy(&value).trim_end().to_owned())
}

/// What a program answered.
#[derive(Debug)]
pub struct Answer {
    /// Whether it succeeded.
    pub is_good: bool,
    /// Its exit code, when it ended by itself.
    pub code: Option<i32>,
    /// What it printed.
    pub said: String,
    /// What it complained about.
    pub complained: String,
}

/// Runs a program and gives what it answered, whatever became of it.
pub fn ask(program: &mut Command) -> Result<Answer, Failure> {
    let name = program.get_program().display().to_string();
    let ran = program
        .stdin(Stdio::null())
        .output()
        .map_err(|error| Failure::CouldNotRun(format!("{name} did not start: {error}")))?;
    Ok(Answer {
        is_good: ran.status.success(),
        code: ran.status.code(),
        said: String::from_utf8_lossy(&ran.stdout).into_owned(),
        complained: String::from_utf8_lossy(&ran.stderr).into_owned(),
    })
}

/// Runs a program that has to succeed, and gives what it printed.
pub fn said(program: &mut Command) -> Result<String, Failure> {
    let name = program.get_program().display().to_string();
    let answer = ask(program)?;
    if answer.is_good {
        return Ok(answer.said);
    }
    let why = answer.complained.trim();
    Err(Failure::CouldNotRun(format!("{name} failed: {why}")))
}

/// Runs a program that has to succeed, with everything it says in the log of the job.
pub fn run(program: &mut Command) -> Result<(), Failure> {
    let name = program.get_program().display().to_string();
    let ran = program
        .status()
        .map_err(|error| Failure::CouldNotRun(format!("{name} did not start: {error}")))?;
    if ran.success() {
        return Ok(());
    }
    Err(Failure::Found(format!("{name} did not succeed: {ran}.")))
}
