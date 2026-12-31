//! Every job that this one waits for has succeeded.
//!
//! The rules of a branch ask for one check of a workflow, and its job stands for all the others. It runs whatever became
//! of them, and GitHub tells it how each of them ended. A job that was cancelled or left out has found nothing, so nothing
//! counts but a success.
//!
//! Some jobs may be left out, because they are not there for every change. The workflow names each of them, and not what
//! their names have in common: a job that is added later would be let off with them. One that was run has to succeed like
//! any other.

use crate::program::jq;
use crate::{Failure, runner};

/// The task. `RESULTS` is what GitHub knows about the jobs, `toJSON(needs)`, and `--may-be-left-out` goes before the name
/// of each that may be.
pub fn run(arguments: &[String]) -> Result<(), Failure> {
    let mut may_be_left_out = Vec::new();
    for option in arguments.chunks(2) {
        match option {
            [option, job] if option == "--may-be-left-out" => may_be_left_out.push(job.as_str()),
            _ => {
                let why = "it takes --may-be-left-out <job>, once for each, and nothing else.";
                return Err(Failure::CouldNotRun(why.to_owned()));
            }
        }
    }
    // Each job is a line: its name, a tab, and how it ended.
    let each =
        r#"to_entries[] | [.key, (.value.result? // "GitHub does not say how it ended")] | @tsv"#;
    let jobs = jq(each, runner::needed("RESULTS")?.as_bytes())?;
    let jobs: Vec<_> = jobs
        .lines()
        .map(|job| job.split_once('\t').unwrap_or((job, "")))
        .collect();
    if jobs.is_empty() {
        let why = "RESULTS has no job in it, so nothing has succeeded.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    // Nobody would notice a name that is misspelt before that job is left out, nor one of a job that is gone.
    let is_known = |name: &str| jobs.iter().any(|(job, _)| *job == name);
    if let Some(job) = may_be_left_out.iter().find(|job| !is_known(job)) {
        let why =
            format!("{job} may be left out, and this job does not wait for one of that name.");
        return Err(Failure::CouldNotRun(why));
    }

    let mut bad = Vec::new();
    for (job, result) in jobs {
        if result == "success" || (result == "skipped" && may_be_left_out.contains(&job)) {
            println!("{job}: {result}");
        } else {
            bad.push(format!("{job}: {result}"));
        }
    }
    if bad.is_empty() {
        println!("Every job of this run has succeeded or may be left out.");
        return Ok(());
    }
    Err(Failure::Found(format!(
        "Not every job of this run has succeeded:\n{}",
        bad.join("\n")
    )))
}
