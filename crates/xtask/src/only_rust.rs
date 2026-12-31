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
use std::path::Path;

/// How the name of a file ends that somebody would run with another program than cargo.
const SCRIPTS: &[&str] = &[
    "bash", "bat", "cjs", "cts", "fish", "js", "jsx", "ksh", "lua", "mjs", "mts", "php", "pl",
    "ps1", "py", "rb", "sh", "ts", "tsx", "zsh",
];

/// The files that are nevertheless one, each with the reason.
pub const SCRIPTS_HERE: &[(&str, &str)] = &[
    (
        "crates/xtask/hooks/",
        "Git starts a hook as a program of its own. Each of these only hands over to cargo",
    ),
    (
        ".husky/",
        "a clone from before 0.6.0 still looks for its hooks there. Each only hands over to the one above",
    ),
];

/// What a step may call. None of them takes a program as its argument, as a shell, `jq` and `awk` do.
const PROGRAMS: &[&str] = &[
    "actionlint",
    "cargo",
    "ci",
    "docker",
    "gh",
    "grype",
    "install",
    "mkdir",
    "rm",
    "rustup",
    "sudo",
    "syft",
    "xtask",
    "zizmor",
];

/// The steps that are nevertheless shell, by their file and their name, each with what has to happen before that can go.
pub const SHELL_HERE: &[(&str, &str, &str)] = &[];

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
    if problems.is_empty() {
        println!("only-rust: no file is a script, and the workflows only call programs.");
        return Ok(());
    }
    Err(Failure::Found(format!(
        "only-rust: this is to be written in Rust, in crates/ci or crates/xtask:\n  {}",
        problems.join("\n  ")
    )))
}

/// Every file that is a script, by its name or by its first line, unless it is excepted. And every exception that nothing
/// needs any more.
#[must_use]
pub fn scripts(files: &[(String, String)], excepted: &[(&str, &str)]) -> Vec<String> {
    let is_script = |path: &str, text: &str| {
        let ending = path.rsplit_once('.').map(|(_, ending)| ending);
        text.starts_with("#!") && !text.starts_with("#![")
            || ending.is_some_and(|ending| SCRIPTS.contains(&ending))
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
        if text.contains("uses: actions/github-script@") {
            problems.push(format!("{path} has a step in JavaScript"));
        }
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
    if !PROGRAMS.contains(&program) {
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
