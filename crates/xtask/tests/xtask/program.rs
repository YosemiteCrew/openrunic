//! Telling another program something, and hearing what became of it.

use openrunic_xtask::program::feed;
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
