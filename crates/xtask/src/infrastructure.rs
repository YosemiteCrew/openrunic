//! `infrastructure`: Trivy reads the files that say how a practice runs this, and finds nothing in them.
//!
//! It is given a folder with only these files in it, each at the path it has here. In the repository
//! itself it would try its rules on every YAML file there is.
//!
//! Trivy passes over a file it does not recognise, and nothing is found in that. So the Dockerfiles that
//! it has read have to be the ones that Git tracks.

use crate::{Failure, each};
use openrunic_ci::{program, runner};
use serde_json::Value;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{fs, io};

/// The Dockerfiles. Beside one there can be a file that says what stays out of its image, with a name
/// that begins in the same way.
const DOCKERFILES: [&str; 3] = ["*Dockerfile", "*Dockerfile.*", ":!*.dockerignore"];

/// What else Trivy has rules for: Terraform, and the folders for what runs in a cluster.
const OTHERS: [&str; 5] = ["*.tf", "deploy/*", "k8s/*", "kubernetes/*", "charts/*"];

/// Where the reports go, from the root, and the one that Trivy writes first.
const FOLDER: &str = "target/reports";
const REPORT: &str = "target/reports/trivy.json";

/// What Trivy is asked for: what it finds, and then the same as a table and as GitHub reads it.
const SCAN: &str = "config --format json --output target/reports/trivy.json --exit-code 1";
const TABLE: &str = "convert --format table target/reports/trivy.json";
const SARIF: &str =
    "convert --format sarif --output target/reports/trivy.sarif target/reports/trivy.json";

/// Shows everything that Trivy finds, and only then fails for it.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let could_not = |what: &str, why: &dyn Display| Failure::CouldNotRun(format!("{what}: {why}"));
    let folder = PathBuf::from(runner::needed("RUNNER_TEMP")?).join("infrastructure");
    let dockerfiles = each::fitting(root, &DOCKERFILES)?;
    let files = each::fitting(root, &[&DOCKERFILES[..], &OTHERS].concat())?;
    if files.is_empty() {
        let why = "there is no Dockerfile here, so this did not look in the right place.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }

    // One that is there already can have a file in it that is not here any more.
    let made = fs::create_dir(&folder);
    made.map_err(|error| could_not(&folder.display().to_string(), &error))?;
    for file in &files {
        copy(&root.join(file), &folder.join(file)).map_err(|error| could_not(file, &error))?;
    }
    // Trivy writes no report when it breaks off, and one of an earlier run would be taken for it.
    let report = root.join(REPORT);
    let emptied = fs::create_dir_all(root.join(FOLDER)).and_then(|()| fs::write(&report, ""));
    emptied.map_err(|error| could_not(REPORT, &error))?;

    // It looks for `.trivyignore` in the folder it is started in.
    let trivy = |arguments: &str| {
        let mut trivy = Command::new("trivy");
        trivy.current_dir(root).args(arguments.split(' '));
        trivy
    };
    let scanned = trivy(SCAN).arg(&folder).status();
    let scanned = scanned.map_err(|error| could_not("trivy did not start", &error))?;
    let report = fs::read(&report).map_err(|error| could_not(REPORT, &error))?;
    let report = serde_json::from_slice(&report).map_err(|error| could_not(REPORT, &error))?;
    program::run(&mut trivy(TABLE))?;
    program::run(&mut trivy(SARIF))?;

    let read = dockerfiles_in(&report);
    let mut problems = Vec::new();
    for file in &dockerfiles {
        if !read.contains(&file.as_str()) {
            problems.push(format!(
                "Trivy has not read {file}, and it finds nothing in a file that it has not read."
            ));
        }
    }
    for file in read {
        if !dockerfiles.iter().any(|known| known == file) {
            problems.push(format!(
                "Trivy has read {file} as a Dockerfile, and its name does not say that it is one."
            ));
        }
    }
    if !scanned.success() {
        problems.push(format!(
            "trivy did not succeed: {scanned}. What it has found is in the table above, and what is \
             accepted goes into .trivyignore."
        ));
    }
    if problems.is_empty() {
        println!(
            "infrastructure: Trivy was given {} file(s), has read every Dockerfile and finds nothing.",
            files.len()
        );
        return Ok(());
    }
    Err(Failure::Found(format!(
        "infrastructure: {}",
        problems.join("\ninfrastructure: ")
    )))
}

/// Copies a file, with the folders above it.
fn copy(from: &Path, to: &Path) -> io::Result<u64> {
    fs::create_dir_all(to.parent().unwrap_or(to))?;
    fs::copy(from, to)
}

/// The Dockerfiles that Trivy has read. There are rules that every Dockerfile meets, so one that meets
/// none was not read.
fn dockerfiles_in(report: &Value) -> Vec<&str> {
    let results = report.get("Results").and_then(Value::as_array);
    let results = results.into_iter().flatten().filter(|result| {
        let met = result.pointer("/MisconfSummary/Successes");
        result.get("Type").and_then(Value::as_str) == Some("dockerfile")
            && met.and_then(Value::as_u64).is_some_and(|met| met > 0)
    });
    results
        .filter_map(|result| result.get("Target")?.as_str())
        .collect()
}
