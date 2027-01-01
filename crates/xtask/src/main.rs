//! `cargo xtask`: lists the tasks of the library, or runs the one that is named.

use openrunic_xtask::{Failure, TASKS, repo};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1);
    let Some(name) = arguments.next() else {
        for task in TASKS {
            println!("{:<24} {}", task.name, task.about);
        }
        return ExitCode::SUCCESS;
    };
    let Some(task) = TASKS.iter().find(|task| task.name == name) else {
        eprintln!("There is no task called {name}. `cargo xtask` lists them.");
        return ExitCode::from(2);
    };
    let arguments: Vec<String> = arguments.collect();
    match repo::root().and_then(|root| (task.run)(&root, &arguments)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Found(what)) => {
            eprintln!("{what}");
            ExitCode::from(1)
        }
        Err(Failure::CouldNotRun(why)) => {
            eprintln!("{name} could not run: {why}");
            ExitCode::from(2)
        }
    }
}
