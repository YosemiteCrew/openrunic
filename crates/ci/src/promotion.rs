//! What is merged into `main` comes from `dev`, and `main` has nothing that `dev` lacks.
//!
//! `main` is what a clinic installs, and `dev` is where everything has been built and tested together. The rules of a
//! branch on GitHub cannot say that only one other branch may be merged into it. So promotion-guard.yaml asks here.

use crate::{Failure, program, runner};
use std::process::Command;

/// Asks one of the two, for the pull request that the variables tell of.
pub fn run(arguments: &[String]) -> Result<(), Failure> {
    match arguments {
        [which] if which == "source" => source(),
        [which] if which == "drift" => drift(),
        _ => Err(Failure::CouldNotRun(
            "it needs to know which of the two to ask, source or drift.".to_owned(),
        )),
    }
}

/// The branch that is to be merged is `dev`, and it is the one of this repository.
///
/// The name of a branch is unique in one repository and not on all of GitHub. Anyone can fork this one, push a branch
/// that is called `dev` there too, and open a pull request from it. By the name alone that would be a promotion, and
/// what it brings has never been through the gate.
fn source() -> Result<(), Failure> {
    let ours = runner::needed("BASE_REPO")?;
    let branch = runner::needed("HEAD_REF")?;
    // Empty when the fork is gone, and that is not ours either.
    let theirs = runner::given("HEAD_REPO").unwrap_or_default();
    let is_dev = branch == "dev";
    if theirs == ours && is_dev {
        println!("Source is {ours}:dev. This is a promotion.");
        return Ok(());
    }
    Err(Failure::Found(if is_dev {
        // It looks like a promotion and is none.
        format!(
            "This pull request merges '{theirs}:dev' into main, not '{ours}:dev'.\n\
             A branch name is unique within a repository, not across GitHub, so a fork branch called dev is not this \
             repository's integration branch and has not been through the gate against the integrated tree.\n\
             Open this against dev instead; it reaches main with the next promotion."
        )
    } else if runner::given("ACTOR").as_deref() == Some("dependabot[bot]") {
        // Nobody has picked the wrong branch here. The settings of Dependabot are not what they were.
        format!(
            "Dependabot opened this pull request against main from '{branch}'.\n\
             Dependency updates belong on dev, pooled into a single pull request.\n\
             Check target-branch in .github/dependabot.yml on the DEFAULT branch, and confirm Dependabot security \
             updates are still disabled in settings (those ignore target-branch and always aim at the default branch)."
        )
    } else {
        format!(
            "This pull request merges '{theirs}:{branch}' into main. Only dev may do that.\n\
             main is what a clinic installs, and dev is where the gate runs against the integrated tree. Retarget \
             this pull request at dev; it reaches main with the next promotion (see RELEASING.md)."
        )
    }))
}

/// `main` has nothing of its own to lose.
///
/// A change that was made on `main` alone was never built or tested together with `dev`. It would be missing from `dev`
/// afterwards as well, so the next promotion would quietly disagree with the release before it.
///
/// To count commits does not answer this. Every promotion is a commit that merges, so `main` always has some that `dev`
/// lacks. The question is about what is in them: the two are merged, and what comes of it has to be `dev` again.
fn drift() -> Result<(), Failure> {
    let (main, source) = (runner::needed("BASE_SHA")?, runner::needed("HEAD_SHA")?);
    let git = |arguments: &[&str]| {
        let mut git = Command::new("git");
        git.args(arguments);
        git
    };
    let options = ["merge-tree", "--write-tree", "--name-only", "--no-messages"];
    let answer = program::ask(git(&options).args([&source, &main]))?;
    // What came of it is on the first line, also when there is a conflict. Git ends with 1 for that, and for a commit
    // that it does not have. Then it says nothing here.
    let (merged, files) = answer.said.split_once('\n').unwrap_or_default();
    if merged.is_empty() || !matches!(answer.code, Some(0 | 1)) {
        let why = format!(
            "git merge-tree could not look: {}",
            answer.complained.trim()
        );
        return Err(Failure::CouldNotRun(why));
    }
    if !answer.is_good {
        return Err(Failure::Found(format!(
            "main and the source branch change the same lines in different ways:\n{files}\
             Merge main into dev in a pull request, resolve it there, then promote."
        )));
    }
    let there = program::said(&mut git(&["rev-parse", &format!("{source}^{{tree}}")]))?;
    if merged != there.trim() {
        let changes = program::said(&mut git(&["diff", "--stat", &source, merged]))?;
        return Err(Failure::Found(format!(
            "main holds changes the source branch does not have:\n{changes}\
             Bring them into dev with a pull request, then promote (see RELEASING.md)."
        )));
    }
    println!("main has nothing the source branch lacks.");
    Ok(())
}
