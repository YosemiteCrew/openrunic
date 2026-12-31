//! What Sonar is told says what is measured, and names no program to start.
//!
//! The scanner takes its settings from a file in this repository, and does so in a job that holds a token. There are
//! settings that have it start a program. So a file only has those that are on the list here. What it must not decide
//! at all, such as which server gets the token, is on the command line in ci.yaml.
//!
//! That job runs nothing that is written in this repository, and so not this either. It waits for the one that does,
//! and both check out the same commit.

use crate::{Failure, repo};
use regex::bytes::Regex;
use std::path::Path;

/// The projects in SonarQube Cloud, each by the crate that has its settings.
pub const PROJECTS: [&str; 3] = ["api", "web", "portal"];

/// A line is empty, or a comment, or one of these settings with its value, and all of it is ASCII that can be printed.
/// Otherwise something could end a line for the scanner and not for this.
const LINE: &str = concat!(
    r"^(#[ -~]*|sonar\.(projectKey|projectName|organization|sourceEncoding|sources|inclusions|exclusions|tests|",
    r"test\.(inclusions|exclusions)|coverage\.exclusions|cpd\.exclusions|rust\.lcov\.reportPaths|",
    r"issue\.ignore\.multicriteria[.a-zA-Z0-9]*)=[ -~]*)?$",
);

/// Where the settings of a project are, from the root.
#[must_use]
pub fn place(project: &str) -> String {
    format!("crates/{project}/sonar-project.properties")
}

/// Looks at the settings of every project as they are staged.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let allowed = Regex::new(LINE)?;
    let mut problems = String::new();
    for file in PROJECTS.map(place) {
        // For a link this is the name of what it leads to, which is no setting. What is there can be something else on
        // the machine that scans.
        let settings = repo::git(root, &["cat-file", "blob", &format!(":{file}")])?;
        if settings.is_empty() {
            let why = format!("there is nothing in {file}.");
            return Err(Failure::CouldNotRun(why));
        }
        for (index, line) in settings.split(|byte| *byte == b'\n').enumerate() {
            if !allowed.is_match(line) {
                let line = index + 1;
                println!(
                    "::error file={file},line={line}::crates/xtask/src/sonar_settings.rs has no such setting on its list."
                );
                problems += &format!("\n  {file}, line {line}");
            }
        }
    }
    if problems.is_empty() {
        println!("sonar-settings: they only say what is measured.");
        return Ok(());
    }
    Err(Failure::Found(format!(
        "sonar-settings: these lines are no setting that says what is measured:{problems}"
    )))
}
