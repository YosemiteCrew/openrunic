//! `ci`: lists the tasks of the library, or runs the one that is named.

use openrunic_ci::{Failure, TASKS, runner};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1);
    let Some(name) = arguments.next() else {
        for task in TASKS {
            println!("{:<12} {}", task.name, task.about);
        }
        return ExitCode::SUCCESS;
    };
    let Some(task) = TASKS.iter().find(|task| task.name == name) else {
        runner::error(&format!(
            "There is no task called {name}. Without a name, `cargo ci` lists them."
        ));
        return ExitCode::from(2);
    };
    let arguments: Vec<String> = arguments.collect();
    match (task.run)(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Found(what)) => {
            runner::error(&what);
            ExitCode::from(1)
        }
        Err(Failure::CouldNotRun(why)) => {
            runner::error(&format!("{name} could not run: {why}"));
            ExitCode::from(2)
        }
    }
}
