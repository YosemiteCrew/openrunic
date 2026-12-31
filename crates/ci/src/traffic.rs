//! The record of how often this repository is cloned and looked at, where that takes a token.
//!
//! GitHub tells the last fourteen days and forgets what is older. So one job asks for them, with a token that may read
//! them. The next one adds them to the history with `cargo xtask fold-traffic`, and has no token, because that program is
//! also made of packages from other people. The last one keeps the history, with a token that may write.

use crate::{Failure, program, runner};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// What the page of a run says that had no token to ask with.
const NOT_RECORDED: &str = "\
### No traffic was recorded

GitHub only gives these numbers to somebody with the permission Administration: read, and a
workflow cannot have it. Make a fine-grained personal access token with that permission for
this repository, and save it as the secret TRAFFIC_READ_TOKEN. Until then every day that is
older than fourteen is lost.";

/// `ask <folder>` makes that folder and writes down in it what GitHub says about the last fourteen days. `keep <folder>`
/// commits what is new in the checkout of the history in that folder, and pushes it.
pub fn run(arguments: &[String]) -> Result<(), Failure> {
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match arguments.as_slice() {
        ["ask", folder] => ask(Path::new(folder)),
        ["keep", folder] => keep(folder),
        _ => Err(Failure::CouldNotRun(
            "Usage: cargo ci traffic ask <folder> | keep <folder>".to_owned(),
        )),
    }
}

fn ask(folder: &Path) -> Result<(), Failure> {
    // Without the token this can never work, and a run that is red every morning for a setting that nobody has made
    // teaches people to look past it. So that is said and not failed. With the token, whatever goes wrong is red.
    if runner::given("GH_TOKEN").is_none() {
        runner::notice("No traffic was recorded, because TRAFFIC_READ_TOKEN is not set.");
        return runner::summary(NOT_RECORDED);
    }
    let repository = runner::needed("GITHUB_REPOSITORY")?;
    let failed = |path: &Path, error| {
        Failure::CouldNotRun(format!("{} cannot be made: {error}", path.display()))
    };
    fs::create_dir(folder).map_err(|error| failed(folder, error))?;
    for what in ["clones", "views"] {
        let question = format!("repos/{repository}/traffic/{what}");
        let days = format!("{{days: .{what}}} | select(.days | type == \"array\")");
        let said = program::said(Command::new("gh").args(["api", &question, "--jq", &days]))?;
        // An answer without days would look like a time in which nobody came.
        if said.trim().is_empty() {
            let why = format!("GitHub has answered {question} without a list of days.");
            return Err(Failure::CouldNotRun(why));
        }
        let file = folder.join(format!("{what}.json"));
        fs::write(&file, said).map_err(|error| failed(&file, error))?;
    }
    runner::output("asked", "true")
}

fn keep(folder: &str) -> Result<(), Failure> {
    let token = runner::needed("GH_TOKEN")?;
    let repository = runner::needed("GITHUB_REPOSITORY")?;
    let git = |arguments: &[&str]| {
        let mut git = Command::new("git");
        // It lies in a checkout of the code. Were it no repository of its own, Git would take that one instead.
        git.args(["-C", folder, "--git-dir=.git"]).args(arguments);
        git
    };
    program::said(&mut git(&["add", "--all"]))?;
    let changes = program::ask(&mut git(&["diff", "--cached", "--quiet"]))?;
    match changes.code {
        Some(0) => {
            println!("Nothing is new.");
            return Ok(());
        }
        Some(1) => {}
        // Whatever else it ends with, it has not compared anything.
        _ => {
            let why = changes.complained.trim();
            return Err(Failure::CouldNotRun(format!("git diff failed: {why}")));
        }
    }
    program::said(&mut git(&[
        "-c",
        "user.name=github-actions[bot]",
        "-c",
        "user.email=41898282+github-actions[bot]@users.noreply.github.com",
        "commit",
        "--quiet",
        "--message",
        &format!("chore(repo): record traffic through {}", today()),
    ]))?;

    let address = format!("https://github.com/{repository}.git");
    let pushed = program::ask(
        // What a program is started with can be read by everybody on the same computer, and Git starts another one with the
        // whole address. So the token is not in there. When GitHub asks who it is, Git asks `gh`, which has the token in its
        // environment like this program. The empty name before that is for Git to ask nobody else.
        git(&["push", "--quiet", &address, "HEAD:traffic-data"])
            .env("GIT_CONFIG_COUNT", "2")
            .env("GIT_CONFIG_KEY_0", "credential.helper")
            .env("GIT_CONFIG_VALUE_0", "")
            .env("GIT_CONFIG_KEY_1", "credential.https://github.com.helper")
            .env("GIT_CONFIG_VALUE_1", "!gh auth git-credential"),
    )?;
    if pushed.is_good {
        return Ok(());
    }
    // Neither of them says the token when something goes wrong. Everybody can read this log, so that is not relied on.
    let why = pushed.complained.replace(&token, "***");
    let why = why.trim();
    Err(Failure::CouldNotRun(format!("git push failed: {why}")))
}

/// The day it is in UTC.
fn today() -> String {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    date(since.unwrap_or_default().as_secs() / (24 * 60 * 60))
}

/// The day that is so many days after the first of January 1970, as `2026-01-31`.
#[must_use]
pub fn date(mut days: u64) -> String {
    let mut year = 1970;
    loop {
        let is_leap = year % 4 == 0 && year % 100 != 0 || year % 400 == 0;
        let february = if is_leap { 29 } else { 28 };
        let lengths = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        for (month, length) in (1..).zip(lengths) {
            if days < length {
                return format!("{year}-{month:02}-{:02}", days + 1);
            }
            days -= length;
        }
        year += 1;
    }
}
