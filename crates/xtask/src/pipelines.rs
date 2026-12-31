//! The pipelines hold together, and `cargo xtask verify` does on your computer what they do.
//!
//! Each rule here is about something that goes wrong without anything being red: a gate that somebody
//! only learns of from the push that fails it, a job whose failure stops nobody, a result that is gone
//! when the job that needs it is run again, a check that is older than the change it judges.
//!
//! The files are read line by line and not as YAML, in the form in which they are written here. A job
//! in another form is a finding, because nothing here would hold it to anything.

use crate::{Failure, TASKS, blobs, verify};
use regex::Regex;
use std::path::Path;

/// How many days GitHub lets somebody run a failed job again.
const RUN_AGAIN: u32 = 30;

/// A file, by its path and by what it says.
pub type File = (String, String);

/// Looks at every workflow and action as it is staged, and at how the images are built.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let is_image = |path: &str| path.ends_with("Dockerfile");
    let mut tracked = blobs::tracked(root)?;
    tracked.retain(|file| {
        let is_yaml = file.path.ends_with(".yml") || file.path.ends_with(".yaml");
        is_yaml && file.path.starts_with(".github/") || is_image(&file.path)
    });
    let texts = blobs::texts(root, &tracked)?;
    let everything: Vec<File> = tracked
        .into_iter()
        .zip(texts)
        .map(|(file, text)| (file.path, text.unwrap_or_default()))
        .collect();
    // What builds an image is no gate.
    let mut files = everything.clone();
    files.retain(|(path, _)| !is_image(path));
    let tasks: Vec<_> = TASKS.iter().map(|task| task.name).collect();

    let mut problems = gates(&files, verify::STEPS, verify::LEFT_OUT, &tasks)?;
    problems.extend(aggregates(&files)?);
    problems.extend(artifacts(&files)?);
    problems.extend(kept_program(&files, include_str!("../Cargo.toml")));
    let published: Vec<_> = openrunic_ci::TASKS.iter().map(|task| task.name).collect();
    problems.extend(uncalled(&everything, &published)?);
    problems.extend(own_program(include_str!("../../ci/Cargo.toml")));
    if problems.is_empty() {
        println!("pipelines: they agree with each other and with `cargo xtask verify`.");
        return Ok(());
    }
    Err(Failure::Found(format!(
        "pipelines: something would go wrong here without anything being red:\n  {}",
        problems.join("\n  ")
    )))
}

/// Everything that is run with cargo or with this program, in a workflow or by hand, is a step of
/// `verify` or is left out of it with a reason. And neither list has what nothing runs any more.
pub fn gates(
    files: &[File],
    steps: &[&str],
    left_out: &[(&str, &str)],
    tasks: &[&str],
) -> Result<Vec<String>, Failure> {
    let left_out: Vec<_> = left_out.iter().map(|(words, _)| *words).collect();
    let listed = [steps, &left_out].concat();
    let (mut run, mut problems) = (Vec::new(), Vec::new());
    for (path, text) in files {
        for command in commands(text)? {
            if !listed.iter().any(|words| begins(&command, words)) {
                problems.push(format!(
                    "{path} runs `{command}`, which is no step of `cargo xtask verify` and has no \
                     reason there"
                ));
            }
            run.push(command);
        }
    }
    let is_run = |words: &str| run.iter().any(|command| begins(command, words));
    let tasks: Vec<_> = tasks.iter().map(|task| format!("xtask {task}")).collect();
    for task in &tasks {
        if !listed.iter().any(|words| begins(words, task)) {
            problems.push(format!(
                "`cargo {task}` is no step of `cargo xtask verify` and has no reason there"
            ));
        }
    }
    for step in steps.iter().filter(|step| !is_run(step)) {
        problems.push(format!(
            "no workflow runs `{step}`, which is a step of `cargo xtask verify`"
        ));
    }
    for words in left_out {
        if steps.iter().any(|step| begins(step, words)) {
            problems.push(format!(
                "`{words}` is a step of `cargo xtask verify` and left out of it"
            ));
        } else if !tasks.iter().any(|task| task == words) && !is_run(words) {
            problems.push(format!(
                "`{words}` is left out of `cargo xtask verify`, and nothing runs it"
            ));
        }
    }
    Ok(problems)
}

/// Whether a command begins with these words.
fn begins(command: &str, words: &str) -> bool {
    let rest = command.strip_prefix(words);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// Everything a file runs with cargo or with this program, each with one space between its words.
fn commands(text: &str) -> Result<Vec<String>, Failure> {
    // These two are written for people.
    let is_prose = |line: &str| line.starts_with('#') || line.starts_with("- name: ");
    let lines = text.lines().filter(|line| !is_prose(line.trim_start()));
    let text = lines.collect::<Vec<_>>().join("\n").replace("\\\n", "");
    let command = Regex::new(r"(?m)(?:^|[ (])((?:cargo|xtask|ci) [^|;&)\n]+)")?;
    let found = command
        .captures_iter(&text)
        .filter_map(|found| found.get(1));
    let words = found.map(|found| found.as_str().split_whitespace().collect::<Vec<_>>());
    Ok(words.map(|words| words.join(" ")).collect())
}

/// What stands in the brackets of a pattern, where it first fits.
fn part(pattern: &Regex, text: &str) -> Option<String> {
    Some(pattern.captures(text)?.get(1)?.as_str().to_owned())
}

/// A check that the rules of a branch ask for stands for every job of its file. One that is left out
/// counts as passed, so it also has to run when another job has failed, and on no other condition.
pub fn aggregates(files: &[File]) -> Result<Vec<String>, Failure> {
    let job = Regex::new(r"(?m)^ {2}([\w-]+):\n")?;
    let title = Regex::new(r"(?m)^ {4}name:.*?(\w[\w ]* Required)\b")?;
    let needs = Regex::new(r"(?ms)^ {4}needs:(.*?)^ {4}\w")?;
    // Whatever stands where the name of a job does. Each has to be one in the form above.
    let entry = Regex::new(r"(?m)^ {2}[^ #\n].*$")?;

    let (mut found, mut problems) = (false, Vec::new());
    for (path, text) in files {
        if !path.starts_with(".github/workflows/") {
            continue;
        }
        let jobs = text.split_once("\njobs:\n").unwrap_or_default().1;
        let names: Vec<_> = job
            .captures_iter(jobs)
            .filter_map(|name| name.get(1))
            .collect();
        if names.is_empty() || entry.find_iter(jobs).count() != names.len() {
            problems.push(format!(
                "{path} has a job that this cannot read. It is `  name:`, right below `jobs:`"
            ));
        }
        for (name, body) in names.iter().zip(job.split(jobs).skip(1)) {
            let Some(title) = part(&title, body) else {
                continue;
            };
            found = true;
            let needed = part(&needs, body).unwrap_or_default();
            let needed: Vec<_> = needed
                .lines()
                .filter_map(|line| line.split('#').next())
                .flat_map(|line| line.split([' ', ',', '[', ']']))
                .collect();
            for other in names.iter().filter(|other| *other != name) {
                if !needed.contains(&other.as_str()) {
                    let other = other.as_str();
                    problems.push(format!(
                        "{path}: `{title}` passes whatever becomes of `{other}`"
                    ));
                }
            }
            if !body.lines().any(|line| line == "    if: always()") {
                problems.push(format!(
                    "{path}: `{title}` is left out when another job fails"
                ));
            }
        }
    }
    if !found {
        problems.push("no workflow has a job called `... Required`".to_owned());
    }
    Ok(problems)
}

/// What a job takes over from another is there for as long as somebody can run it again.
pub fn artifacts(files: &[File]) -> Result<Vec<String>, Failure> {
    let name = Regex::new(r"(?m)^ {10}name: (.+)$")?;
    let days = Regex::new(r"(?m)^ {10}retention-days: (\d+)$")?;
    let mut problems = Vec::new();
    for (path, text) in files {
        let steps = |action: &'static str| {
            let steps = text.split("\n      - ");
            steps.filter(move |step| step.contains(action))
        };
        for taken in steps("uses: actions/download-artifact@") {
            let taken = part(&name, taken).unwrap_or_default();
            let kept = steps("uses: actions/upload-artifact@")
                .find(|step| part(&name, step).as_ref() == Some(&taken))
                .and_then(|step| part(&days, step)?.parse::<u32>().ok());
            if kept.is_none_or(|days| days < RUN_AGAIN) {
                problems.push(format!(
                    "{path}: a job takes over `{taken}`, which is not kept for the {RUN_AGAIN} days \
                     in which it can be run again"
                ));
            }
        }
    }
    Ok(problems)
}

/// What the publishing jobs can do is there for a workflow or for the build of an image. A task that none calls any
/// more is one that nobody would notice breaking.
pub fn uncalled(files: &[File], tasks: &[&str]) -> Result<Vec<String>, Failure> {
    let mut run = Vec::new();
    for (_, text) in files {
        run.extend(commands(text)?);
    }
    let is_called = |task: &str| {
        // Where an image is built, the program is not installed.
        let ways = [
            format!("ci {task}"),
            format!("cargo run --locked -p openrunic-ci -- {task}"),
        ];
        run.iter()
            .any(|command| ways.iter().any(|words| begins(command, words)))
    };
    let uncalled = tasks.iter().filter(|task| !is_called(task));
    Ok(uncalled
        .map(|task| format!("no workflow and no Dockerfile calls `ci {task}`"))
        .collect())
}

/// The program of the publishing jobs is made of the standard library. A package would be built and run beside a token
/// that can write, or beside a secret.
pub fn own_program(manifest: &str) -> Option<String> {
    let mut lines = manifest.lines().map(str::trim);
    let mut is_built_with = false;
    let named = lines.find(|line| {
        if line.starts_with('[') {
            is_built_with = line.contains("dependencies") && !line.contains("dev-dependencies");
            // A table of its own names the package in its title.
            return is_built_with && !line.ends_with("dependencies]");
        }
        is_built_with && !line.is_empty() && !line.starts_with('#')
    });
    named.map(|line| {
        format!("crates/ci/Cargo.toml: `{line}` would run in the jobs that publish something or hold a secret")
    })
}

/// The program that an earlier run built is only used again while everything it is built from is the
/// same. So the key of it names each of our crates that it is built from.
pub fn kept_program(files: &[File], manifest: &str) -> Option<String> {
    let place = ".github/actions/xtask/action.yml";
    let key = files.iter().find(|(path, _)| path == place);
    let key = key.map(|(_, text)| text.as_str()).unwrap_or_default();
    let lines = manifest
        .lines()
        .filter(|line| *line != r#"name = "openrunic-xtask""#);
    let crates = lines.filter_map(|line| {
        let (_, name) = line.split_once("openrunic-")?;
        name.split(|sign: char| !sign.is_ascii_alphanumeric() && sign != '-')
            .next()
    });
    let mut crates = crates.chain(["xtask"]);
    let unnamed = crates.find(|name| !key.contains(&format!("'crates/{name}/**'")))?;
    Some(format!(
        "{place} keeps a program that is built from crates/{unnamed}, and its key does not name \
         'crates/{unnamed}/**'"
    ))
}
