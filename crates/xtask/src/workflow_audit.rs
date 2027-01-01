//! Everything that zizmor finds in the workflows, for people to look at.
//!
//! A step of its own fails for a finding. It cannot make the report as well, because zizmor succeeds with a finding as soon
//! as it is asked for one of its formats for machines. So this has it look twice more: once for the report, and once
//! without the list of what is accepted, for the page of the run. There what was accepted stays in sight.

use crate::Failure;
use openrunic_ci::program::{self, Answer};
use openrunic_ci::runner;
use serde_json::Value;
use std::path::Path;
use std::process::Command;
use std::{fs, io};

/// Where the report goes, from the root. It is what the Security tab of GitHub shows.
const REPORT: &str = "target/reports/zizmor.sarif";

/// The task.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let report = zizmor(root, "--persona=pedantic --min-severity=low --format=sarif")?.said;
    // The step that hands it to GitHub may fail without the job failing, so what is wrong with it has to be said here.
    let sarif: Value = serde_json::from_str(&report).unwrap_or_default();
    let found = sarif.pointer("/runs/0/results").and_then(Value::as_array);
    if found.is_none() {
        let begin: String = report.chars().take(200).collect();
        let why = format!("zizmor was asked for SARIF and answered something else: {begin}");
        return Err(Failure::CouldNotRun(why));
    }
    let keep = || -> io::Result<()> {
        fs::create_dir_all(root.join("target/reports"))?;
        fs::write(root.join(REPORT), report)
    };
    keep().map_err(|error| Failure::CouldNotRun(format!("{REPORT}: {error}")))?;

    let all = zizmor(
        root,
        "--no-config --no-exit-codes --persona=pedantic --color=never",
    )?;
    let (files, found) = (all.complained, all.said.trim_end());
    let title = "Everything zizmor finds, with what is accepted in .github/zizmor.yml";
    runner::summary(&format!("## {title}\n```text\n{files}{found}\n```"))?;
    println!("workflow-audit: the report is {REPORT}, and everything is on the page of this run.");
    Ok(())
}

/// Has zizmor look at the workflows. It names the files on its error output, before it says what it has found.
fn zizmor(root: &Path, options: &str) -> Result<Answer, Failure> {
    let mut zizmor = Command::new("zizmor");
    zizmor
        .current_dir(root)
        .args(options.split(' '))
        .arg(".github/");
    let answer = program::ask(&mut zizmor)?;
    // When it has found nothing it says so.
    if answer.is_good && !answer.said.trim().is_empty() {
        return Ok(answer);
    }
    let why = answer.complained.trim();
    Err(Failure::CouldNotRun(format!(
        "`zizmor {options} .github/` did not say what it has found: {why}"
    )))
}
