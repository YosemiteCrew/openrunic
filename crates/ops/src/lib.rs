//! What somebody who hosts openrunic runs.
//!
//! These commands are typed twice a year, by somebody who has other work, and at the worst possible
//! moment. So each says what it does and what came of it and, wherever there is something to do next,
//! what that is.

mod backup;
pub mod environment;
mod error;
mod installation;
pub mod manifest;
pub mod migrations;
mod postgres;
mod process;
mod setup;
mod terminology;
pub mod upgrade;

use std::{
    fmt::Display,
    io::{self, Write},
    path::{Component, Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

pub use error::Error;
pub use process::redact;

use installation::{MIGRATIONS, current_folder, find};

const USAGE: &str = "cargo ops <command>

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

/// How a command ended that nothing has stopped.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ended {
    /// It did what it is for.
    Done,
    /// It did not, or it found something that is not as it should be.
    NotDone,
    /// The practice is back as an earlier release left it. That one can go on with it, and this one only after
    /// an upgrade. A script that starts something next has to know which of the two it wants.
    Earlier,
    /// It is back as a later release left it. That one can go on with it. Whether this one can depends on what
    /// that one has changed, and nobody here knows that.
    Later,
}

impl From<bool> for Ended {
    fn from(is_done: bool) -> Self {
        if is_done { Self::Done } else { Self::NotDone }
    }
}

impl From<Ended> for ExitCode {
    /// 2 is left out. To a shell and to many programs it means that something was typed wrong.
    fn from(ended: Ended) -> Self {
        match ended {
            Ended::Done => Self::SUCCESS,
            Ended::NotDone => Self::FAILURE,
            Ended::Earlier => 3.into(),
            Ended::Later => 4.into(),
        }
    }
}

/// Runs the command these arguments ask for, and answers how it ended. What it has to say goes to
/// `output`.
///
/// # Errors
///
/// When it had to stop, and when it did not but something of what it said could not be written.
pub fn run(arguments: &[String], output: &mut dyn Write) -> Result<Ended, Error> {
    let output = &mut Output {
        to: output,
        lost: None,
    };
    let (command, rest) = match arguments {
        [command, rest @ ..] => (command.as_str(), rest),
        [] => ("--help", arguments),
    };
    if let Some(unknown) = unknown(command, rest) {
        return Err(Error::Unknown(unknown.to_owned()));
    }
    let arguments = &Arguments(rest);
    let ended = match command {
        "doctor" => setup::doctor(output)?.into(),
        "setup" => setup::setup(arguments, output)?.into(),
        "backup" => backup::take(output)?.into(),
        "verify-backup" => backup::verify(arguments, output)?.into(),
        "restore" => backup::restore(arguments, output)?,
        "upgrade" => upgrade::upgrade(arguments, output)?.into(),
        "lint-migrations" => lint_migrations(arguments, output)?.into(),
        "terminology" => terminology::terminology(arguments, output)?.into(),
        _ => {
            output.line(USAGE);
            (command == "--help").into()
        }
    };
    output
        .lost
        .take()
        .map_or(Ok(ended), |cause| Err(Error::Output(cause)))
}

/// The first word that a command does not know what to do with. It is not passed over: with `--into=copy`, `-into copy` or
/// only `copy` a restore would not know that it is to leave the live database alone.
fn unknown<'a>(command: &str, words: &'a [String]) -> Option<&'a str> {
    // Its flags, those that a word belongs to, and how many words it takes besides.
    let (flags, with_a_word, mut others): (&[&str], &[&str], usize) = match command {
        "setup" => (&["--skip-build"], &[], 0),
        "verify-backup" => (&[], &[], 1),
        "restore" => (&["--yes"], &["--into"], 1),
        "upgrade" => (&["--apply", "--force"], &[], 0),
        "lint-migrations" => (&["--annotate", "--strict"], &["--dir"], 0),
        // It has a page of its own about itself.
        "terminology" => (
            &["--help"],
            &["--manifest", "--content", "--format", "--emit"],
            1,
        ),
        "doctor" | "backup" => (&[], &[], 0),
        // It is no command either, and gets the list of them.
        _ => return None,
    };
    let mut words = words.iter().map(String::as_str);
    while let Some(word) = words.next() {
        if with_a_word.contains(&word) {
            words.next();
        } else if !flags.contains(&word) {
            if word.starts_with('-') || others == 0 {
                return Some(word);
            }
            others -= 1;
        }
    }
    None
}

/// Reports every migration that takes something away.
///
/// That is no failure unless it is asked to be one. Such a migration is the second half of a change
/// that was announced a release ago. What must not happen is that nobody notices it.
fn lint_migrations(arguments: &Arguments, output: &mut Output) -> Result<bool, Error> {
    let root = find()?;
    let folder = if arguments.has("--dir") {
        typed_path(arguments.value("--dir").unwrap_or_default())?
    } else {
        root.as_ref().ok_or(Error::NoInstallation)?.join(MIGRATIONS)
    };
    // Where the folder is in the repository is what a reader and a workflow can follow.
    let inside = root
        .as_ref()
        .and_then(|root| folder.strip_prefix(root).ok());
    let inside = inside.filter(|path| !path.as_os_str().is_empty());
    let shown = inside.unwrap_or(&folder);

    let report = migrations::lint(&migrations::read(&folder)?);
    let is_clean = report
        .0
        .iter()
        .all(|migration| migration.findings.is_empty());
    if arguments.has("--annotate") && !is_clean {
        output.line(report.annotations(shown));
    }
    output.line(report.describe(shown));
    Ok(is_clean || !arguments.has("--strict"))
}

/// What was typed after the name of a command, which knows what to do with every word of it.
struct Arguments<'a>(&'a [String]);

impl Arguments<'_> {
    fn first(&self) -> Option<&str> {
        self.0.first().map(String::as_str)
    }

    fn has(&self, flag: &str) -> bool {
        self.0.iter().any(|argument| argument == flag)
    }

    /// What comes after a flag. Nothing does when it is not there, or is the last word.
    fn value(&self, flag: &str) -> Option<&str> {
        let mut after = self.0.iter().skip_while(|argument| *argument != flag);
        after.nth(1).map(String::as_str)
    }

    /// The first word that is neither a flag nor the name of the database after `--into`. Somebody
    /// in the middle of an incident types that flag first, and the name after it must not be taken
    /// for the backup.
    fn positional(&self) -> Option<&str> {
        let into = self.0.iter().position(|argument| argument == "--into");
        let value = into.map(|flag| flag + 1);
        let mut words = self
            .0
            .iter()
            .enumerate()
            .filter(|(at, word)| !word.starts_with("--") && Some(*at) != value);
        words.next().map(|(_, word)| word.as_str())
    }
}

/// Where a command says what it does.
///
/// What was begun is finished, whether or not anybody can read about it any more. A restore that
/// stopped because its output has nowhere to go would leave a database behind that the API cannot
/// use. So what cannot be written is lost, and how the command ends says that it was.
struct Output<'a> {
    to: &'a mut dyn Write,
    /// Why the first of it could not be written.
    lost: Option<io::Error>,
}

impl Output<'_> {
    fn line(&mut self, text: impl Display) {
        // This is the one below, which takes everything.
        let _ = writeln!(self, "{text}");
    }
}

impl Write for Output<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.lost.is_none() {
            self.lost = self.to.write_all(bytes).err();
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Something that was looked at, and whether it is as it should be.
struct Check {
    name: &'static str,
    is_ok: bool,
    detail: String,
    /// What to do when it is not.
    fix: Option<&'static str>,
}

impl Check {
    /// The line it gets in a report, with this word in front of what is not as it should be.
    fn line(&self, otherwise: &str, width: usize) -> String {
        let how = if self.is_ok { "ok" } else { otherwise };
        format!("  {how:<4}  {:<width$} {}", self.name, self.detail)
    }
}

/// Whether this is a plain name: letters, digits and underscores, and no digit at the start.
fn is_name(text: &str) -> bool {
    text.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        && text
            .chars()
            .all(|next| next.is_ascii_alphanumeric() || next == '_')
}

/// A path the way the operator typed it, from the folder it was typed in.
fn typed_path(path: &str) -> Result<PathBuf, Error> {
    Ok(tidy(&current_folder()?.join(path)))
}

/// The same path without the `.` and `..` in it.
fn tidy(path: &Path) -> PathBuf {
    let mut tidy = PathBuf::new();
    for part in path.components() {
        if part == Component::ParentDir {
            tidy.pop();
        } else {
            tidy.push(part);
        }
    }
    tidy
}

fn seconds(time: Duration) -> String {
    format!("{:.1}s", time.as_secs_f64())
}

/// This many bytes in megabytes, to the nearest tenth.
fn megabytes(bytes: u64) -> String {
    let tenths = (bytes * 10 + (1 << 19)) >> 20;
    format!("{}.{}", tenths / 10, tenths % 10)
}
