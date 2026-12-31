//! Telling another program something, and hearing what became of it.

use openrunic_ci::Failure;
use openrunic_ci::program::{ask, feed, run, said};
use std::process::Command;

#[test]
fn a_program_is_told_more_than_a_pipe_holds_while_it_answers() {
    let said = vec![b'x'; 1 << 20];
    assert!(feed(&mut Command::new("cat"), &said).unwrap() == said);
}

#[test]
fn a_program_that_fails_says_why_in_its_own_words() {
    let mut fails = Command::new("sh");
    fails.args([
        "-c",
        "echo 'half an answer'; echo ' no such thing ' >&2; exit 3",
    ]);
    assert_eq!(feed(&mut fails, b""), Err("no such thing".into()));
    assert_eq!(
        feed(&mut Command::new("false"), b""),
        Err("false: exit status: 1".into())
    );
}

#[test]
fn a_program_that_is_not_there_did_not_start() {
    let why = feed(&mut Command::new("no-such-program"), b"").unwrap_err();
    assert!(why.starts_with("no-such-program did not start: "), "{why}");
}

#[test]
fn a_program_that_stops_listening_has_not_answered_the_question() {
    let question = vec![b'x'; 1 << 20];
    assert_eq!(
        feed(&mut Command::new("true"), &question),
        Err("true did not take all it was given".into())
    );
}

/// The exit code that a failure ends the program with, and what it says.
fn told(failure: Failure) -> (u8, String) {
    match failure {
        Failure::Found(what) => (1, what),
        Failure::CouldNotRun(why) => (2, why),
    }
}

fn shell(script: &str) -> Command {
    let mut shell = Command::new("sh");
    shell.args(["-c", script]);
    shell
}

#[test]
fn what_a_program_answers_is_known_whatever_became_of_it() {
    let answer = ask(&mut shell("echo made-up; echo why >&2; exit 3")).unwrap();
    assert!(!answer.is_good);
    assert_eq!(answer.code, Some(3));
    assert_eq!(answer.said, "made-up\n");
    assert_eq!(answer.complained, "why\n");
    // Nothing waits for somebody to type something.
    assert_eq!(ask(&mut shell("cat")).unwrap().said, "");
}

#[test]
fn a_program_that_has_to_succeed_says_why_it_did_not() {
    assert_eq!(said(&mut shell("echo made-up")).unwrap(), "made-up\n");
    let failed = said(&mut shell("echo half; echo why >&2; exit 1")).unwrap_err();
    assert_eq!(told(failed), (2, "sh failed: why".to_owned()));
    assert!(run(&mut shell("exit 0")).is_ok());
    let failed = run(&mut shell("exit 3")).unwrap_err();
    assert_eq!(
        told(failed),
        (1, "sh did not succeed: exit status: 3.".to_owned())
    );
}

#[test]
fn a_program_that_is_not_there_could_not_run() {
    let missing = || Command::new("no-such-program");
    for failure in [
        ask(&mut missing()).unwrap_err(),
        said(&mut missing()).unwrap_err(),
        run(&mut missing()).unwrap_err(),
    ] {
        let (code, why) = told(failure);
        assert_eq!(code, 2);
        assert!(why.starts_with("no-such-program did not start: "), "{why}");
    }
}
