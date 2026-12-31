//! What somebody sees who starts the program, and what GitHub is told.

use crate::support::Runner;
use openrunic_ci::TASKS;

#[test]
fn without_a_name_it_lists_what_it_can_do() {
    let ran = Runner::new().ci(&[], &[]);
    assert_eq!(ran.code, Some(0));
    for task in TASKS {
        assert!(
            ran.out
                .contains(&format!("{:<12} {}", task.name, task.about)),
            "{}",
            ran.out
        );
    }
}

#[test]
fn a_task_that_there_is_not_could_not_run() {
    let ran = Runner::new().ci(&["relase"], &[]);
    assert_eq!(ran.code, Some(2));
    assert_eq!(
        ran.out,
        "::error::There is no task called relase. Without a name, `cargo ci` lists them.\n"
    );
}
