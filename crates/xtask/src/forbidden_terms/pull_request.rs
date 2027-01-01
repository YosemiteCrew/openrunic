//! What a pull request changes and says, written down for the scan.
//!
//! GitHub leaves all it knows about the event that started a run in a file, and that is where this comes
//! from. The workflow could hand it over in variables too. But one that is misspelt there is an empty
//! one here, and nobody would notice that the title is not read any more.

use crate::Failure;
use crate::repo::git;
use openrunic_ci::runner;
use serde_json::Value;
use std::fs;
use std::path::Path;

/// What the pull request is to be merged into, and its last commit, once they are fetched.
const BASE: &str = "refs/remotes/origin/gate-base";
const HEAD: &str = "refs/remotes/origin/gate-head";

/// What GitHub says about the event that this run was started by.
fn event() -> Result<Value, Failure> {
    let path = runner::needed("GITHUB_EVENT_PATH")?;
    let failed = |why: String| Failure::CouldNotRun(format!("{path}: {why}"));
    let event = fs::read_to_string(&path).map_err(|error| failed(error.to_string()))?;
    serde_json::from_str(&event).map_err(|error| failed(error.to_string()))
}

/// What it says there about the pull request.
///
/// What it does not say is not an empty text. That would be a surface which nobody has read.
fn said(event: &Value, place: &str) -> Result<String, Failure> {
    match event.pointer(&format!("/pull_request/{place}")) {
        Some(Value::String(text)) => Ok(text.clone()),
        Some(Value::Number(number)) => Ok(number.to_string()),
        // Nobody has to describe a pull request.
        Some(Value::Null) if place == "body" => Ok(String::new()),
        _ => Err(Failure::CouldNotRun(format!(
            "GitHub does not say what the {place} of the pull request is."
        ))),
    }
}

/// Why this run was given no secrets, and who can do something about it.
pub fn why_without_secrets() -> Result<&'static str, Failure> {
    let event = event()?;
    // A fork that is gone by now has no entry any more.
    let is_from_fork = event.get("pull_request").is_some_and(|pull_request| {
        pull_request.pointer("/head/repo/fork") != Some(&Value::Bool(false))
    });
    if is_from_fork {
        return Ok(
            "This pull request comes from a fork, and GitHub gives no secrets to those. There is \
             nothing for you to change. A maintainer looks for the names by hand before this is merged.",
        );
    }
    if said(&event, "user/login").is_ok_and(|author| author == "dependabot[bot]") {
        return Ok(
            "GitHub keeps the secrets for Dependabot apart from the others. A maintainer sets both \
             there as well, with 'gh secret set --app dependabot'.",
        );
    }
    Ok(
        "FORBIDDEN_TERMS_PATTERN_B64 or FORBIDDEN_TERMS_CORPUS_B64 is not set in this repository. \
         A maintainer has to set both.",
    )
}

/// Fetches what the pull request is to be merged into, and its last commit.
///
/// GitHub has that of every pull request in this repository too, those from forks included. It is only
/// ever compared and never checked out.
pub fn fetch(root: &Path) -> Result<(), Failure> {
    let event = event()?;
    let base = format!("+refs/heads/{}:{BASE}", said(&event, "base/ref")?);
    let head = format!("+refs/pull/{}/head:{HEAD}", said(&event, "number")?);
    let fetch = ["fetch", "--no-tags", "--quiet", "origin", &base, &head];
    git(root, &fetch).map(drop)
}

/// Makes the folder and writes down in it what the pull request changes and says, one file for each
/// surface.
pub fn collect(root: &Path, folder: &Path) -> Result<(), Failure> {
    let event = event()?;
    let said = |place| said(&event, place).map(|text| (text + "\n").into_bytes());
    // From where the two parted, which is what this pull request brings.
    let from = git(root, &["merge-base", BASE, HEAD])?;
    let from = String::from_utf8_lossy(&from);
    let from = from.trim();
    // A file that became a link counts as well (T), since the name can be in what it points to. No
    // program is started for any kind of file, whatever the settings say. And every file is a text here:
    // of one that has a zero in it, Git would otherwise only say that it differs.
    let changes = |form| {
        let how = [
            "--text",
            "--no-ext-diff",
            "--no-textconv",
            "--diff-filter=ACMRT",
        ];
        git(root, &[&["diff"], &how[..], &[form, from, HEAD]].concat())
    };
    let surfaces = [
        ("diff", changes("--unified=0")?),
        ("names", changes("--name-only")?),
        (
            "messages",
            git(root, &["log", "--format=%B", &format!("{from}..{HEAD}")])?,
        ),
        ("branch", said("head/ref")?),
        ("title", said("title")?),
        ("body", said("body")?),
    ];
    let made = fs::create_dir(folder).and_then(|()| {
        let mut surfaces = surfaces.iter();
        surfaces.try_for_each(|(surface, text)| fs::write(folder.join(surface), text))
    });
    made.map_err(|error| {
        Failure::CouldNotRun(format!("{} cannot be made: {error}", folder.display()))
    })
}
