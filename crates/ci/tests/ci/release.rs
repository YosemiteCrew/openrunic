//! The steps of a release, each by itself, and what goes wrong in them. `releases.rs` plays them one after the other.

use crate::support::{Ran, Runner};
use std::fs;

const COMMIT: &str = "8e43b693e0b5d3a1f0c2b4d6e8fa0c1b2d3e4f50";

/// Takes a step as the workflow does.
fn step(runner: &Runner, arguments: &[&str]) -> Ran {
    let variables = [
        ("GITHUB_REF", "refs/heads/main"),
        ("GITHUB_REPOSITORY", "YosemiteCrew/openrunic"),
        ("GITHUB_SHA", COMMIT),
    ];
    runner.ci(&[&["release"], arguments].concat(), &variables)
}

/// The same with nothing on the path but the programs that stand in for others.
fn step_alone(runner: &Runner, arguments: &[&str]) -> Ran {
    let programs = runner.path().join("programs").display().to_string();
    let variables = [
        ("GITHUB_REPOSITORY", "YosemiteCrew/openrunic"),
        ("GITHUB_SHA", COMMIT),
        ("PATH", &programs),
    ];
    runner.ci(&[&["release"], arguments].concat(), &variables)
}

#[test]
fn a_version_is_three_numbers_whatever_is_done_for_it() {
    let runner = Runner::new();
    assert_eq!(step(&runner, &["version", "0.6.0"]).code, Some(0));
    assert_eq!(step(&runner, &["version", "10.20.30"]).code, Some(0));
    for version in [
        "",
        "0.6",
        "0.6.0.1",
        "v0.6.0",
        "0.6.0-rc.1",
        "0.6.x",
        "0..0",
        "0.6.0 ",
        "0.6.0\n",
        "../../0",
        "\u{0660}.\u{0666}.\u{0660}",
    ] {
        for name in ["version", "crates", "notes", "tags", "publish", "start"] {
            // Nothing is asked for it, because there is nobody to ask.
            let ran = step_alone(&runner, &[name, version]);
            assert_eq!(ran.code, Some(1), "{name} {version:?}");
            let version = version.replace('\n', "%0A");
            let why = format!("::error::'{version}' is not a version like 0.6.0.\n");
            assert_eq!(ran.out, why, "{name}");
        }
    }
}

#[test]
fn a_release_is_made_from_main() {
    let runner = Runner::new();
    let started_from =
        |variables: &[(&str, &str)]| runner.ci(&["release", "version", "0.6.0"], variables);
    for reference in ["refs/heads/dev", "refs/heads/maintenance", "refs/tags/main"] {
        let ran = started_from(&[("GITHUB_REF", reference)]);
        assert_eq!(ran.code, Some(1));
        let why = format!(
            "::error::This run was started from {reference}. A release is only made from main.\n"
        );
        assert_eq!(ran.out, why);
    }
    assert_eq!(started_from(&[]).code, Some(2));
}

#[test]
fn a_step_that_nobody_knows_is_not_taken() {
    let runner = Runner::new();
    for arguments in [
        [].as_slice(),
        &["tags"],
        &["passed", "0.6.0"],
        &["undo", "0.6.0"],
        &["tags", "0.6.0", "0.7.0"],
    ] {
        let ran = step(&runner, arguments);
        assert_eq!(ran.code, Some(2), "{arguments:?}");
        assert!(
            ran.out
                .contains("release could not run: it needs `passed`, or one of")
        );
    }
}

#[test]
fn a_step_that_cannot_ask_has_found_nothing_in_order() {
    let nobody = Runner::new();
    for (arguments, program) in [
        (["crates", "0.6.0"].as_slice(), "cargo"),
        (&["passed"], "gh"),
        (&["tags", "0.6.0"], "gh"),
        (&["publish", "0.6.0"], "gh"),
        (&["start", "0.6.0"], "gh"),
    ] {
        let ran = step_alone(&nobody, arguments);
        assert_eq!(ran.code, Some(2), "{arguments:?}");
        let why = format!("::error::release could not run: {program} did not start: ");
        assert!(ran.out.starts_with(&why), "{arguments:?}: {}", ran.out);
    }
    for (arguments, given) in [
        (["passed"].as_slice(), "GITHUB_SHA"),
        (&["passed"], "GITHUB_REPOSITORY"),
        (&["tags", "0.6.0"], "GITHUB_SHA"),
        (&["tags", "0.6.0"], "GITHUB_REPOSITORY"),
    ] {
        let ran = nobody.ci(&[&["release"], arguments].concat(), &[(given, "made-up")]);
        assert_eq!(ran.code, Some(2), "{arguments:?}");
        assert!(ran.out.contains(" is not set."), "{}", ran.out);
    }
    let ran = nobody.ci(&["release", "publish", "0.6.0"], &[]);
    assert_eq!(ran.code, Some(2));
    assert!(
        ran.out.contains("GITHUB_REPOSITORY is not set."),
        "{}",
        ran.out
    );
}

/// cargo, when it says this of the crates.
fn cargo(says: &str) -> Runner {
    let answers = r#"test "$*" = "metadata --no-deps --format-version 1"
cat "$here/crates""#;
    Runner::new()
        .with_program("cargo", answers)
        .with("crates", says)
}

#[test]
fn every_crate_has_the_version_that_is_released() {
    let of = |api: &str, web: &str| {
        cargo(&format!(
            r#"{{"packages":[{{"name":"openrunic-api","version":"{api}"}},{{"name":"openrunic-web","version":"{web}"}}]}}"#
        ))
    };
    let ran = step(&of("0.6.0", "0.6.0"), &["crates", "0.6.0"]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(0), ""));

    let begins = "::error::Not everything is 0.6.0. Change it on dev and promote that first.";
    for (api, web, wrong) in [
        ("0.5.0", "0.6.0", "%0Aopenrunic-api is 0.5.0"),
        ("0.6.0", "10.6.0", "%0Aopenrunic-web is 10.6.0"),
        (
            "0.6.0-rc.1",
            "0.6.01",
            "%0Aopenrunic-api is 0.6.0-rc.1%0Aopenrunic-web is 0.6.01",
        ),
    ] {
        let ran = step(&of(api, web), &["crates", "0.6.0"]);
        assert_eq!(ran.code, Some(1));
        assert_eq!(ran.out, format!("{begins}{wrong}\n"));
    }
}

#[test]
fn crates_that_nobody_has_named_do_not_have_the_version() {
    for (says, why) in [
        (r#"{"packages":[]}"#, "cargo names no crate"),
        ("", "cargo names no crate"),
        ("{}", "jq: error"),
        ("error: no such command", "jq: "),
    ] {
        let ran = step(&cargo(says), &["crates", "0.6.0"]);
        assert_eq!(ran.code, Some(2), "{says}: {}", ran.out);
        assert!(ran.out.contains(why), "{says}: {}", ran.out);
    }

    let is_broken = "echo 'error: failed to parse manifest' >&2\nexit 101";
    let ran = step(
        &Runner::new().with_program("cargo", is_broken),
        &["crates", "0.6.0"],
    );
    assert_eq!(ran.code, Some(2));
    let why = "::error::release could not run: cargo failed: error: failed to parse manifest\n";
    assert_eq!(ran.out, why);

    let answers = r#"echo '{"packages":[]}'"#;
    let ran = step_alone(
        &Runner::new().with_program("cargo", answers),
        &["crates", "0.6.0"],
    );
    assert_eq!(ran.code, Some(2));
    assert!(ran.out.contains("jq did not start"), "{}", ran.out);
}

/// The real cargo, asked about this repository.
#[test]
fn no_crate_of_this_repository_is_passed_over() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let cargo = format!("cd '{root}'\nexec '{}' \"$@\"", env!("CARGO"));
    let runner = Runner::new().with_program("cargo", &cargo);
    let ran = step(&runner, &["crates", env!("CARGO_PKG_VERSION")]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(0), ""));

    let ran = step(&runner, &["crates", "0.0.0"]);
    assert_eq!(ran.code, Some(1));
    let there = fs::read_dir(format!("{root}/crates")).unwrap();
    let crates = there.filter(|entry| entry.as_ref().unwrap().path().join("Cargo.toml").exists());
    assert_eq!(ran.out.matches("%0A").count(), crates.count());
}

#[test]
fn the_notes_say_what_a_release_lacks() {
    let with = |notes: &str| {
        let runner = Runner::new().with("work/docs/releases/0.6.0.md", notes);
        step(&runner, &["notes", "0.6.0"])
    };
    let ran = with("# 0.6.0\n\n## What this release does not do\n\nIt does not bill.\n");
    assert_eq!((ran.code, ran.out.as_str()), (Some(0), ""));
    assert_eq!(with("## What this release does not do").code, Some(0));

    let is_not_there = "::error::docs/releases/0.6.0.md is not there or is empty. Write it on dev and promote that \
                        first.\n";
    for ran in [with(""), step(&Runner::new(), &["notes", "0.6.0"])] {
        assert_eq!((ran.code, ran.out.as_str()), (Some(1), is_not_there));
    }

    let has_no_section = "::error file=docs/releases/0.6.0.md::There is no section '## What this release does not \
                          do'.\n\
                          ::error::docs/releases/0.6.0.md does not say what is missing. Write that on dev and \
                          promote it first.\n";
    for notes in [
        "# 0.6.0\n",
        "### What this release does not do\n",
        "## What this release does not do yet\n",
        "See ## What this release does not do\n",
        "## What this release does not do\r\n",
    ] {
        let ran = with(notes);
        assert_eq!(
            (ran.code, ran.out.as_str()),
            (Some(1), has_no_section),
            "{notes:?}"
        );
    }
}

/// GitHub, asked what became of a commit. The answer to each question is in a file.
const CHECKS: &str = r#"for filter; do :; done
of=repos/YosemiteCrew/openrunic
commit=8e43b693e0b5d3a1f0c2b4d6e8fa0c1b2d3e4f50
case "$*" in
"api --method GET $of/commits/$commit/check-runs -f check_name=CI Required --jq $filter")
  answer=ci ;;
"api --method GET $of/commits/$commit/check-runs -f check_name=Detect secrets (Gitleaks) --jq $filter")
  answer=secrets ;;
"api --method GET $of/actions/workflows/supply-chain.yml/runs -f head_sha=$commit -f event=push -f branch=main --jq $filter")
  answer=packages ;;
*) echo "nothing stands in for gh $*" >&2; exit 1 ;;
esac
jq -r "$filter" "$here/$answer""#;

#[test]
fn a_commit_is_released_when_everything_has_passed_on_it() {
    let passed = r#"[{"conclusion":"success"},{"conclusion":"success"}]"#;
    let all_passed = || {
        Runner::new()
            .with_program("gh", CHECKS)
            .with("ci", format!(r#"{{"check_runs":{passed}}}"#))
            .with("secrets", format!(r#"{{"check_runs":{passed}}}"#))
            .with("packages", format!(r#"{{"workflow_runs":{passed}}}"#))
    };
    let ran = step(&all_passed(), &["passed"]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(0), ""));

    for (answer, runs, name) in [
        ("ci", "check_runs", "CI Required"),
        ("secrets", "check_runs", "Detect secrets (Gitleaks)"),
        ("packages", "workflow_runs", "Supply Chain"),
    ] {
        for (conclusions, instead) in [
            ("[]", "it has not run"),
            (r#"[{"conclusion":null}]"#, "not finished"),
            (r#"[{"conclusion":"skipped"}]"#, "skipped"),
            (
                r#"[{"conclusion":"success"},{"conclusion":"failure"},{"conclusion":"success"}]"#,
                "failure, success",
            ),
        ] {
            let runner = all_passed().with(answer, format!(r#"{{"{runs}":{conclusions}}}"#));
            let ran = step(&runner, &["passed"]);
            assert_eq!(ran.code, Some(1), "{name}: {conclusions}");
            let why = format!(
                "::error::{name} on {COMMIT}: {instead}. Wait for it, or put it right on dev.\n"
            );
            assert_eq!(ran.out, why);
        }
        // An answer that is about something else.
        let ran = step(&all_passed().with(answer, "{}"), &["passed"]);
        assert_eq!(ran.code, Some(2), "{name}: {}", ran.out);
    }

    let is_silent = "echo 'error connecting to api.github.com' >&2\nexit 1";
    let ran = step(&Runner::new().with_program("gh", is_silent), &["passed"]);
    assert_eq!(ran.code, Some(2));
    assert!(
        ran.out
            .contains("gh failed: error connecting to api.github.com")
    );
}

/// GitHub, asked where a tag is and told to make one. For a tag that is not there, the real one says so on both ways out.
const TAGS: &str = r#"of=repos/YosemiteCrew/openrunic/git
case "$2" in
"$of/ref/tags/"*)
  test "$1 $3 $4" = "api --jq .object.sha"
  if test -e "$here/${2##*/}"; then cat "$here/${2##*/}"; exit; fi
  echo '{"message":"Not Found","status":"404"}'
  echo 'gh: Not Found (HTTP 404)' >&2
  exit 1 ;;
"$of/refs")
  test "$1 $3 $5 $7 $#" = "api -f -f --silent 7"
  if test -e "$here/refuses"; then echo 'gh: Reference already exists (HTTP 422)' >&2; exit 1; fi
  echo "$4 $6" >> "$here/made" ;;
esac"#;

#[test]
fn a_tag_is_made_where_there_is_none_and_never_moved() {
    let other = "0".repeat(40);
    let (api, web) = (
        format!("ref=refs/tags/api-v0.6.0 sha={COMMIT}\n"),
        format!("ref=refs/tags/web-v0.6.0 sha={COMMIT}\n"),
    );
    let moved = |tag: &str| {
        format!(
            "::error::{tag} is at {other}, which is another commit. A tag that was published is never moved.\n"
        )
    };
    for (there, code, said, made) in [
        (
            [].as_slice(),
            0,
            format!("Made api-v0.6.0 at {COMMIT}.\nMade web-v0.6.0 at {COMMIT}.\n"),
            format!("{api}{web}"),
        ),
        (
            &[("api-v0.6.0", COMMIT)],
            0,
            format!("api-v0.6.0 is at {COMMIT} already.\nMade web-v0.6.0 at {COMMIT}.\n"),
            web.clone(),
        ),
        (
            &[("api-v0.6.0", COMMIT), ("web-v0.6.0", COMMIT)],
            0,
            format!("api-v0.6.0 is at {COMMIT} already.\nweb-v0.6.0 is at {COMMIT} already.\n"),
            String::new(),
        ),
        // GitHub has said nothing, and refuses to make a tag that is there.
        (
            &[("web-v0.6.0", "")],
            0,
            format!("Made api-v0.6.0 at {COMMIT}.\nMade web-v0.6.0 at {COMMIT}.\n"),
            format!("{api}{web}"),
        ),
        (
            &[("api-v0.6.0", &other)],
            1,
            moved("api-v0.6.0"),
            String::new(),
        ),
        // The first one is not made either.
        (
            &[("web-v0.6.0", &other)],
            1,
            moved("web-v0.6.0"),
            String::new(),
        ),
    ] {
        let runner = Runner::new().with_program("gh", TAGS);
        let runner = there.iter().fold(runner, |runner, (tag, commit)| {
            runner.with(tag, format!("{commit}\n"))
        });
        let ran = step(&runner, &["tags", "0.6.0"]);
        assert_eq!((ran.code, ran.out), (Some(code), said), "{there:?}");
        assert_eq!(runner.read("made"), made, "{there:?}");
    }

    let runner = Runner::new().with_program("gh", TAGS).with("refuses", "");
    let ran = step(&runner, &["tags", "0.6.0"]);
    assert_eq!(ran.code, Some(1));
    assert_eq!(ran.out, "::error::gh did not succeed: exit status: 1.\n");
    assert_eq!(ran.err, "gh: Reference already exists (HTTP 422)\n");
}

/// GitHub, asked whether a release is a draft and told to publish one.
const RELEASES: &str = r#"case "$1 $2" in
"release view")
  test "$4 $5 $6 $7" = "--json isDraft --jq .isDraft"
  if test -e "$here/$3"; then cat "$here/$3"; exit; fi
  echo 'release not found' >&2
  exit 1 ;;
"release create")
  if test -e "$here/refuses"; then echo 'HTTP 422: Validation Failed' >&2; exit 1; fi
  printf '%s\n' "$@" -- >> "$here/made" ;;
esac"#;

#[test]
fn a_release_is_published_once_and_the_notes_are_in_one_of_the_two() {
    let web = "release\ncreate\nweb-v0.6.0\n--verify-tag\n--title\nopenrunic web 0.6.0\n--latest=false\n--notes\n\
               The `web` image, from the same commit as \
               [api-v0.6.0](https://github.com/YosemiteCrew/openrunic/releases/tag/api-v0.6.0), which has the \
               notes.\n--\n";
    let api = "release\ncreate\napi-v0.6.0\n--verify-tag\n--title\nopenrunic 0.6.0\n--latest\n--notes-file\n\
               docs/releases/0.6.0.md\n--\n";
    let is_there = |tag| format!("{tag} is published already.\n");
    for (there, said, made) in [
        ([].as_slice(), String::new(), format!("{web}{api}")),
        (&["web-v0.6.0"], is_there("web-v0.6.0"), api.to_owned()),
        (&["api-v0.6.0"], is_there("api-v0.6.0"), web.to_owned()),
        (
            &["web-v0.6.0", "api-v0.6.0"],
            is_there("web-v0.6.0") + &is_there("api-v0.6.0"),
            String::new(),
        ),
    ] {
        let runner = Runner::new().with_program("gh", RELEASES);
        let runner = there
            .iter()
            .fold(runner, |runner, tag| runner.with(tag, "false\n"));
        let ran = step(&runner, &["publish", "0.6.0"]);
        assert_eq!((ran.code, ran.out), (Some(0), said), "{there:?}");
        assert_eq!(runner.read("made"), made, "{there:?}");
    }

    let runner = Runner::new()
        .with_program("gh", RELEASES)
        .with("refuses", "");
    let ran = step(&runner, &["publish", "0.6.0"]);
    assert_eq!(
        (ran.code, ran.err.as_str()),
        (Some(1), "HTTP 422: Validation Failed\n")
    );
}

#[test]
fn a_draft_is_not_taken_for_a_release_that_is_published() {
    for says in ["true\n", ""] {
        let runner = Runner::new()
            .with_program("gh", RELEASES)
            .with("web-v0.6.0", says);
        let ran = step(&runner, &["publish", "0.6.0"]);
        assert_eq!(ran.code, Some(1));
        let why = "::error::The release web-v0.6.0 is there, and GitHub does not say that it is published. If it is \
                   a draft, delete it and run this again.\n";
        assert_eq!(ran.out, why);
        assert_eq!(runner.read("made"), "");
    }
}

/// GitHub, asked for the files of a release and the runs for it, and told to run something. What it cannot do is in a
/// file.
const RUNS: &str = r#"if grep -Fxq "$1 $2" "$here/cannot"; then echo "$1 $2: no answer" >&2; exit 1; fi
case "$1 $2" in
"release view") ;;
"run list") cat "$here/last" ;;
*) echo "$*" >> "$here/started" ;;
esac"#;

#[test]
fn nothing_is_started_when_github_does_not_answer() {
    let with = |cannot: &str, last: &str| {
        Runner::new()
            .with_program("gh", RUNS)
            .with("cannot", cannot)
            .with("last", last)
    };
    for (cannot, code) in [("release view", 2), ("run list", 2), ("workflow run", 1)] {
        let runner = with(cannot, "");
        let ran = step(&runner, &["start", "0.6.0"]);
        assert_eq!(ran.code, Some(code), "{cannot}: {}", ran.out);
        assert!((ran.out + &ran.err).contains(&format!("{cannot}: no answer")));
        assert_eq!(runner.read("started"), "", "{cannot}");
    }
}

#[test]
fn a_run_that_does_not_say_how_far_it_is_is_left_alone() {
    // The space is what is left of an answer without a status.
    for last in ["72 \n", "72 queued\n", "72 in_progress\n"] {
        let runner = Runner::new()
            .with_program("gh", RUNS)
            .with("cannot", "")
            .with("last", last);
        let ran = step(&runner, &["start", "0.6.0"]);
        assert_eq!(ran.code, Some(0));
        let still = |workflow, tag| format!("Run 72 of {workflow} is still at {tag}.\n");
        let all = ["api-v0.6.0", "web-v0.6.0"]
            .map(|tag| still("release-attest.yml", tag) + &still("supply-chain.yml", tag));
        assert_eq!(ran.out, all.concat());
        assert_eq!(runner.read("started"), "");
    }
}
