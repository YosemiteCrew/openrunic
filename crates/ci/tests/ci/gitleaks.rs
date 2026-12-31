//! Looking through commits, with a history of the test's own and a `gitleaks` that writes down what it is asked.

use crate::support::Runner;

const GITLEAKS: &str = r#"echo "$*" >> "$here/asked""#;

/// Three commits, the oldest first.
fn history() -> (Runner, Vec<String>) {
    let runner = Runner::new().with_git().with_program("gitleaks", GITLEAKS);
    for number in ["One", "Two", "Three"] {
        let commit = ["commit", "--quiet", "--allow-empty", "--message", number];
        runner.does("git", &commit);
    }
    let commits = runner.does("git", &["rev-list", "--reverse", "HEAD"]);
    let commits = commits.lines().map(str::to_owned).collect();
    (runner, commits)
}

/// What Gitleaks is asked when it is these commits.
fn asked(range: &str) -> String {
    format!("git --redact --verbose --ignore-gitleaks-allow --exit-code 1 --log-opts={range}\n")
}

#[test]
fn it_is_the_commits_after_the_one_to_start_from() {
    let (runner, commits) = history();
    let [first, _, last] = commits.as_slice() else {
        panic!("{commits:?}");
    };
    // What is passed on is the name of a commit, however it was named here.
    for (from, to) in [(first.as_str(), last.as_str()), ("HEAD~2", "dev")] {
        let ran = runner.ci(&["gitleaks", from, to], &[]);
        assert_eq!(ran.code, Some(0), "{ran:?}");
        let range = format!("{first}..{last}");
        assert_eq!(ran.out, format!("Looking through 2 commits: {range}\n"));
        assert!(runner.read("asked").ends_with(&asked(&range)));
    }
    assert_eq!(runner.read("asked").lines().count(), 2);
}

#[test]
fn where_there_is_nothing_to_start_from_it_is_the_whole_history() {
    let (runner, commits) = history();
    let before_last = &commits[1];
    let tree = runner.does("git", &["rev-parse", "HEAD^{tree}"]);
    for from in ["", &"0".repeat(40), &"1".repeat(40), tree.trim(), "--all"] {
        let ran = runner.ci(&["gitleaks", from, before_last], &[]);
        assert_eq!(ran.code, Some(0), "{from}: {ran:?}");
        let said = format!("Looking through 2 commits: {before_last}\n");
        assert_eq!(ran.out, said, "{from}");
        assert!(runner.read("asked").ends_with(&asked(before_last)));
    }
}

#[test]
fn it_is_not_clean_when_there_is_no_such_commit() {
    let (runner, commits) = history();
    // Each of the first three would mean something to Git.
    for to in ["", "--path-format=a", "HEAD --all", &"1".repeat(40)] {
        let ran = runner.ci(&["gitleaks", &commits[0], to], &[]);
        assert_eq!(ran.code, Some(2));
        let why = format!("::error::gitleaks could not run: Git has no commit \"{to}\".\n");
        assert_eq!(ran.out, why);
    }
    for arguments in [
        ["gitleaks", "", "HEAD", "HEAD"].as_slice(),
        &["gitleaks", "HEAD"],
    ] {
        let ran = runner.ci(arguments, &[]);
        assert_eq!(ran.code, Some(2));
        assert!(ran.out.contains("it needs the commit to start from"));
    }
    assert_eq!(runner.read("asked"), "");
}

#[test]
fn it_is_not_clean_when_git_cannot_read_the_history() {
    let (runner, commits) = history();
    let (folder, file) = commits[1].split_at(2);
    let object = format!("work/.git/objects/{folder}/{file}");
    std::fs::remove_file(runner.path().join(object)).unwrap();
    let ran = runner.ci(&["gitleaks", "", &commits[2]], &[]);
    assert_eq!(ran.code, Some(2), "{ran:?}");
    let why = "::error::gitleaks could not run: git failed: ";
    assert!(ran.out.starts_with(why), "{}", ran.out);
    assert_eq!(runner.read("asked"), "");
}

#[test]
fn it_is_not_clean_when_git_does_not_answer() {
    for (git, why) in [
        ("", "Git has no commit \"HEAD\"."),
        (
            "echo 'fatal: not a git repository' >&2; exit 128",
            "Git has no commit \"HEAD\". fatal: not a git repository",
        ),
        (
            "case $1 in rev-parse) echo made-up ;; esac",
            "Git did not say how many commits made-up..made-up has.",
        ),
    ] {
        let runner = Runner::new()
            .with_program("git", git)
            .with_program("gitleaks", GITLEAKS);
        let ran = runner.ci(&["gitleaks", "", "HEAD"], &[]);
        assert_eq!(ran.code, Some(2));
        assert_eq!(ran.out, format!("::error::gitleaks could not run: {why}\n"));
        assert_eq!(runner.read("asked"), "");
    }
}

#[test]
fn what_gitleaks_ends_with_counts() {
    let (runner, _) = history();
    let runner = runner.with_program("gitleaks", "echo 'Finding: REDACTED'; exit 1");
    let ran = runner.ci(&["gitleaks", "", "HEAD"], &[]);
    assert_eq!(ran.code, Some(1));
    let said = "Finding: REDACTED\n::error::gitleaks did not succeed: exit status: 1.\n";
    assert!(ran.out.ends_with(said), "{}", ran.out);
}

#[test]
fn a_program_that_is_missing_is_not_clean_either() {
    let git = "case $1 in rev-parse) echo made-up ;; *) echo 3 ;; esac";
    for (runner, missing) in [
        (Runner::new(), "git"),
        (Runner::new().with_program("git", git), "gitleaks"),
    ] {
        let programs = runner.path().join("programs");
        let path = [("PATH", programs.to_str().unwrap())];
        let ran = runner.ci(&["gitleaks", "", "HEAD"], &path);
        assert_eq!(ran.code, Some(2), "{ran:?}");
        let why = format!("::error::gitleaks could not run: {missing} did not start: ");
        assert!(ran.out.contains(&why), "{}", ran.out);
    }
}
