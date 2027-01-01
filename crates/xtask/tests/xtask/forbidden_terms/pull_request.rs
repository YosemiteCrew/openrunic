//! What a pull request changes and says, as it is fetched and written down.

use super::{NAMES_B64, could_not_run};
use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::repo::git;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// What GitHub says about a pull request, as far as anybody asks here.
fn event() -> Value {
    json!({"pull_request": {
        "number": 7,
        "title": "feat(web): a chart",
        "body": "A chart.\r\n\r\nWith 100% of it.",
        "user": {"login": "testina"},
        "base": {"ref": "dev"},
        "head": {"ref": "feat/chart", "repo": {"fork": false}},
    }})
}

/// Asks for one thing in this checkout, with GitHub saying this about the event.
fn asks(checkout: &Repository, arguments: &[&str], event: &str) -> Ran {
    let file = checkout.path().join("event.json");
    fs::write(&file, event).unwrap();
    let variables = [("GITHUB_EVENT_PATH", file.to_str().unwrap())];
    let arguments = [&["forbidden-terms"], arguments].concat();
    xtask(checkout.path(), &arguments, &variables)
}

fn is_done() -> Ran {
    Ran {
        code: Some(0),
        out: String::new(),
        err: String::new(),
    }
}

fn does(folder: &Path, arguments: &[&str]) -> String {
    String::from_utf8(git(folder, arguments).unwrap()).unwrap()
}

/// GitHub with a pull request, and a checkout of `dev` that knows nothing of it yet.
fn github_and_checkout() -> (Repository, Repository) {
    let github = Repository::new()
        .with("note.md", "One.\n")
        .with("old.md", "Old.\n")
        .with("gone.md", "Gone.\n")
        .committed();
    let on = |arguments: &[&str]| does(github.path(), arguments);
    on(&["checkout", "--quiet", "-b", "feat/chart"]);
    fs::write(github.path().join("note.md"), "One.\nTwo.\n").unwrap();
    fs::remove_file(github.path().join("old.md")).unwrap();
    on(&[
        "commit",
        "--quiet",
        "--all",
        "--message",
        "feat(web): a chart\n\nWith an axis.",
    ]);
    fs::write(github.path().join("new.md"), "New.\n").unwrap();
    on(&["add", "--all"]);
    on(&["commit", "--quiet", "--message", "docs: the axis"]);
    on(&["update-ref", "refs/pull/7/head", "HEAD"]);
    on(&["tag", "a-tag"]);
    on(&["checkout", "--quiet", "dev"]);

    let checkout = Repository::new();
    let from = github.path().to_str().unwrap();
    does(checkout.path(), &["remote", "add", "origin", from]);
    does(
        checkout.path(),
        &["fetch", "--quiet", "--no-tags", "origin", "dev"],
    );
    does(
        checkout.path(),
        &["checkout", "--quiet", "--detach", "FETCH_HEAD"],
    );

    // Since then somebody else has taken this out of `dev`. The pull request still has it, and does not bring it.
    on(&["rm", "--quiet", "gone.md"]);
    on(&["commit", "--quiet", "--message", "docs: something else"]);
    (github, checkout)
}

#[test]
fn both_commits_are_fetched_and_nothing_is_checked_out() {
    let (github, checkout) = github_and_checkout();
    let before = does(checkout.path(), &["rev-parse", "HEAD"]);
    let is_there = |name: &str| does(checkout.path(), &["rev-parse", name]);
    let of = |name: &str| does(github.path(), &["rev-parse", name]);
    for _ in 0..2 {
        assert_eq!(asks(&checkout, &["fetch"], &event().to_string()), is_done());
        assert_eq!(is_there("refs/remotes/origin/gate-base"), of("dev"));
        assert_eq!(
            is_there("refs/remotes/origin/gate-head"),
            of("refs/pull/7/head")
        );
        assert_eq!(is_there("HEAD"), before);
        assert_eq!(does(checkout.path(), &["tag"]), "");
        // Whoever pushes may put other commits in the place of the ones that were there.
        does(
            github.path(),
            &["update-ref", "refs/pull/7/head", "feat/chart~1"],
        );
    }
}

#[test]
fn what_cannot_be_fetched_is_a_failure() {
    let (github, checkout) = github_and_checkout();
    does(github.path(), &["update-ref", "-d", "refs/pull/7/head"]);
    let ran = asks(&checkout, &["fetch"], &event().to_string());
    assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
    assert!(
        ran.err
            .contains("couldn't find remote ref refs/pull/7/head"),
        "{}",
        ran.err
    );
}

/// What the workflow of the pull request asks for is a folder with all of it.
#[test]
fn everything_is_written_down_from_where_the_two_parted() {
    let (_github, checkout) = github_and_checkout();
    // Settings that have a program show what has changed in its own way. Nobody asks for that here.
    let loud = checkout.path().join("loud");
    let sets = |name: &str| {
        let program = format!("touch '{}'; echo loud; true", loud.display());
        does(checkout.path(), &["config", name, &program]);
    };
    sets("diff.external");
    sets("diff.loud.textconv");
    fs::write(
        checkout.path().join(".git/info/attributes"),
        "*.md diff=loud\n",
    )
    .unwrap();

    assert_eq!(asks(&checkout, &["fetch"], &event().to_string()), is_done());
    let collect = ["collect", "--dir", "surfaces"];
    assert_eq!(asks(&checkout, &collect, &event().to_string()), is_done());
    assert!(!loud.exists());

    let surfaces = checkout.path().join("surfaces");
    let says = |surface: &str| fs::read_to_string(surfaces.join(surface)).unwrap();
    let mut there: Vec<_> = fs::read_dir(&surfaces)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    there.sort();
    assert_eq!(
        there,
        ["body", "branch", "diff", "messages", "names", "title"]
    );
    // Neither what it has taken out nor what only `dev` is rid of.
    assert_eq!(says("names"), "new.md\nnote.md\n");
    let added = says("diff");
    let added: Vec<_> = added
        .lines()
        .filter(|line| line.starts_with(['+', '-', '@']))
        .collect();
    assert_eq!(
        added,
        [
            "--- /dev/null",
            "+++ b/new.md",
            "@@ -0,0 +1 @@",
            "+New.",
            "--- a/note.md",
            "+++ b/note.md",
            "@@ -1,0 +2 @@ One.",
            "+Two."
        ]
    );
    assert_eq!(
        says("messages"),
        "docs: the axis\n\nfeat(web): a chart\n\nWith an axis.\n\n"
    );
    assert_eq!(says("branch"), "feat/chart\n");
    assert_eq!(says("title"), "feat(web): a chart\n");
    assert_eq!(says("body"), "A chart.\r\n\r\nWith 100% of it.\n");
}

/// Git takes a file with a zero in it for something else than a text, and would only say that it differs. One that was
/// saved as UTF-16 has one behind every letter.
#[test]
fn a_text_is_read_however_it_was_saved() {
    let (github, checkout) = github_and_checkout();
    let on = |arguments: &[&str]| does(github.path(), arguments);
    on(&["checkout", "--quiet", "feat/chart"]);
    let write = |name: &str, contents: &[u8]| fs::write(github.path().join(name), contents);
    write("zero.md", b"Like Acme Health.\n\0\n").unwrap();
    let wide = "\u{feff}Notes.\nLike Acme Health.\n".encode_utf16();
    let wide: Vec<u8> = wide.flat_map(u16::to_le_bytes).collect();
    write("wide.md", &wide).unwrap();
    on(&["add", "--all"]);
    on(&["commit", "--quiet", "--message", "docs: notes"]);
    on(&["update-ref", "refs/pull/7/head", "HEAD"]);

    assert_eq!(asks(&checkout, &["fetch"], &event().to_string()), is_done());
    let collect = ["collect", "--dir", "surfaces"];
    assert_eq!(asks(&checkout, &collect, &event().to_string()), is_done());
    let ran = xtask(
        checkout.path(),
        &["forbidden-terms", "scan", "--dir", "surfaces"],
        &[("FORBIDDEN_TERMS_PATTERN_B64", NAMES_B64)],
    );
    assert_eq!(ran.code, Some(1), "{}", ran.err);
    let named: Vec<_> = ran
        .err
        .lines()
        .filter(|line| line.starts_with("  ["))
        .collect();
    assert_eq!(named, ["  [diff] wide.md:2", "  [diff] zero.md:1"]);
}

/// A title that nobody has read looks like one with nothing wrong in it.
#[test]
fn what_github_does_not_say_is_not_an_empty_text() {
    let (_github, checkout) = github_and_checkout();
    assert_eq!(asks(&checkout, &["fetch"], &event().to_string()), is_done());
    let without = |place: &str| {
        let mut event = event();
        let (within, name) = place.rsplit_once('/').unwrap();
        event
            .pointer_mut(within)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(name);
        event.to_string()
    };
    let collect = ["collect", "--dir", "surfaces"];
    for (asked, place) in [
        (["fetch"].as_slice(), "number"),
        (&["fetch"], "base/ref"),
        (&collect, "head/ref"),
        (&collect, "title"),
        (&collect, "body"),
    ] {
        let why = format!("GitHub does not say what the {place} of the pull request is.");
        let event = without(&format!("/pull_request/{place}"));
        assert_eq!(asks(&checkout, asked, &event), could_not_run(&why));
    }
    let mut unnamed = event();
    unnamed["pull_request"]["title"] = Value::Null;
    let why = "GitHub does not say what the title of the pull request is.";
    assert_eq!(
        asks(&checkout, &collect, &unnamed.to_string()),
        could_not_run(why)
    );
    // Nothing is left that somebody would take for a pull request.
    assert!(!checkout.path().join("surfaces").exists());

    // Only the description may be left out, and GitHub says so.
    let mut undescribed = event();
    undescribed["pull_request"]["body"] = Value::Null;
    assert_eq!(
        asks(&checkout, &collect, &undescribed.to_string()),
        is_done()
    );
    let body = fs::read_to_string(checkout.path().join("surfaces/body"));
    assert_eq!(body.unwrap(), "\n");
}

#[test]
fn what_cannot_be_compared_or_written_down_is_a_failure() {
    let (github, checkout) = github_and_checkout();
    let collects = |folder: &str| {
        let ran = asks(
            &checkout,
            &["collect", "--dir", folder],
            &event().to_string(),
        );
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""), "{}", ran.err);
        ran.err
    };
    let nothing_fetched = collects("surfaces");
    assert!(
        nothing_fetched.contains("could not run: git merge-base "),
        "{nothing_fetched}"
    );

    // A commit that has nothing to do with any other.
    let tree = does(github.path(), &["write-tree"]);
    let alone = does(github.path(), &["commit-tree", tree.trim(), "-m", "alone"]);
    does(
        github.path(),
        &["update-ref", "refs/pull/7/head", alone.trim()],
    );
    assert_eq!(asks(&checkout, &["fetch"], &event().to_string()), is_done());
    let nothing_shared = collects("surfaces");
    assert!(
        nothing_shared.contains("could not run: git merge-base "),
        "{nothing_shared}"
    );
    assert!(!checkout.path().join("surfaces").exists());

    does(
        github.path(),
        &["update-ref", "refs/pull/7/head", "feat/chart"],
    );
    assert_eq!(asks(&checkout, &["fetch"], &event().to_string()), is_done());
    // What is in a folder already is from somebody else.
    fs::create_dir(checkout.path().join("surfaces")).unwrap();
    for folder in ["surfaces", "nowhere/surfaces"] {
        let why = collects(folder);
        let expected = format!("forbidden-terms could not run: {folder} cannot be made: ");
        assert!(why.starts_with(&expected), "{why}");
    }
}

#[test]
fn an_event_that_cannot_be_read_is_a_failure() {
    let checkout = Repository::new();
    let asked = ["secrets", "fetch", "collect --dir surfaces"];
    for asked in asked.map(|asked| asked.split(' ').collect::<Vec<_>>()) {
        let ran = asks(&checkout, &asked, "{\"pull_request\": {");
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
        assert!(
            ran.err.contains("event.json: EOF while parsing"),
            "{}",
            ran.err
        );

        let arguments = [&["forbidden-terms"], asked.as_slice()].concat();
        for (path, why) in [
            ("", "GITHUB_EVENT_PATH is not set."),
            ("nowhere.json", "nowhere.json: No such file"),
        ] {
            let ran = xtask(checkout.path(), &arguments, &[("GITHUB_EVENT_PATH", path)]);
            assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
            let expected = format!("forbidden-terms could not run: {why}");
            assert!(ran.err.starts_with(&expected), "{}", ran.err);
        }
    }
}

/// A fork that was deleted is one as well, and GitHub says nothing about it any more.
#[test]
fn who_can_do_something_about_a_missing_secret_is_told_by_the_event() {
    let checkout = Repository::new();
    let mut from_nowhere = event();
    from_nowhere["pull_request"]["head"]["repo"] = Value::Null;
    let mut from_a_fork = event();
    from_a_fork["pull_request"]["head"]["repo"]["fork"] = json!(true);
    from_a_fork["pull_request"]["user"]["login"] = json!("dependabot[bot]");
    let mut from_dependabot = event();
    from_dependabot["pull_request"]["user"]["login"] = json!("dependabot[bot]");
    for (event, who) in [
        (from_nowhere, "This pull request comes from a fork, "),
        (from_a_fork, "This pull request comes from a fork, "),
        (
            from_dependabot,
            "GitHub keeps the secrets for Dependabot apart from the others. ",
        ),
        (
            event(),
            "FORBIDDEN_TERMS_PATTERN_B64 or FORBIDDEN_TERMS_CORPUS_B64 is not set in this repository. ",
        ),
        (
            json!({"ref": "refs/heads/dev"}),
            "FORBIDDEN_TERMS_PATTERN_B64 or FORBIDDEN_TERMS_CORPUS_B64 is not set in this repository. ",
        ),
    ] {
        let ran = asks(&checkout, &["secrets"], &event.to_string());
        assert_eq!(
            ran.err,
            could_not_run("nobody has looked for the names.").err
        );
        assert_eq!(ran.code, Some(2));
        assert!(
            ran.out.starts_with(&format!("::error::{who}")),
            "{}",
            ran.out
        );
    }
    // With both of them there is nothing to say, and nobody asks what the event was. One alone is of no use.
    let with = |pattern: &str, known: &str| {
        let variables = [
            ("FORBIDDEN_TERMS_PATTERN_B64", pattern),
            ("FORBIDDEN_TERMS_CORPUS_B64", known),
            ("GITHUB_EVENT_PATH", ""),
        ];
        xtask(checkout.path(), &["forbidden-terms", "secrets"], &variables)
    };
    assert_eq!(with(NAMES_B64, NAMES_B64), is_done());
    for (pattern, known) in [(NAMES_B64, ""), ("", NAMES_B64)] {
        let why = "GITHUB_EVENT_PATH is not set.";
        assert_eq!(with(pattern, known), could_not_run(why));
    }
}
