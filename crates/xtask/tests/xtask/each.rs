//! Handing every tracked file that fits to a program, and never none.

use crate::stand_in::{path_with, stand_in};
use crate::support::{Ran, Repository, xtask};
use openrunic_ci::program::feed;
use openrunic_xtask::repo::root;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Starts the task in this folder, with a program `look` that says where it is and what it was given.
fn each(folder: &Path, arguments: &[&str]) -> Ran {
    let look = stand_in("look", r#"pwd; printf '<%s>' "$@"; echo"#);
    let arguments = [&["each"], arguments].concat();
    xtask(folder, &arguments, &[("PATH", &path_with(&look))])
}

/// What comes of handing these over.
fn handed_over(made: &Repository, number: usize, words: &str) -> Ran {
    Ran {
        code: Some(0),
        out: format!(
            "each: look looks at {number} file(s).\n{}\n{words}\n",
            made.path().display()
        ),
        err: String::new(),
    }
}

fn could_not_run(why: &str) -> Ran {
    Ran {
        code: Some(2),
        out: String::new(),
        err: format!("each could not run: {why}\n"),
    }
}

#[test]
fn a_program_is_given_every_tracked_file_that_fits_in_one_go() {
    let made = Repository::new()
        .with("a.sh", "")
        .with("b c/d e.sh", "")
        .with("hooks/pre-commit", "")
        .with("ünder.sh", "")
        .with("read me.md", "");
    fs::write(made.path().join("untracked.sh"), "").unwrap();
    let expected = "<--strict><a b><a.sh><b c/d e.sh><hooks/pre-commit><ünder.sh>";
    // It makes no difference in which folder somebody is.
    for folder in [made.path(), &made.path().join("b c")] {
        let ran = each(folder, &["*.sh", "hooks", "--", "look", "--strict", "a b"]);
        assert_eq!(ran, handed_over(&made, 4, expected));
    }
}

/// It would be told as clean, because nobody looked.
#[test]
fn a_program_that_would_have_nothing_to_look_at_is_not_started() {
    let made = Repository::new().with("a.sh", "");
    fs::write(made.path().join("untracked.sh"), "").unwrap();
    for (patterns, named) in [
        (&["*.zsh"][..], "*.zsh"),
        (&["*.zsh", "hooks"], "*.zsh hooks"),
        (&["*.sh", ":!a*"], "*.sh :!a*"),
        // Git would list everything that it does not track.
        (&["--others"], "--others"),
    ] {
        assert_eq!(
            each(made.path(), &[patterns, &["--", "look"]].concat()),
            could_not_run(&format!(
                "no tracked file fits {named}, so look would have nothing to look at."
            ))
        );
    }
    // One of them is enough. A folder can lose its last script, and the others are still looked at.
    let ran = each(made.path(), &["*.zsh", "*.sh", "--", "look"]);
    assert_eq!(ran, handed_over(&made, 1, "<a.sh>"));
}

#[test]
fn a_name_that_begins_like_an_option_is_not_taken_for_one() {
    let made = Repository::new()
        .with("--exclude=all.sh", "")
        .with("a/-x.sh", "");
    let ran = each(made.path(), &["*.sh", "--", "look"]);
    let expected = "<./--exclude=all.sh><a/-x.sh>";
    assert_eq!(ran, handed_over(&made, 2, expected));
}

#[test]
fn what_the_program_finds_is_told_from_a_program_that_is_not_there() {
    let made = Repository::new().with("a.sh", "");
    let look = stand_in("look", "echo 'a.sh is wrong'; echo 'It is' >&2; exit 3");
    let path = path_with(&look);
    let ran = xtask(
        made.path(),
        &["each", "*.sh", "--", "look"],
        &[("PATH", &path)],
    );
    assert_eq!(
        ran,
        Ran {
            code: Some(1),
            out: "each: look looks at 1 file(s).\na.sh is wrong\n".to_owned(),
            err: "It is\nlook did not succeed: exit status: 3.\n".to_owned(),
        }
    );

    let ran = each(made.path(), &["*.sh", "--", "a-program-that-nobody-has"]);
    assert_eq!(ran.code, Some(2));
    let why = "each could not run: a-program-that-nobody-has did not start: ";
    assert!(ran.err.starts_with(why), "{ran:?}");
}

/// Git says so with a list that is empty and an exit code.
#[test]
fn a_pathspec_that_git_does_not_know_is_refused() {
    let made = Repository::new().with("a.sh", "");
    let ran = each(made.path(), &["*.sh", ":(made-up)*.sh", "--", "look"]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
    let why = "each could not run: git ls-files -z -- *.sh :(made-up)*.sh: ";
    assert!(ran.err.starts_with(why), "{ran:?}");
}

#[test]
fn without_a_pathspec_or_a_program_it_says_how_it_is_called() {
    let made = Repository::new().with("a.sh", "");
    for arguments in [&[][..], &["*.sh"], &["*.sh", "--"], &["--", "look"]] {
        assert_eq!(
            each(made.path(), arguments),
            could_not_run("usage: cargo xtask each <pathspec>... -- <program> [arguments]"),
            "{arguments:?}"
        );
    }
}

/// A file with another name than its own would not be found, and neither would what is in it.
#[test]
fn a_name_that_cannot_be_handed_over_as_it_is_is_refused() {
    let made = Repository::new().with("a.sh", "x");
    let mut hash = Command::new("git");
    hash.current_dir(made.path()).args(["hash-object", "a.sh"]);
    let entry = [
        b"100644 ",
        feed(&mut hash, &[]).unwrap().trim_ascii(),
        b"\t\xff.sh\0",
    ]
    .concat();
    let mut stage = Command::new("git");
    stage
        .current_dir(made.path())
        .args(["update-index", "-z", "--index-info"]);
    feed(&mut stage, &entry).unwrap();
    assert_eq!(
        each(made.path(), &["*.sh", "--", "look"]),
        could_not_run("git printed a name that is not UTF-8")
    );
}

/// The words of the step that has this program look at files.
fn step(program: &str) -> Vec<String> {
    let workflow = root().unwrap().join(".github/workflows/ci.yaml");
    let workflow = fs::read_to_string(workflow).unwrap();
    let ending = format!(" -- {program}");
    let mut steps = workflow.lines().filter(|line| line.ends_with(&ending));
    let step = steps
        .next()
        .unwrap()
        .trim()
        .strip_prefix("run: xtask ")
        .unwrap();
    let words = step
        .split(' ')
        .map(|word| word.trim_matches('\'').to_owned());
    words.collect()
}

#[test]
fn the_steps_of_this_repository_find_every_script_and_every_dockerfile() {
    let made = Repository::new()
        .with("Dockerfile", "")
        .with("Dockerfile.dockerignore", "")
        .with("crates/a b/Dockerfile", "")
        .with("crates/a b/Dockerfile.old", "")
        .with("crates/a b/Dockerfile.old.dockerignore", "")
        .with("crates/xtask/hooks/pre-push", "")
        .with("docs/Dockerfiles.md", "")
        .with("ops/a b.sh", "")
        .with("web.Dockerfile", "");
    for (program, files) in [
        ("shellcheck", "<crates/xtask/hooks/pre-push><ops/a b.sh>"),
        (
            "hadolint",
            "<Dockerfile><crates/a b/Dockerfile><crates/a b/Dockerfile.old><web.Dockerfile>",
        ),
    ] {
        let words = step(program);
        let words: Vec<_> = words.iter().map(String::as_str).collect();
        let stand_in = stand_in(program, r#"printf '<%s>' "$@""#);
        let ran = xtask(made.path(), &words, &[("PATH", &path_with(&stand_in))]);
        assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""));
        assert_eq!(ran.out.lines().last(), Some(files));
    }
}
