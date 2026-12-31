//! Whatever is written here to do something is written in Rust.
//!
//! No file is a script, and a step of a workflow calls programs and is none itself. A script has no compiler that reads
//! it before it runs and usually no test, and the one in a workflow is tried for the first time when it is needed. So a
//! step says which program is to do something, and what has to be decided, repeated or read out of an answer is in
//! `crates/ci` or in here.
//!
//! What is not Rust and cannot be: a workflow is YAML and an image is built from a Dockerfile, a stylesheet is CSS, and
//! what a database does by itself is SQL.

use crate::{Failure, blobs};
use std::{collections::BTreeSet, path::Path};

/// How the name of a file ends that somebody would run with another program than cargo.
const SCRIPTS: &[&str] = &[
    "bash", "bat", "cjs", "cts", "fish", "js", "jsx", "ksh", "lua", "mjs", "mts", "php", "pl",
    "ps1", "py", "rb", "sh", "ts", "tsx", "zsh",
];

/// The files that are nevertheless one, each with the reason.
pub const SCRIPTS_HERE: &[(&str, &str)] = &[(
    ".husky/",
    "a clone from before 0.6.0 still looks for its hooks there. Each only hands over to crates/xtask/hooks",
)];

/// What a step may call, each with why `cargo xtask verify` does not. None of them takes a program as its argument, as a
/// shell, `jq` and `awk` do.
pub const PROGRAMS: &[(&str, &str)] = &[
    (
        "actionlint",
        "it does not come with cargo, so docs/quality-gates.md has the command",
    ),
    ("cargo", "verify.rs says it of each command"),
    ("ci", "verify.rs says it of each task"),
    ("docker", "it needs a Docker that runs"),
    ("gh", "it asks GitHub, or changes something there"),
    (
        "grype",
        "it does not come with cargo, and compares with a list from the internet",
    ),
    ("rustup", "it only gets what everything here is built with"),
    (
        "syft",
        "it says what is in an image and finds nothing wrong with it",
    ),
    ("xtask", "verify.rs says it of each task"),
];

/// What a workflow uses from somebody else, each with what it does. One that finds something wrong with a change says why
/// it cannot do that on your own computer.
///
/// What is in this repository is on no list: its steps are read here like those of a workflow.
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

/// The steps that are nevertheless shell, by their file and their name, each with what has to happen before that can go.
pub const SHELL_HERE: &[(&str, &str, &str)] = &[(
    ".github/workflows/ci.yaml",
    "Leave the scanner nothing to run",
    "the job holds a token and runs no program of ours, so none can look whether a toolchain is left there. The step \
     can go when the scanner does not look for cargo by itself any more",
)];

/// Looks at every file as it is staged.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let tracked = blobs::tracked(root)?;
    let texts = blobs::texts(root, &tracked)?;
    let files: Vec<(String, String)> = tracked
        .into_iter()
        .zip(texts)
        .map(|(file, text)| (file.path, text.unwrap_or_default()))
        .collect();
    let mut problems = scripts(&files, SCRIPTS_HERE);
    problems.extend(shell(&files, SHELL_HERE));
    problems.extend(unknown(&files, PROGRAMS, ACTIONS));
    if problems.is_empty() {
        println!("only-rust: no file is a script, and the workflows only call programs.");
        return Ok(());
    }
    Err(Failure::Found(format!(
        "only-rust: this is to be written in Rust, in crates/ci or crates/xtask:\n  {}",
        problems.join("\n  ")
    )))
}

/// Whether the first line of a file has cargo started and nothing else, whatever stands in the rest of it.
fn starts_cargo(text: &str) -> bool {
    let line = text.lines().next().unwrap_or_default();
    let words = line.strip_prefix("#!/usr/bin/env -S ");
    words.is_some_and(|words| words.split(' ').find(|word| !word.contains('=')) == Some("cargo"))
}

/// Every file that is a script, by its name, by its folder or by its first line, unless it is excepted. And every
/// exception that nothing needs any more.
#[must_use]
pub fn scripts(files: &[(String, String)], excepted: &[(&str, &str)]) -> Vec<String> {
    let is_script = |path: &str, text: &str| {
        let ending = path.rsplit_once('.').map(|(_, ending)| ending);
        text.starts_with("#!") && !text.starts_with("#![") && !starts_cargo(text)
            || ending.is_some_and(|ending| SCRIPTS.contains(&ending))
            || path.starts_with(".husky/")
    };
    let found: Vec<_> = files
        .iter()
        .filter(|(path, text)| is_script(path, text))
        .map(|(path, _)| path.as_str())
        .collect();
    let is_excepted = |path: &str| excepted.iter().any(|(folder, _)| path.starts_with(folder));
    let scripts = found.iter().filter(|path| !is_excepted(path));
    let unneeded = excepted
        .iter()
        .filter(|(folder, _)| !found.iter().any(|path| path.starts_with(folder)));
    scripts
        .map(|path| format!("{path} is a script"))
        .chain(
            unneeded.map(|(folder, _)| format!("{folder} is an exception, and there is no script")),
        )
        .collect()
}

/// Every step of a workflow or an action that does more than to call a program that is known here, unless it is excepted.
/// And every exception that nothing needs any more.
#[must_use]
pub fn shell(files: &[(String, String)], excepted: &[(&str, &str, &str)]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut used = Vec::new();
    for (path, text) in files
        .iter()
        .filter(|(path, _)| path.starts_with(".github/"))
    {
        for step in steps(text) {
            let bad: Vec<_> = step
                .commands
                .iter()
                .filter_map(|command| fault(command))
                .collect();
            if bad.is_empty() {
                continue;
            }
            let exception = excepted
                .iter()
                .find(|(file, name, _)| file == path && *name == step.name);
            if let Some(exception) = exception {
                used.push(exception);
                continue;
            }
            problems.extend(
                bad.iter()
                    .map(|bad| format!("{path}, line {}: {bad}", step.line)),
            );
        }
    }
    let unneeded = excepted
        .iter()
        .filter(|exception| !used.contains(exception));
    problems.extend(unneeded.map(|(path, name, _)| {
        format!("{path}: \"{name}\" is an exception, and there is no shell in it")
    }));
    problems
}

/// Every action of somebody else that is not on the list, and whatever is on one of the two lists and no workflow uses any
/// more. A program that is on none is found by [`shell`].
#[must_use]
pub fn unknown(
    files: &[(String, String)],
    programs: &[(&str, &str)],
    actions: &[(&str, &str)],
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut used = BTreeSet::new();
    for (path, text) in files
        .iter()
        .filter(|(path, _)| path.starts_with(".github/"))
    {
        for (number, line) in text.lines().enumerate() {
            let entry = line.trim_start();
            let entry = entry.strip_prefix("- ").unwrap_or(entry);
            let Some(action) = entry.strip_prefix("uses:") else {
                continue;
            };
            let action = action.trim().trim_matches(['\'', '"']);
            let action = action.split(['@', ' ']).next().unwrap_or_default();
            if !action.starts_with("./") && !actions.iter().any(|(known, _)| *known == action) {
                problems.push(format!(
                    "{path}, line {}: nothing here says what the action {action} does",
                    number + 1
                ));
            }
            used.insert(action.to_owned());
        }
        let commands = steps(text).into_iter().flat_map(|step| step.commands);
        used.extend(
            commands.filter_map(|command| command.split_whitespace().next().map(str::to_owned)),
        );
    }
    let unneeded = programs.iter().chain(actions);
    let unneeded = unneeded.filter(|(name, _)| !used.contains(*name));
    problems
        .extend(unneeded.map(|(name, _)| format!("{name} is on a list, and no workflow uses it")));
    problems
}

/// What a step runs, one command after the other.
struct Step {
    name: String,
    line: usize,
    commands: Vec<String>,
}

/// Every step that runs something, as the workflows here are written: the name of a step stands before what it runs.
fn steps(text: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    let mut name = String::new();
    let mut lines = text.lines().enumerate().peekable();
    while let Some((number, line)) = lines.next() {
        let bare = line.trim_start();
        let entry = bare.strip_prefix("- ").unwrap_or(bare);
        let indent = line.len() - bare.len();
        if bare.starts_with("- ") {
            name = entry
                .strip_prefix("name: ")
                .unwrap_or_default()
                .trim_matches(['\'', '"'])
                .to_owned();
        }
        let Some(command) = entry.strip_prefix("run:") else {
            continue;
        };
        let command = command.trim();
        let mut commands = Vec::new();
        if command.starts_with(['|', '>']) {
            // A line that ends with this goes on in the next one.
            let mut begun = String::new();
            while let Some((_, line)) = lines.next_if(|(_, line)| {
                line.trim().is_empty() || line.len() - line.trim_start().len() > indent
            }) {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                match line.strip_suffix('\\') {
                    Some(rest) => begun += rest,
                    None => commands.push(std::mem::take(&mut begun) + line),
                }
            }
            if !begun.is_empty() {
                commands.push(begun);
            }
        } else if command.is_empty() {
            // `defaults: run:` says which shell it is, and runs nothing.
            continue;
        } else {
            commands.push(command.to_owned());
        }
        steps.push(Step {
            name: name.clone(),
            line: number + 1,
            commands,
        });
    }
    steps
}

/// Why a command is more than a program that is known here with its arguments.
fn fault(command: &str) -> Option<String> {
    let program = command.split_whitespace().next().unwrap_or_default();
    if !PROGRAMS.iter().any(|(known, _)| *known == program) {
        return Some(format!("`{command}` calls no program that a step may call"));
    }
    let mut quote = None;
    let mut before = ' ';
    let mut rest = command.chars().peekable();
    while let Some(sign) = rest.next() {
        let next = rest.peek().copied().unwrap_or(' ');
        let is_shell = match (quote, sign) {
            (Some('\''), _) => false,
            // The value of a variable is all that a step may ask the shell for.
            (_, '$') => {
                !(next == '{' && is_only_a_name(&rest.clone().skip(1).collect::<String>()))
                    && !is_letter(next)
            }
            (_, '`') => true,
            (Some(_), _) => false,
            (None, '|' | '&' | ';' | '<' | '>' | '(' | ')') => true,
            (None, _) => false,
        };
        if is_shell {
            return Some(format!("`{command}` is shell, because of the `{sign}`"));
        }
        if matches!(sign, '\'' | '"') && before != '\\' {
            quote = match quote {
                None => Some(sign),
                Some(open) if open == sign => None,
                Some(open) => Some(open),
            };
        }
        before = sign;
    }
    None
}

fn is_letter(sign: char) -> bool {
    sign.is_ascii_alphabetic() || sign == '_'
}

/// Whether what follows `${` is the name of a variable and nothing that is to be done with it.
fn is_only_a_name(rest: &str) -> bool {
    let name = rest.split('}').next().unwrap_or_default();
    rest.len() > name.len()
        && !name.is_empty()
        && name
            .chars()
            .all(|sign| is_letter(sign) || sign.is_ascii_digit())
}
