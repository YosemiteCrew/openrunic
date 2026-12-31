//! Makes a release of a version: two tags, two releases on GitHub, and what belongs to them.
//!
//! `.github/workflows/release.yml` takes the steps in here one after the other. The first four only look whether the
//! version can be released, and RELEASING.md says how to get there. Each of the others looks before it acts. So a
//! release that broke off goes on where it stopped when it is started again, and one that is complete stays as it is.

use crate::Failure;
use crate::program::{self, ask, feed, said};
use crate::runner::{error_in, needed};
use std::fs;
use std::process::Command;

/// What has a tag, a release and an image of its own. All of them come from the same commit.
const COMPONENTS: [&str; 2] = ["api", "web"];

/// Whoever considers a version for a practice has to read what it lacks together with what is new.
const MISSING: &str = "## What this release does not do";

/// The task. It is told which step to take and, unless that one is about the commit alone, for which version.
pub fn run(arguments: &[String]) -> Result<(), Failure> {
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["passed"] => passed(),
        [_, version] if !is_version(version) => Err(Failure::Found(format!(
            "'{version}' is not a version like 0.6.0."
        ))),
        ["version", _] => from_main(),
        ["crates", version] => crates(version),
        ["notes", version] => notes(version),
        ["tags", version] => tags(version),
        ["publish", version] => publish(version),
        ["start", version] => start(version),
        _ => Err(Failure::CouldNotRun(
            "it needs `passed`, or one of version, crates, notes, tags, publish and start with a version."
                .to_owned(),
        )),
    }
}

fn is_version(text: &str) -> bool {
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|sign| sign.is_ascii_digit());
    text.split('.').count() == 3 && text.split('.').all(is_number)
}

/// The tag of each component, in the order they are in above.
fn tags_of(version: &str) -> [String; 2] {
    COMPONENTS.map(|component| format!("{component}-v{version}"))
}

/// Where the notes of a version are, from the root.
fn notes_of(version: &str) -> String {
    format!("docs/releases/{version}.md")
}

fn from_main() -> Result<(), Failure> {
    let started = needed("GITHUB_REF")?;
    if started == "refs/heads/main" {
        return Ok(());
    }
    Err(Failure::Found(format!(
        "This run was started from {started}. A release is only made from main."
    )))
}

/// Every crate has this version. Nothing takes it from a tag. It is what the programs say of themselves, and what the
/// lists of packages say of them.
fn crates(version: &str) -> Result<(), Failure> {
    let mut cargo = Command::new("cargo");
    let answer = said(cargo.args(["metadata", "--no-deps", "--format-version", "1"]))?;
    let mut jq = Command::new("jq");
    jq.args(["--raw-output", r#".packages[] | "\(.name) is \(.version)""#]);
    let all = feed(&mut jq, answer.as_bytes()).map_err(Failure::CouldNotRun)?;
    let all = String::from_utf8_lossy(&all);
    if all.is_empty() {
        let why = "cargo names no crate, so there is nothing to compare.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    let right = format!(" is {version}");
    let wrong: Vec<_> = all.lines().filter(|line| !line.ends_with(&right)).collect();
    if wrong.is_empty() {
        return Ok(());
    }
    Err(Failure::Found(format!(
        "Not everything is {version}. Change it on dev and promote that first.\n{}",
        wrong.join("\n")
    )))
}

fn notes(version: &str) -> Result<(), Failure> {
    let file = notes_of(version);
    let notes = fs::read(&file).unwrap_or_default();
    if notes.is_empty() {
        return Err(Failure::Found(format!(
            "{file} is not there or is empty. Write it on dev and promote that first."
        )));
    }
    let mut lines = notes.split(|sign| *sign == b'\n');
    if lines.any(|line| line == MISSING.as_bytes()) {
        return Ok(());
    }
    error_in(&file, &format!("There is no section '{MISSING}'."));
    Err(Failure::Found(format!(
        "{file} does not say what is missing. Write that on dev and promote it first."
    )))
}

/// What has to have passed on the commit that is released.
///
/// Nothing that a release starts makes one of the first two, so their names are enough. The packages are looked at again
/// from its tags, which are on this commit too. So that a release can be started a second time, only the run for the push
/// to main counts for them.
fn passed() -> Result<(), Failure> {
    let (repository, commit) = (needed("GITHUB_REPOSITORY")?, needed("GITHUB_SHA")?);
    let has_passed = |check: &str, place: &str, fields: &[&str], runs: &str| {
        let mut gh = Command::new("gh");
        let place = format!("repos/{repository}/{place}");
        gh.args(["api", "--method", "GET", &place]);
        gh.args(fields.iter().flat_map(|field| ["-f", field]));
        let every = format!(r#"[.{runs}[] | .conclusion // "not finished"] | unique | join(", ")"#);
        let conclusions = said(gh.args(["--jq", &every]))?;
        let instead = match conclusions.trim() {
            "success" => return Ok(()),
            "" => "it has not run",
            conclusions => conclusions,
        };
        Err(Failure::Found(format!(
            "{check} on {commit}: {instead}. Wait for it, or put it right on dev."
        )))
    };
    for check in ["CI Required", "Detect secrets (Gitleaks)"] {
        let place = format!("commits/{commit}/check-runs");
        has_passed(
            check,
            &place,
            &[&format!("check_name={check}")],
            "check_runs",
        )?;
    }
    has_passed(
        "Supply Chain",
        "actions/workflows/supply-chain.yml/runs",
        &[&format!("head_sha={commit}"), "event=push", "branch=main"],
        "workflow_runs",
    )
}

/// Makes the tags on the commit of this run, once it is known that none of them is on another.
fn tags(version: &str) -> Result<(), Failure> {
    let (repository, commit) = (needed("GITHUB_REPOSITORY")?, needed("GITHUB_SHA")?);
    let mut missing = Vec::new();
    for tag in tags_of(version) {
        let place = format!("repos/{repository}/git/ref/tags/{tag}");
        let answer = ask(Command::new("gh").args(["api", &place, "--jq", ".object.sha"]))?;
        let there = answer.said.trim();
        // For a tag that is not there, gh prints the answer and fails. What it printed only counts when it did not.
        // Should it have failed for another reason, GitHub refuses below to make a tag that is there.
        if !answer.is_good || there.is_empty() {
            missing.push(tag);
        } else if there == commit {
            println!("{tag} is at {commit} already.");
        } else {
            return Err(Failure::Found(format!(
                "{tag} is at {there}, which is another commit. A tag that was published is never moved."
            )));
        }
    }
    for tag in missing {
        let mut gh = Command::new("gh");
        gh.args(["api", &format!("repos/{repository}/git/refs")]);
        gh.args(["-f", &format!("ref=refs/tags/{tag}")]);
        gh.args(["-f", &format!("sha={commit}"), "--silent"]);
        program::run(&mut gh)?;
        println!("Made {tag} at {commit}.");
    }
    Ok(())
}

/// Publishes the releases that are not there. The notes are in that of the API, and the other one says so.
fn publish(version: &str) -> Result<(), Failure> {
    let repository = needed("GITHUB_REPOSITORY")?;
    let [api, web] = tags_of(version);
    let see_api = format!(
        "The `web` image, from the same commit as [{api}](https://github.com/{repository}/releases/tag/{api}), \
         which has the notes."
    );
    for (tag, title, its_own) in [
        (
            web,
            format!("openrunic web {version}"),
            ["--latest=false", "--notes", &see_api],
        ),
        (
            api,
            format!("openrunic {version}"),
            ["--latest", "--notes-file", &notes_of(version)],
        ),
    ] {
        let mut gh = Command::new("gh");
        let answer = ask(gh.args([
            "release", "view", &tag, "--json", "isDraft", "--jq", ".isDraft",
        ]))?;
        if !answer.is_good {
            // Should gh have failed for another reason than that there is none, GitHub refuses to make a second one.
            let mut gh = Command::new("gh");
            gh.args(["release", "create", &tag, "--verify-tag", "--title", &title]);
            program::run(gh.args(its_own))?;
        } else if answer.said.trim() == "false" {
            println!("{tag} is published already.");
        } else {
            return Err(Failure::Found(format!(
                "The release {tag} is there, and GitHub does not say that it is published. If it is a draft, delete it \
                 and run this again."
            )));
        }
    }
    Ok(())
}

/// Starts the two workflows that belong to a release, for each tag.
///
/// Only while one of their files is missing. Those are the last thing either of them does, so when all are there it has
/// finished.
fn start(version: &str) -> Result<(), Failure> {
    for (component, tag) in COMPONENTS.iter().zip(tags_of(version)) {
        // A file whose upload broke off is not among them.
        let mut gh = Command::new("gh");
        gh.args(["release", "view", &tag, "--json", "assets"]);
        let files = said(gh.args(["--jq", ".assets[].name"]))?;
        let has_file = |name: String| files.lines().any(|file| file == name);
        // A list is one file as SPDX and one as CycloneDX.
        let has_list = |name: &str| {
            has_file(format!("{name}.spdx.json")) && has_file(format!("{name}.cdx.json"))
        };
        if has_list(&format!("openrunic-{component}-image")) {
            println!("The image of {tag} is published.");
        } else {
            make("release-attest.yml", &tag, "tag")?;
        }
        if has_list("openrunic") {
            println!("The lists of {tag} are attached.");
        } else {
            make("supply-chain.yml", &tag, "release_tag")?;
        }
    }
    Ok(())
}

/// Has a workflow make what belongs to a tag. The input is the one that names the tag to it.
///
/// A run that is still at it is left alone, and one that broke off goes on. GitHub allows that for 30 days, and not when
/// nothing has failed there. Then a new run looks what is there and does the rest.
fn make(workflow: &str, tag: &str, input: &str) -> Result<(), Failure> {
    // Only what was started for a release attaches something. The push of a tag starts a run as well, and so does a pull
    // request, whose branch can have the name of the tag.
    let last = r#"map(select(.event == "workflow_dispatch" or .event == "release")) | first // empty
        | "\(.databaseId) \(.status)""#;
    let mut gh = Command::new("gh");
    gh.args(["run", "list", "--workflow", workflow, "--branch", tag]);
    let last = said(gh.args(["--json", "databaseId,status,event", "--jq", last]))?;
    if let Some((run, status)) = last.trim_end_matches('\n').split_once(' ') {
        if status != "completed" {
            println!("Run {run} of {workflow} is still at {tag}.");
            return Ok(());
        }
        if program::run(Command::new("gh").args(["run", "rerun", run, "--failed"])).is_ok() {
            println!("Run {run} of {workflow} goes on with {tag} where it broke off.");
            return Ok(());
        }
    }
    let mut gh = Command::new("gh");
    gh.args(["workflow", "run", workflow, "--ref", tag]);
    program::run(gh.args(["-f", &format!("{input}={tag}")]))?;
    println!("Started {workflow} for {tag}.");
    Ok(())
}
