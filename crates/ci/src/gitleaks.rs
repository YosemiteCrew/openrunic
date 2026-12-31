//! Looks for secrets in commits, and not only in the files as they are now.

use crate::{Failure, program};
use std::process::Command;

/// Looks through the commits that are in the history of the second one and not in that of the first.
///
/// Where there is nothing to start from, as on a new branch, it is the whole history. The first one is then empty, or
/// all zeros, or a commit that is not there any more.
pub fn run(arguments: &[String]) -> Result<(), Failure> {
    let [from, to] = arguments else {
        let why = "it needs the commit to start from, which may be empty, and the last one.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    };
    // What is passed on is the name that Git has for a commit, and never what this was given.
    let commit = |name: &str| {
        let options = ["rev-parse", "--verify", "--quiet", "--end-of-options"];
        let name = format!("{name}^{{commit}}");
        program::ask(Command::new("git").args(options).arg(name))
    };
    let (first, last) = (commit(from)?, commit(to)?);
    let range = match (first.said.trim(), last.said.trim()) {
        (_, "") => {
            let why = format!("Git has no commit \"{to}\". {}", last.complained);
            return Err(Failure::CouldNotRun(why.trim_end().to_owned()));
        }
        ("", last) => last.to_owned(),
        (first, last) => format!("{first}..{last}"),
    };

    // Git fails here for commits that it cannot read. Not every version of Gitleaks does: some find nothing in them and
    // call that clean.
    let count = program::said(Command::new("git").args(["rev-list", "--count", &range]))?;
    let count: u64 = count.trim().parse().map_err(|_| {
        Failure::CouldNotRun(format!("Git did not say how many commits {range} has."))
    })?;
    println!("Looking through {count} commits: {range}");
    // A comment that tells it to look away has no date, and in an older commit nobody comes across it again.
    let look = ["git", "--redact", "--verbose", "--ignore-gitleaks-allow"];
    let range = format!("--log-opts={range}");
    let gitleaks = &mut Command::new("gitleaks");
    program::run(gitleaks.args(look).args(["--exit-code", "1"]).arg(range))
}
