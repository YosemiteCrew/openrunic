//! Whatever is written here to do something is written in Rust.
//!
//! No file is a script, and a step of a workflow calls programs and is none itself. A script has no compiler that reads
//! it before it runs and usually no test, and the one in a workflow is tried for the first time when it is needed. So a
//! step says which program is to do something, and what has to be decided, repeated or read out of an answer is in
//! `crates/ci` or in here.
//!
//! What is allowed is on lists, with the reason for each entry: the kinds of files, the programs that a step may call,
//! and the actions of others. Whatever is on none of them is a finding, and so is an entry that nothing needs any more.
//!
//! What is not Rust and cannot be: a workflow is YAML and an image is built from a Dockerfile, a stylesheet is CSS, and
//! what a database does by itself is SQL. Nobody looks here at what a Dockerfile runs while an image is built, nor for a
//! script that a program has in its own text, as some tests do.

use crate::workflows::{self, File, begin, text};
use crate::{Failure, blobs};
use std::{collections::BTreeSet, path::Path};

/// What a file is, by how its name ends, and what reads it.
pub const KINDS: &[(&str, &str)] = &[
    (".css", "a stylesheet, for a browser"),
    (".csv", "a table that a program or a test reads"),
    (".edi", "a message to or from an insurer, for the tests"),
    (".example", "the settings of an installation, to be copied"),
    (".json", "data that a program or a test reads"),
    (".jsonl", "data that a program reads line by line"),
    (".lock", "which packages are built in, for cargo"),
    (".md", "a text for people"),
    (
        ".properties",
        "the texts of the apps, or settings of SonarQube Cloud",
    ),
    (".rs", "Rust"),
    (".sql", "a step to another form of the database"),
    (".svg", "a picture"),
    (".toml", "settings of cargo and of other tools"),
    (".txt", "a text or a list that a program or a test reads"),
    (".woff2", "a font"),
    (".xml", "a document that a test reads"),
    (".yaml", "a workflow of GitHub"),
    (
        ".yml",
        "a workflow or a setting of GitHub, or a Compose file",
    ),
    // These have no ending, or are one.
    ("/.dockerignore", "what an image is built without"),
    ("/.editorconfig", "settings of an editor"),
    ("/.gitattributes", "settings of Git"),
    ("/.gitignore", "what Git does not look at"),
    (
        "/.trivyignore",
        "what a scanner has found and somebody has accepted",
    ),
    ("/CODEOWNERS", "who is asked about a change"),
    ("/Dockerfile", "how an image is built, for Docker"),
    ("/LICENSE", "a text for people"),
    ("/crates/xtask/hooks/commit-msg", "what Git starts"),
    ("/crates/xtask/hooks/pre-commit", "what Git starts"),
    ("/crates/xtask/hooks/pre-push", "what Git starts"),
];

/// The one kind that is no text.
const NO_TEXT: &str = ".woff2";

/// How a hook begins. Git starts the file, and this has cargo started with it. So there is no shell between the two.
const HOOK: &str =
    "#!/usr/bin/env -S PATH=${PATH}:${CARGO_HOME}/bin:${HOME}/.cargo/bin cargo xtask hook\n";

/// Where a clone from before 0.6.0 still looks for its hooks. Each file there only hands over to the one that is in
/// `crates/xtask/hooks`, and they can go with the version after that one.
const OLD_HOOKS: &str = ".husky/";

/// What a step may call, by how the command begins, each with why `cargo xtask verify` does not. None of them is a shell
/// or takes a text to run, as `awk` and `jq` do. What two of our own tasks are given to run is looked at as well.
pub const PROGRAMS: &[(&str, &str)] = &[
    (
        "actionlint",
        "it does not come with cargo, so docs/quality-gates.md has the command",
    ),
    ("cargo", "verify.rs says it of each command"),
    ("ci", "verify.rs says it of each task"),
    ("docker build", "it needs a Docker that runs"),
    ("docker compose down", "it needs a Docker that runs"),
    ("docker compose logs", "it needs a Docker that runs"),
    ("docker push", "it publishes an image"),
    ("gh release upload", "it adds a file to a release"),
    (
        "grype",
        "it does not come with cargo, and compares with a list from the internet",
    ),
    (
        "hadolint",
        "it does not come with cargo, so docs/quality-gates.md has the command",
    ),
    ("mkdir", "it makes the folder that a report is written to"),
    (
        "rustup toolchain install",
        "it only gets what everything here is built with",
    ),
    (
        "sudo apt-get",
        "it installs voices for the browser of the runner",
    ),
    (
        "syft",
        "it says what is in an image and finds nothing wrong with it",
    ),
    ("xtask", "verify.rs says it of each task"),
    (
        "zizmor",
        "it does not come with cargo, so docs/quality-gates.md has the command",
    ),
];

/// What a workflow uses from somebody else, each with what it does. One that finds something wrong with a change says why
/// it cannot do that on your own computer.
///
/// What is in `.github` is on no list: its steps are read here like those of a workflow.
pub const ACTIONS: &[(&str, &str)] = &[
    (
        "actions/attest",
        "it signs what is in an image, in the name of the workflow",
    ),
    (
        "actions/attest-build-provenance",
        "it signs how something was built, in the name of the workflow",
    ),
    (
        "actions/cache",
        "it keeps what was compiled for the next run",
    ),
    (
        "actions/cache/restore",
        "it brings back what was compiled before",
    ),
    (
        "actions/cache/save",
        "it keeps what was compiled for the next run",
    ),
    ("actions/checkout", "it gets the files of a commit"),
    (
        "actions/dependency-review-action",
        "it compares the packages of two commits with what GitHub knows about them",
    ),
    (
        "actions/deploy-pages",
        "it puts the gallery on the internet",
    ),
    (
        "actions/download-artifact",
        "it gets what another job has left",
    ),
    (
        "actions/upload-artifact",
        "it leaves something for another job",
    ),
    (
        "actions/upload-pages-artifact",
        "it leaves the gallery for another job",
    ),
    (
        "github/codeql-action/analyze",
        "GitHub does the analysis and has the list of what is wrong",
    ),
    (
        "github/codeql-action/init",
        "it gets the program for that analysis",
    ),
    (
        "github/codeql-action/upload-sarif",
        "it shows on GitHub what a scanner has found",
    ),
    (
        "ossf/scorecard-action",
        "it looks at how the repository is set up on GitHub",
    ),
    (
        "SonarSource/sonarqube-scan-action",
        "SonarQube Cloud does the analysis, and needs a token for it",
    ),
];

/// A step that is nevertheless shell.
pub struct Shell {
    /// The file it is in.
    pub file: &'static str,
    /// Its name.
    pub step: &'static str,
    /// What it runs, to the letter.
    pub commands: &'static [&'static str],
    /// What has to happen before it can go.
    pub until: &'static str,
}

/// Every one there is.
pub const SHELL_HERE: &[Shell] = &[Shell {
    file: ".github/workflows/ci.yaml",
    step: "Leave the scanner nothing to run",
    commands: &[
        "rm -rf ~/.cargo ~/.rustup",
        "! command -v rustup rustc cargo",
    ],
    until: "the job holds a token and runs no program of ours, so none can look whether a toolchain is left there. The \
            step can go when the scanner does not look for cargo by itself any more",
}];

/// Looks at every file as it is staged.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let tracked = blobs::tracked(root)?;
    let texts = blobs::texts(root, &tracked)?;
    let files: Vec<_> = tracked
        .into_iter()
        .map(|file| file.path)
        .zip(texts)
        .collect();
    let texts = |(path, text): &(String, Option<String>)| Some((path.clone(), text.clone()?));
    let workflows = workflows::read_all(&files.iter().filter_map(texts).collect::<Vec<_>>())?;

    let mut problems = scripts(&files, KINDS);
    problems.extend(shell(&workflows, PROGRAMS, SHELL_HERE));
    problems.extend(foreign(&workflows, ACTIONS));
    if problems.is_empty() {
        println!("only-rust: no file is a script, and the workflows only call programs.");
        return Ok(());
    }
    Err(Failure::Found(format!(
        "only-rust: whatever does something is written in Rust, in crates/ci or crates/xtask:\n  {}",
        problems.join("\n  ")
    )))
}

/// Every file that is a script or of a kind that nobody has written down, and every kind that nothing has any more.
#[must_use]
pub fn scripts(files: &[(String, Option<String>)], kinds: &[(&str, &str)]) -> Vec<String> {
    let kind = |path: &str| {
        let path = format!("/{path}");
        kinds.iter().find(|(end, _)| path.ends_with(end))
    };
    let (mut problems, mut used) = (Vec::new(), BTreeSet::new());
    for (path, text) in files {
        if let Some(hook) = path.strip_prefix(OLD_HOOKS) {
            if !text.as_ref().is_some_and(|text| hands_over(hook, text)) {
                problems.push(format!("{path} does more than to start crates/xtask/hooks"));
            }
            continue;
        }
        let Some((end, _)) = kind(path) else {
            problems.push(format!(
                "{path}: nothing here says what a file with this name is"
            ));
            continue;
        };
        used.insert(*end);
        let Some(text) = text else {
            // Every other check that reads files passes over it as well.
            if *end != NO_TEXT {
                problems.push(format!(
                    "{path} has a null byte in it, so no check reads it"
                ));
            }
            continue;
        };
        // What begins with `#![` is Rust and says something about the whole file.
        if text.starts_with("#!") && !text.starts_with("#![") && !text.starts_with(HOOK) {
            problems.push(format!("{path} is a script"));
        }
    }
    let unneeded = kinds.iter().filter(|(end, _)| !used.contains(end));
    problems.extend(unneeded.map(|(end, _)| format!("{end} is on a list, and no file is one")));
    problems
}

/// Whether a file of [`OLD_HOOKS`] only starts the hook of the same name.
fn hands_over(name: &str, text: &str) -> bool {
    let hook = format!("exec crates/xtask/hooks/{name} \"$@\"");
    let mut lines = text.lines().filter(|line| !line.starts_with('#'));
    KINDS
        .iter()
        .any(|(end, _)| *end == format!("/crates/xtask/hooks/{name}"))
        && lines.next() == Some(&hook)
        && lines.next().is_none()
}

/// Every step that does more than to call programs that are known here, unless it is excepted. And every program and
/// every exception that nothing needs any more.
#[must_use]
pub fn shell(files: &[File], programs: &[(&str, &str)], excepted: &[Shell]) -> Vec<String> {
    let (mut problems, mut used, mut needed) = (Vec::new(), BTreeSet::new(), BTreeSet::new());
    for file in files {
        for step in file.jobs.iter().flat_map(|job| &job.steps) {
            let is_excepted = |one: &Shell| {
                let written = step.commands.iter().map(|command| command.written.as_str());
                one.file == file.path
                    && one.step == step.name
                    && written.eq(one.commands.iter().copied())
            };
            if let Some(at) = excepted.iter().position(is_excepted) {
                needed.insert(at);
                continue;
            }
            // GitHub puts the value in before the shell reads the line, whatever quotes are around it.
            if text(&step.about, "run").is_some_and(|run| run.contains("${{")) {
                problems.push(format!(
                    "{}: a value of GitHub is part of a command here. Give it to the program in `env`",
                    step.place
                ));
            }
            for command in &step.commands {
                let written = &command.written;
                match command.shell {
                    Some(quote @ ('\'' | '"')) => problems.push(format!(
                        "{}: `{written}` has a {quote} that is never closed",
                        step.place
                    )),
                    Some(sign) => problems.push(format!(
                        "{}: `{written}` is shell, because of the `{sign}`",
                        step.place
                    )),
                    None => {}
                }
                for words in command.and_inner() {
                    let known = programs.iter().find(|(program, _)| begin(words, program));
                    match known {
                        Some((program, _)) => drop(used.insert(*program)),
                        None => problems.push(format!(
                            "{}: `{}` calls no program that a step may call",
                            step.place,
                            words.join(" ")
                        )),
                    }
                }
            }
        }
    }
    let unneeded = programs
        .iter()
        .filter(|(program, _)| !used.contains(program));
    problems.extend(
        unneeded.map(|(program, _)| format!("{program} is on a list, and no workflow uses it")),
    );
    let unneeded = excepted
        .iter()
        .enumerate()
        .filter(|(at, _)| !needed.contains(at));
    problems.extend(unneeded.map(|(_, one)| {
        format!(
            "{}: \"{}\" may be shell, and there is no step that runs exactly what is written down",
            one.file, one.step
        )
    }));
    problems
}

/// Whatever a workflow uses that is not read here and not on the list, and whatever is on it and no workflow uses.
#[must_use]
pub fn foreign(files: &[File], actions: &[(&str, &str)]) -> Vec<String> {
    let (mut problems, mut used) = (Vec::new(), BTreeSet::new());
    let mut look = |place: &str, uses: &str| {
        if let Some(ours) = uses.strip_prefix("./") {
            let is_read = files.iter().any(|file| {
                let of_action = file.path.rsplit_once("/action.").map(|(folder, _)| folder);
                file.path == ours || of_action == Some(ours)
            });
            if !is_read {
                problems.push(format!(
                    "{place}: {uses} is none of the actions that are read here"
                ));
            }
            return;
        }
        let name = uses.split('@').next().unwrap_or_default();
        match actions.iter().find(|(known, _)| *known == name) {
            Some((known, _)) => drop(used.insert(*known)),
            None => problems.push(format!("{place}: nothing here says what {name} does")),
        }
    };
    for file in files {
        for job in &file.jobs {
            let place = format!("{}, job {}", file.path, job.id);
            if let Some(uses) = text(&job.about, "uses") {
                look(&place, uses);
            }
            // Then every step runs with the programs of that image.
            if let Some(container) = job.about.get("container") {
                look(&place, &format!("the image {container}"));
            }
            for step in &job.steps {
                if let Some(uses) = text(&step.about, "uses") {
                    look(&step.place, uses);
                }
            }
        }
    }
    let unneeded = actions.iter().filter(|(name, _)| !used.contains(name));
    problems
        .extend(unneeded.map(|(name, _)| format!("{name} is on a list, and no workflow uses it")));
    problems
}
