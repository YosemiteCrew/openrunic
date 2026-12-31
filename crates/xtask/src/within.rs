//! `within`: a command that may take only so long.
//!
//! The documents promise an operator how long it takes at most to install this, and to get a practice back. CI does
//! both for real and holds them to it. How long it took is on the page of the run every time, so one can see it grow
//! before it is too long.

use crate::Failure;
use openrunic_ci::{program, runner};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// Runs a command with all it says. It has to succeed, and within the minutes that the document gives it.
pub fn run(_root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let usage = || {
        let usage = "usage: cargo xtask within <minutes> <document> -- <command>";
        Failure::CouldNotRun(usage.to_owned())
    };
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let [minutes, document, "--", command @ ..] = arguments.as_slice() else {
        return Err(usage());
    };
    let (Ok(budget), [name, words @ ..]) = (minutes.parse::<u32>(), command) else {
        return Err(usage());
    };
    let budget = Duration::from_mins(budget.into());
    // Without that page the result has nowhere to go, and nobody should learn it after half an hour.
    runner::needed("GITHUB_STEP_SUMMARY")?;

    let started = Instant::now();
    program::run(Command::new(name).args(words))?;
    let took = started.elapsed();

    let command = command.join(" ");
    let said = format!(
        "`{command}` took {} s. The budget is {} s.",
        took.as_secs(),
        budget.as_secs()
    );
    println!("{said}");
    runner::summary(&said)?;
    if took <= budget {
        return Ok(());
    }
    let why = format!("`{command}` took longer than the {minutes} minutes in {document}.");
    runner::error(&why);
    Err(Failure::Found(why))
}
