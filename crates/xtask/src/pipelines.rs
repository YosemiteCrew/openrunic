//! The pipelines hold together, and `cargo xtask verify` does on your computer what they do.
//!
//! Each rule here is about something that goes wrong without anything being red: a gate that somebody
//! only learns of from the push that fails it, a job whose failure stops nobody, a result that is gone
//! when the job that needs it is run again, a check that is older than the change it judges.

use crate::workflows::{self, File, Job, Step, begin, inside, text};
use crate::{Failure, TASKS, blobs, verify};
use serde_json::{Map, Value};
use std::path::Path;

/// How many days GitHub lets somebody run a failed job again.
const RUN_AGAIN: u64 = 30;

/// Looks at every workflow and action as it is staged, and at how the images are built.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let is_image = |path: &str| path.ends_with("Dockerfile");
    let mut tracked = blobs::tracked(root)?;
    tracked.retain(|file| file.path.starts_with(".github/") || is_image(&file.path));
    let texts = blobs::texts(root, &tracked)?;
    let files: Vec<(String, String)> = tracked
        .into_iter()
        .zip(texts)
        .map(|(file, text)| (file.path, text.unwrap_or_default()))
        .collect();
    let workflows = workflows::read_all(&files)?;
    let images = files.iter().filter(|(path, _)| is_image(path));
    let images: Vec<_> = images.map(|(_, text)| text.as_str()).collect();
    let tasks: Vec<_> = TASKS.iter().map(|task| task.name).collect();
    let published: Vec<_> = openrunic_ci::TASKS.iter().map(|task| task.name).collect();

    let mut problems = gates(&workflows, verify::STEPS, verify::LEFT_OUT, &tasks);
    problems.extend(let_off(&workflows));
    problems.extend(aggregates(&workflows, MAY_BE_LEFT_OUT));
    problems.extend(artifacts(&workflows));
    problems.extend(kept_program(&workflows, include_str!("../Cargo.toml")));
    problems.extend(uncalled(&workflows, &images, &published));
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

/// What a person runs, or Git. Every other task that `verify` leaves out has to be in a workflow, or nobody would notice
/// that a check is not asked any more.
const BY_HAND: [&str; 4] = [
    "xtask hook",
    "xtask hooks",
    "xtask staged-files",
    "xtask verify",
];

/// The conditions that a gate may have. The first runs it whatever became of the one before it. The second leaves a job
/// to its twin, which asks the same at night about both branches.
const CONDITIONS: [&str; 2] = ["${{ !cancelled() }}", "github.event_name != 'schedule'"];

/// Everything that is run with cargo or with our own programs, in a workflow or by hand, is a step of `verify` or is left
/// out of it with a reason. Neither list has what nothing runs any more, and each step of `verify` is asked of every pull
/// request.
#[must_use]
pub fn gates(
    files: &[File],
    steps: &[&str],
    left_out: &[(&str, &str)],
    tasks: &[&str],
) -> Vec<String> {
    let left_out: Vec<_> = left_out.iter().map(|(words, _)| *words).collect();
    let listed = [steps, &left_out].concat();
    // Each command with whether every pull request is asked for it.
    let (mut run, mut problems) = (Vec::new(), Vec::new());
    for file in files {
        for job in &file.jobs {
            for step in &job.steps {
                let is_asked = is_for_changes(file) && may_run(&job.about) && may_run(&step.about);
                for words in step.commands.iter().flat_map(|command| command.and_inner()) {
                    let is_ours = ["cargo", "xtask", "ci"]
                        .iter()
                        .any(|ours| begin(words, ours));
                    if is_ours && !listed.iter().any(|known| begin(words, known)) {
                        problems.push(format!(
                            "{} runs `{}`, which is no step of `cargo xtask verify` and has no reason \
                             there",
                            step.place,
                            words.join(" ")
                        ));
                    }
                    run.push((words, is_asked));
                }
            }
        }
    }
    let tasks: Vec<_> = tasks.iter().map(|task| format!("xtask {task}")).collect();
    for task in &tasks {
        if !listed.iter().any(|words| is_begun_by(words, task)) {
            problems.push(format!(
                "`cargo {task}` is no step of `cargo xtask verify` and has no reason there"
            ));
        }
    }
    let is_asked = |step: &str| {
        run.iter()
            .any(|(words, asked)| *asked && begin(words, step))
    };
    for step in steps.iter().filter(|step| !is_asked(step)) {
        problems.push(format!(
            "no workflow runs `{step}` for every pull request, and it is a step of `cargo xtask \
             verify`"
        ));
    }
    for words in left_out {
        let is_by_hand = BY_HAND.contains(&words) && tasks.iter().any(|task| task == words);
        let is_run = run.iter().any(|(command, _)| begin(command, words));
        if steps.iter().any(|step| is_begun_by(step, words)) {
            problems.push(format!(
                "`{words}` is a step of `cargo xtask verify` and left out of it"
            ));
        } else if !is_by_hand && !is_run {
            problems.push(format!(
                "`{words}` is left out of `cargo xtask verify`, and nothing runs it"
            ));
        }
    }
    problems
}

/// Whether a command that is on a list begins with these words.
fn is_begun_by(command: &str, words: &str) -> bool {
    let rest = command.strip_prefix(words);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// Whether GitHub starts this for every pull request into `dev`, whatever files it changes, and again for each push.
fn is_for_changes(file: &File) -> bool {
    match file.about.get("on") {
        Some(Value::String(event)) => event == "pull_request",
        Some(Value::Array(events)) => events.iter().any(|event| event == "pull_request"),
        Some(Value::Object(events)) => events.get("pull_request").is_some_and(|only| {
            // Without a list, GitHub takes all branches, and these two of the types. One that begins with a `!` takes
            // something away again.
            let has = |list: &str, names: &[&str]| {
                only.get(list).is_none_or(|list| {
                    let list: Vec<_> = list.as_array().into_iter().flatten().collect();
                    let takes_away =
                        |name: &&Value| name.as_str().is_none_or(|name| name.starts_with('!'));
                    names.iter().all(|name| list.iter().any(|one| *one == name))
                        && !list.iter().any(takes_away)
                })
            };
            let ignores = ["paths", "paths-ignore", "branches-ignore"];
            has("branches", &["dev"])
                && has("types", &["opened", "synchronize"])
                && ignores.iter().all(|list| only.get(list).is_none())
        }),
        _ => false,
    }
}

/// Whether a job or a step has no condition, or one that a gate may have.
fn may_run(about: &Map<String, Value>) -> bool {
    let condition = about.get("if");
    condition.is_none_or(|condition| CONDITIONS.iter().any(|known| condition == known))
}

/// The one action that may fail and leave its job as it was. It shows on a page of GitHub what a scanner has found, and
/// the scanner itself has failed for that before.
const MAY_FAIL: &str = "github/codeql-action/upload-sarif@";

/// Whatever is let off: a job or a step that may fail without anybody hearing of it, and one with a condition that has
/// been decided once and for all.
#[must_use]
pub fn let_off(files: &[File]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut look = |place: &str, about: &Map<String, Value>| {
        let only_shows = text(about, "uses").is_some_and(|action| action.starts_with(MAY_FAIL));
        if !only_shows
            && about
                .get("continue-on-error")
                .is_some_and(|value| value != false)
        {
            problems.push(format!(
                "{place} may fail, and everything goes on as if it had not"
            ));
        }
        // What GitHub knows is behind a dot or comes out of a function.
        let is_decided = match about.get("if") {
            Some(Value::String(condition)) => !condition.contains(['.', '(']),
            Some(_) => true,
            None => false,
        };
        if is_decided {
            problems.push(format!("{place} has a condition that is always the same"));
        }
    };
    for file in files {
        for job in &file.jobs {
            look(&format!("{}, job {}", file.path, job.id), &job.about);
            for step in &job.steps {
                look(&step.place, &step.about);
            }
        }
    }
    problems
}

/// The jobs that a check of a whole workflow may let be left out: the check, the job, and when it is.
pub const MAY_BE_LEFT_OUT: &[(&str, &str, &str)] = &[
    (
        "CI Required",
        "sonar-scan",
        "it needs a token, which a pull request from another repository does not get",
    ),
    (
        "CI Required",
        "sonar-bar",
        "it reads what `sonar-scan` had published",
    ),
    (
        "Storybook Required",
        "publish",
        "it publishes the gallery, from `main` alone",
    ),
    (
        "Supply Chain Required",
        "publish-release-sboms",
        "it adds the lists to a release, when there is one",
    ),
];

/// A check that the rules of a branch ask for stands for every job of its file. One that is left out
/// counts as passed, so it also has to run when another job has failed, and on no other condition.
/// Then it has to look at what became of them, because by itself it ends well whatever that is.
///
/// It does nothing else, and it asks `ci`. That is built from the commit in every job, and `xtask` may
/// have been built from an earlier one.
#[must_use]
pub fn aggregates(files: &[File], may_be_left_out: &[(&str, &str, &str)]) -> Vec<String> {
    let (mut found, mut problems) = (false, Vec::new());
    let mut let_go = Vec::new();
    for file in files {
        let path = &file.path;
        for job in &file.jobs {
            let title = text(&job.about, "name").unwrap_or_default();
            if !title.ends_with(" Required") {
                continue;
            }
            found = true;
            let needed: Vec<&Value> = match job.about.get("needs") {
                Some(Value::Array(jobs)) => jobs.iter().collect(),
                one => one.into_iter().collect(),
            };
            for other in file.jobs.iter().filter(|other| other.id != job.id) {
                if !needed.iter().any(|needed| **needed == other.id) {
                    let other = &other.id;
                    problems.push(format!(
                        "{path}: `{title}` passes whatever becomes of `{other}`"
                    ));
                }
            }
            let condition = text(&job.about, "if").unwrap_or_default();
            if !["always()", "${{ always() }}"].contains(&condition) {
                problems.push(format!(
                    "{path}: `{title}` is left out when another job fails"
                ));
            }
            let Some(left_out) = asks(job) else {
                problems.push(format!(
                    "{path}: `{title}` does not ask `ci results` what became of the others, and \
                     nothing else"
                ));
                continue;
            };
            for other in left_out {
                let known = may_be_left_out
                    .iter()
                    .find(|(check, job, _)| *check == title && *job == other);
                match known {
                    Some(known) => let_go.push(known),
                    None => problems.push(format!(
                        "{path}: `{title}` passes when `{other}` is left out, and nothing here says why"
                    )),
                }
            }
        }
    }
    if !found {
        problems.push("no workflow has a job called `... Required`".to_owned());
    }
    let unneeded = may_be_left_out
        .iter()
        .filter(|known| !let_go.contains(known));
    problems.extend(unneeded.map(|(check, job, _)| {
        format!("`{job}` may be left out for `{check}`, and that does not let it")
    }));
    problems
}

/// The last commit of a pull request, or the one that was merged. The jobs of two workflows look at that one, and not at
/// what GitHub makes of a pull request and its base.
const LAST_COMMIT: &str = "${{ github.event.pull_request.head.sha || github.sha }}";

/// The jobs that this one lets be left out, when all it does is to ask what became of the others: it gets the commit,
/// builds `ci`, and has that look.
fn asks(job: &Job) -> Option<Vec<&str>> {
    let [checkout, install, look] = job.steps.as_slice() else {
        return None;
    };
    let [command] = look.commands.as_slice() else {
        return None;
    };
    // Anything else could make it another commit than the one that is judged.
    let of_checkout = checkout.about.get("with").and_then(Value::as_object);
    let mut of_checkout = of_checkout.into_iter().flatten();
    let is_harmless = |(name, value): (&String, &Value)| {
        name == "persist-credentials" || (name == "ref" && value == LAST_COMMIT)
    };
    let is_right = text(&checkout.about, "uses")?.starts_with("actions/checkout@")
        && of_checkout.all(is_harmless)
        && text(&install.about, "uses")? == "./.github/actions/ci"
        && [checkout, install, look]
            .iter()
            .all(|step| !step.about.contains_key("if"))
        && inside(&look.about, &["env", "RESULTS"])? == "${{ toJSON(needs) }}"
        && command.begins("ci results");
    let named = command.words.iter().skip(2).map(String::as_str);
    is_right.then(|| named.filter(|word| *word != "--may-be-left-out").collect())
}

/// What a job takes over from another is there for as long as somebody can run it again.
#[must_use]
pub fn artifacts(files: &[File]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files {
        let steps = |action: &'static str| {
            let steps = file.jobs.iter().flat_map(|job| &job.steps);
            steps.filter(move |step| {
                text(&step.about, "uses").is_some_and(|used| used.starts_with(action))
            })
        };
        let name = |step: &Step| inside(&step.about, &["with", "name"]).cloned();
        for taken in steps("actions/download-artifact@") {
            let taken = name(taken).unwrap_or_default();
            let kept =
                steps("actions/upload-artifact@").find(|step| name(step) == Some(taken.clone()));
            let days = kept.and_then(|step| inside(&step.about, &["with", "retention-days"]));
            if days
                .and_then(Value::as_u64)
                .is_none_or(|days| days < RUN_AGAIN)
            {
                problems.push(format!(
                    "{}: a job takes over {taken}, which is not kept for the {RUN_AGAIN} days in which \
                     it can be run again",
                    file.path
                ));
            }
        }
    }
    problems
}

/// What the publishing jobs can do is there for a workflow or for the build of an image. A task that none calls any more
/// is one that nobody would notice breaking.
#[must_use]
pub fn uncalled(files: &[File], images: &[&str], tasks: &[&str]) -> Vec<String> {
    let steps = files
        .iter()
        .flat_map(|file| &file.jobs)
        .flat_map(|job| &job.steps);
    let run: Vec<_> = steps.flat_map(|step| &step.commands).collect();
    // Where an image is built, the program is not installed.
    let build: Vec<_> = images
        .iter()
        .flat_map(|image| workflows::commands(image))
        .collect();
    let is_called = |task: &str| {
        let on_a_runner = format!("ci {task}");
        let in_an_image = format!("RUN cargo run --locked -p openrunic-ci -- {task}");
        run.iter().any(|command| command.begins(&on_a_runner))
            || build.iter().any(|command| command.begins(&in_an_image))
    };
    let uncalled = tasks.iter().filter(|task| !is_called(task));
    uncalled
        .map(|task| format!("no workflow and no Dockerfile calls `ci {task}`"))
        .collect()
}

/// The program of the publishing jobs is made of the standard library. A package would be built and run beside a token
/// that can write, or beside a secret.
pub fn own_program(manifest: &str) -> Option<String> {
    let mut lines = manifest.lines().map(str::trim);
    // Above the first table, a dependency can be a line of its own as well.
    let mut is_built_with = true;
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
    let action = files.iter().find(|file| file.path == place);
    let steps = action
        .iter()
        .flat_map(|file| &file.jobs)
        .flat_map(|job| &job.steps);
    let keys = steps.filter_map(|step| inside(&step.about, &["with", "key"])?.as_str());
    let key = keys.collect::<String>();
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
