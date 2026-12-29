//! What is typed after the name of the program. The commands that need an installation or a database
//! have files of their own.

use openrunic_ops::{Ended, Error, run};

/// Runs a command that needs no installation, and answers with how it ended and what it said.
fn said(arguments: &[&str]) -> (Ended, String) {
    let arguments: Vec<_> = arguments
        .iter()
        .map(|&argument| argument.to_owned())
        .collect();
    let mut output = Vec::new();
    let ended = run(&arguments, &mut output).unwrap();
    (ended, String::from_utf8(output).unwrap())
}

const COMMANDS: &str = "\
cargo ops <command>

  doctor                    check prerequisites
  setup [--skip-build]      first run: env, images, migrations, seed, timing
  backup                    take a verified-shape logical backup
  verify-backup [manifest]  restore the backup into a scratch database and compare
  restore [manifest]        restore a backup  [--into <db>] [--yes]
                            without --into it ends with 3 when the backup lacks a migration of this
                            release, and with 4 when it has one that this release does not know
  upgrade [--apply]         pre-flight; applies only with --apply  [--force]
  lint-migrations           report destructive migration statements  [--annotate] [--strict] [--dir <path>]
  terminology verify        check a code system load before any row is written
                            --manifest <path> --content <path> [--format ndjson|tsv] [--emit <path>]

";

#[test]
fn the_commands_are_listed_for_whoever_asks() {
    assert_eq!(said(&[]), (Ended::Done, COMMANDS.to_owned()));
    assert_eq!(said(&["--help"]), (Ended::Done, COMMANDS.to_owned()));
}

#[test]
fn a_command_that_does_not_exist_is_a_mistake() {
    for command in ["backups", "help", "-h", "", "--yes", "BACKUP"] {
        let expected = (Ended::NotDone, COMMANDS.to_owned());
        assert_eq!(said(&[command]), expected, "{command}");
    }
}

#[test]
fn a_command_whose_output_was_lost_does_not_end_well() {
    let mut room = [0; 8];
    let error = run(&[], &mut room.as_mut_slice()).unwrap_err();
    assert_eq!(&room, b"cargo op");
    assert!(matches!(error, Error::Output(_)), "{error}");
    assert!(
        error
            .to_string()
            .starts_with("The output could not be written: "),
        "{error}"
    );
}
