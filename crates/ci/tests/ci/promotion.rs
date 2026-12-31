//! Pull requests to `main`: which branch they come from, and what `main` would lose.

use crate::support::{Ran, Runner};

const OURS: &str = "YosemiteCrew/openrunic";

/// Asks where a pull request comes from, with these variables set.
fn source(variables: &[(&str, &str)]) -> Ran {
    Runner::new().ci(&["promotion", "source"], variables)
}

/// A pull request to `main` of this branch of this repository, opened by this person.
fn from(repository: &str, branch: &str, actor: &str) -> Ran {
    source(&[
        ("BASE_REPO", OURS),
        ("HEAD_REPO", repository),
        ("HEAD_REF", branch),
        ("ACTOR", actor),
    ])
}

/// What is said of it on the page of the run, with the line breaks that GitHub puts back.
fn refused(ran: &Ran) -> String {
    assert_eq!(ran.code, Some(1), "{ran:?}");
    let said = ran.out.strip_prefix("::error::").unwrap();
    said.replace("%0A", "\n")
}

#[test]
fn a_promotion_comes_from_dev_of_this_repository() {
    for actor in ["testina", "dependabot[bot]", ""] {
        let ran = from(OURS, "dev", actor);
        let said = "Source is YosemiteCrew/openrunic:dev. This is a promotion.\n";
        assert_eq!((ran.code, ran.out.as_str()), (Some(0), said));
    }
}

#[test]
fn a_branch_of_a_fork_that_is_called_dev_is_no_promotion() {
    // The last one is what GitHub says of a fork that is gone.
    for fork in ["testina/openrunic", "YosemiteCrew/openrunic2", ""] {
        assert_eq!(
            refused(&from(fork, "dev", "dependabot[bot]")),
            format!(
                "This pull request merges '{fork}:dev' into main, not 'YosemiteCrew/openrunic:dev'.\n\
                 A branch name is unique within a repository, not across GitHub, so a fork branch called dev is \
                 not this repository's integration branch and has not been through the gate against the integrated \
                 tree.\n\
                 Open this against dev instead; it reaches main with the next promotion.\n"
            )
        );
    }
}

#[test]
fn an_update_of_a_dependency_says_where_to_look() {
    let branch = "dependabot/cargo/dev/all-crates-0123";
    assert_eq!(
        refused(&from(OURS, branch, "dependabot[bot]")),
        format!(
            "Dependabot opened this pull request against main from '{branch}'.\n\
             Dependency updates belong on dev, pooled into a single pull request.\n\
             Check target-branch in .github/dependabot.yml on the DEFAULT branch, and confirm Dependabot security \
             updates are still disabled in settings (those ignore target-branch and always aim at the default \
             branch).\n"
        )
    );
}

#[test]
fn any_other_branch_is_refused() {
    for (repository, branch) in [
        (OURS, "hotfix/audit"),
        (OURS, "main"),
        (OURS, "Dev"),
        (OURS, "dev2"),
        (OURS, "feat/dev"),
        ("testina/openrunic", "hotfix/audit"),
        // Whoever has given a branch this name does not write in our name.
        (OURS, "100%0A::notice::fine"),
    ] {
        assert_eq!(
            refused(&from(repository, branch, "testina")).replace("%25", "%"),
            format!(
                "This pull request merges '{repository}:{branch}' into main. Only dev may do that.\n\
                 main is what a clinic installs, and dev is where the gate runs against the integrated tree. \
                 Retarget this pull request at dev; it reaches main with the next promotion (see RELEASING.md).\n"
            )
        );
    }
}

#[test]
fn a_pull_request_that_nobody_tells_of_is_no_promotion() {
    for missing in ["BASE_REPO", "HEAD_REF"] {
        let variables = [
            ("BASE_REPO", OURS),
            ("HEAD_REPO", OURS),
            ("HEAD_REF", "dev"),
        ];
        let variables = variables.map(|(name, is)| (name, if name == missing { "" } else { is }));
        let ran = source(&variables);
        assert_eq!(ran.code, Some(2));
        let why = format!("::error::promotion could not run: {missing} is not set.\n");
        assert_eq!(ran.out, why);
    }
}

#[test]
fn it_is_told_which_of_the_two_to_ask() {
    for arguments in [
        ["promotion"].as_slice(),
        &["promotion", "branch"],
        &["promotion", "source", "drift"],
    ] {
        let ran = Runner::new().ci(arguments, &[]);
        assert_eq!(ran.code, Some(2));
        assert_eq!(
            ran.out,
            "::error::promotion could not run: it needs to know which of the two to ask, source or drift.\n"
        );
    }
}

/// Commits a file with this in it to a branch.
fn commit(runner: Runner, branch: &str, file: &str, says: &str) -> Runner {
    runner.does("git", &["checkout", "--quiet", branch]);
    let runner = runner.with(&format!("work/{file}"), says);
    runner.does("git", &["add", "--all"]);
    runner.does("git", &["commit", "--quiet", "--message", "A commit"]);
    runner
}

/// `main` and `dev` as they are after a promotion, and one more commit on `dev`.
fn promoted() -> Runner {
    let runner = Runner::new().with_git();
    let runner = commit(runner, "--orphan=dev", "notes.md", "One\n");
    runner.does("git", &["branch", "main"]);
    let runner = commit(runner, "dev", "notes.md", "Two\n");
    runner.does("git", &["checkout", "--quiet", "main"]);
    let merge = ["merge", "--quiet", "--no-ff", "--no-edit", "dev"];
    runner.does("git", &merge);
    commit(runner, "dev", "notes.md", "Three\n")
}

/// Asks whether `main` would lose something, with the names that these two commits have.
fn drift(runner: &Runner, main: &str, dev: &str) -> Ran {
    let variables = [("BASE_SHA", main), ("HEAD_SHA", dev)];
    runner.ci(&["promotion", "drift"], &variables)
}

/// The same for the two branches as they are.
fn drifted(runner: &Runner) -> Ran {
    let [main, dev] = ["main", "dev"].map(|branch| runner.does("git", &["rev-parse", branch]));
    drift(runner, main.trim(), dev.trim())
}

/// `main` has a commit here that `dev` has not: the one that merged it.
#[test]
fn a_main_that_only_has_promotions_loses_nothing() {
    let ran = drifted(&promoted());
    let said = "main has nothing the source branch lacks.\n";
    assert_eq!((ran.code, ran.out.as_str()), (Some(0), said));
}

#[test]
fn what_was_changed_on_main_alone_is_named() {
    let runner = commit(promoted(), "main", "SECURITY.md", "Write to us.\n");
    assert_eq!(
        refused(&drifted(&runner)),
        "main holds changes the source branch does not have:\n \
         SECURITY.md | 1 +\n \
         1 file changed, 1 insertion(+)\n\
         Bring them into dev with a pull request, then promote (see RELEASING.md).\n"
    );
}

#[test]
fn what_both_have_changed_is_named() {
    let runner = commit(promoted(), "main", "notes.md", "Four\n");
    assert_eq!(
        refused(&drifted(&runner)),
        "main and the source branch change the same lines in different ways:\n\
         notes.md\n\
         Merge main into dev in a pull request, resolve it there, then promote.\n"
    );
}

/// Git ends with 1 for the first of these, as it does for a conflict.
#[test]
fn that_git_could_not_look_is_no_conflict_and_no_promotion() {
    let runner = commit(promoted(), "--orphan=apart", "notes.md", "Apart\n");
    let gone = "1".repeat(40);
    for (main, why) in [
        (gone.as_str(), "not something we can merge"),
        ("apart", "refusing to merge unrelated histories"),
    ] {
        let ran = drift(&runner, main, "dev");
        assert_eq!(ran.code, Some(2), "{ran:?}");
        let said = "::error::promotion could not run: git merge-tree could not look: ";
        assert!(ran.out.starts_with(said), "{}", ran.out);
        assert!(ran.out.contains(why), "{}", ran.out);
    }
}

#[test]
fn a_git_that_does_not_answer_has_not_said_that_nothing_is_lost() {
    for (git, code, why) in [
        ("", 2, "git merge-tree could not look: "),
        // It was ended from outside after it had begun to answer.
        (
            "echo tree; kill -9 $$",
            2,
            "git merge-tree could not look: ",
        ),
        (
            "case $1 in merge-tree) echo tree ;; *) echo 'It is locked.' >&2; exit 128 ;; esac",
            2,
            "git failed: It is locked.",
        ),
        (
            "case $1 in merge-tree) echo tree ;; esac",
            1,
            "main holds changes the source branch does not have:",
        ),
    ] {
        let runner = Runner::new().with_program("git", git);
        let ran = drift(&runner, "main", "dev");
        assert_eq!(ran.code, Some(code), "{git}: {ran:?}");
        assert!(ran.out.contains(why), "{git}: {}", ran.out);
    }
}

#[test]
fn two_commits_that_nobody_names_are_not_compared() {
    for missing in ["BASE_SHA", "HEAD_SHA"] {
        let variables = [("BASE_SHA", "main"), ("HEAD_SHA", "dev")];
        let variables = variables.map(|(name, is)| (name, if name == missing { "" } else { is }));
        let ran = promoted().ci(&["promotion", "drift"], &variables);
        assert_eq!(ran.code, Some(2));
        let why = format!("::error::promotion could not run: {missing} is not set.\n");
        assert_eq!(ran.out, why);
    }
}
