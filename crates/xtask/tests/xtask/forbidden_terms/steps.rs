//! The job itself, one step after the other as GitHub runs it, on repositories of the test's own.
//!
//! Git is the real one, and what is looked with is the finished program. Whatever would build something only writes down
//! what it was asked to build, and where.

use super::{NAMES_B64, steps, workflow};
use crate::stand_in::{path_with, stand_ins};
use crate::support::Repository;
use openrunic_xtask::repo::git;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;

/// What a base has to look with, by the file that tells. Nothing starts the script of one from before 0.6.0 any more.
const CRATE: &str = "crates/xtask/src/forbidden_terms.rs";
const SCRIPT: &str = "scripts/ci/forbidden-terms.mjs";

/// Six lines, and every name on the list is in one of them.
const KNOWN_B64: &str = "YWNtZWhlYWx0aAphY21lIGhlYWx0aAphY21lLWhlYWx0aApBY21lIEhlYWx0aCBMdGQKYWNtZWhlYWx0aCAxMDAlCmFuIGFjbWUtaGVhbHRoIGNoYXJ0Cg==";

/// The programs that a step starts. What is built, what is tried out and what fetches is not told what is on the list.
/// Only where it is, every task of `xtask` asks Git first.
const PROGRAM: &str = r#"set -eu
asked="${0##*/} $*"
if test "$asked" != "git rev-parse --show-toplevel"; then
  echo "$asked in ${PWD##*/}" >> "${0%/*}/asked"
  if env | grep -q LIST; then echo "$asked was given the list"; exit 1; fi
fi
PATH=${PATH#*:}
case "$asked" in
"git "*) exec git "$@" ;;
esac"#;

/// A run of the job, for the pull request 7 that is to be merged into `dev`.
struct Job {
    github: Repository,
    event: Value,
    secrets: [&'static str; 2],
    xtask: String,
}

/// What came of it.
struct Played {
    is_good: bool,
    ran: Vec<String>,
    log: String,
    asked: Vec<String>,
}

impl Job {
    /// The base has its check in this file. The pull request does this to the files, and says this about it.
    fn new(check: &str, change: impl Fn(&Path), message: &str) -> Self {
        let github = Repository::new()
            .with(check, "What the base looks with.\n")
            .with("note.md", "Fine.\n")
            .with("other.md", "Fine.\n")
            .with("gone.md", "Acme Health\n");
        let does = |arguments: &[&str]| git(github.path(), arguments).unwrap();
        // This was there before, and `dev` has been rid of it since. It is not for this pull request to answer for,
        // although the file is still there where its branch began.
        does(&["commit", "--quiet", "--message", "docs: acmehealth"]);
        does(&["checkout", "--quiet", "-b", "feat/chart"]);
        change(github.path());
        does(&["add", "--all"]);
        does(&["commit", "--quiet", "--allow-empty", "--message", message]);
        does(&["update-ref", "refs/pull/7/head", "HEAD"]);
        does(&["checkout", "--quiet", "dev"]);
        does(&["rm", "--quiet", "gone.md"]);
        does(&["commit", "--quiet", "--message", "docs: no acme-health"]);
        let base = String::from_utf8(does(&["rev-parse", "HEAD"])).unwrap();
        let event = json!({"pull_request": {
            "number": 7,
            "title": "feat(web): a chart",
            "body": null,
            "user": {"login": "testina"},
            "base": {"ref": "dev", "sha": base.trim()},
            "head": {"ref": "feat/chart", "repo": {"fork": false}},
        }});
        Self {
            github,
            event,
            secrets: [NAMES_B64, KNOWN_B64],
            xtask: format!("exec '{}' \"$@\"", env!("CARGO_BIN_EXE_xtask")),
        }
    }

    /// The same with nothing in the pull request that has to be found.
    fn clean(check: &str) -> Self {
        let change = |folder: &Path| fs::write(folder.join("chart.md"), "A chart.\n").unwrap();
        Self::new(check, change, "feat(web): a chart")
    }

    /// What an expression of the workflow stands for, in this checkout and with what the steps have said so far.
    fn stands_for(&self, expression: &str, folder: &Path) -> String {
        if let Some(file) = expression.strip_prefix("hashFiles('") {
            let is_there = folder.join("checkout").join(file.trim_end_matches("')"));
            return if is_there.exists() { "a hash" } else { "" }.to_owned();
        }
        if let Some(output) = expression.strip_prefix("steps.") {
            let (step, name) = output.split_once(".outputs.").unwrap();
            let said = fs::read_to_string(folder.join(format!("outputs-{step}")));
            let said = said.unwrap_or_default();
            let mut values = said
                .lines()
                .filter_map(|line| line.strip_prefix(name)?.strip_prefix('='));
            return values.next_back().unwrap_or_default().to_owned();
        }
        match expression {
            "github.event_name" => self.started_by().to_owned(),
            "secrets.FORBIDDEN_TERMS_PATTERN_B64" => self.secrets[0].to_owned(),
            "secrets.FORBIDDEN_TERMS_CORPUS_B64" => self.secrets[1].to_owned(),
            other => {
                let place = other
                    .strip_prefix("github.event")
                    .unwrap()
                    .replace('.', "/");
                match self.event.pointer(&place) {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::String(text)) => text.clone(),
                    Some(other) => other.to_string(),
                }
            }
        }
    }

    fn started_by(&self) -> &'static str {
        match self.event.get("pull_request") {
            Some(_) => "pull_request",
            None => "workflow_dispatch",
        }
    }

    /// Whether a step with this condition runs, when none before it has failed.
    fn is_so(&self, condition: &str, folder: &Path) -> bool {
        condition.split(" && ").all(|part| {
            let (is_equal, (left, right)) = match part.split_once(" != ") {
                Some(sides) => (false, sides),
                None => (true, part.split_once(" == ").unwrap()),
            };
            (self.stands_for(left, folder) == right.trim_matches('\'')) == is_equal
        })
    }

    fn play(&self) -> Played {
        let program = PROGRAM.replace("LIST", NAMES_B64);
        let programs = ["cargo", "git", "node", "rustup"].map(|name| (name, &*program));
        let programs = stand_ins(&[&programs[..], &[("xtask", &*self.xtask)]].concat());
        let folder = programs.path();
        fs::create_dir(folder.join("temp")).unwrap();
        let there = self.github.path().to_str().unwrap();
        git(
            folder,
            &["clone", "--quiet", "--no-checkout", there, "checkout"],
        )
        .unwrap();
        let checkout = folder.join("checkout");
        let base = match self.stands_for("github.event.pull_request.base.sha", folder) {
            none if none.is_empty() => "dev".to_owned(),
            base => base,
        };
        git(&checkout, &["checkout", "--quiet", "--detach", &base]).unwrap();
        let event = folder.join("event.json");
        fs::write(&event, self.event.to_string()).unwrap();

        let mut played = Played {
            is_good: true,
            ran: vec![],
            log: String::new(),
            asked: vec![],
        };
        // The first one is the checkout.
        for step in steps(&workflow()).into_iter().skip(1) {
            let (about, runs) = match step.split_once("\n        run: ") {
                Some((about, runs)) => (about, Some(runs)),
                None => (step, None),
            };
            let said = |key: &str| {
                let mut lines = about
                    .lines()
                    .filter_map(|line| line.strip_prefix("        "));
                lines.find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
            };
            if !said("if").is_none_or(|condition| self.is_so(condition, folder)) {
                continue;
            }
            played.ran.push(about.lines().next().unwrap().to_owned());
            // The other checkout. GitHub has that commit and a repository of a test does not, so only the folder is made.
            let Some(runs) = runs else {
                let folder = about
                    .lines()
                    .find_map(|line| line.trim().strip_prefix("path: "));
                let folder = checkout.join(folder.unwrap());
                fs::create_dir(&folder).unwrap();
                fs::write(folder.join("Cargo.toml"), "").unwrap();
                continue;
            };
            let place = match said("working-directory") {
                None => ".".to_owned(),
                Some(either) => {
                    let either = either
                        .strip_prefix("${{ ")
                        .and_then(|either| either.strip_suffix(" }}"));
                    let (condition, either) = either.unwrap().split_once(" && ").unwrap();
                    let (one, other) = either.split_once(" || ").unwrap();
                    let place = if self.is_so(condition, folder) {
                        one
                    } else {
                        other
                    };
                    place.trim_matches('\'').to_owned()
                }
            };
            let variables = about.lines().filter_map(|line| {
                let (name, value) = line.strip_prefix("          ")?.split_once(": ${{ ")?;
                let value = value.strip_suffix(" }}").unwrap();
                Some((name, self.stands_for(value, folder)))
            });
            let runs = format!("exec 2>&1\n{}", runs.strip_prefix("|\n").unwrap_or(runs));
            let outputs = format!("outputs-{}", said("id").unwrap_or_default());
            let ended = Command::new("bash")
                .args(["--noprofile", "--norc", "-eo", "pipefail", "-c", &runs])
                .current_dir(checkout.join(place))
                .env("PATH", path_with(&programs))
                .env("HOME", folder)
                .env("RUNNER_TEMP", folder.join("temp"))
                .env("GITHUB_ACTIONS", "true")
                .env("GITHUB_EVENT_NAME", self.started_by())
                .env("GITHUB_EVENT_PATH", &event)
                .env("GITHUB_OUTPUT", folder.join(outputs))
                .envs(variables)
                .output()
                .unwrap();
            played.log += &String::from_utf8(ended.stdout).unwrap();
            if !ended.status.success() {
                played.is_good = false;
                break;
            }
        }
        // Whatever the pull request brings was only read. What is checked out is what the base has.
        let now = git(&checkout, &["rev-parse", "HEAD"]).unwrap();
        let base = git(&checkout, &["rev-parse", &base]).unwrap();
        assert_eq!(now, base);
        let beside = if checkout.join(CRATE).exists() {
            ""
        } else {
            "?? check/\n"
        };
        let status = git(&checkout, &["status", "--porcelain"]).unwrap();
        assert_eq!(String::from_utf8(status).unwrap(), beside);

        let asked = fs::read_to_string(folder.join("asked")).unwrap_or_default();
        let asked = asked.replace(folder.to_str().unwrap(), "~");
        played.asked = asked.lines().map(str::to_owned).collect();
        played
    }
}

/// The log as everybody reads it. GitHub shows nothing of what it is told to hide.
fn shown(played: &Played) -> Vec<&str> {
    let lines = played.log.lines();
    lines
        .filter(|line| !line.starts_with("::add-mask::"))
        .collect()
}

/// The steps after the checkout, in their order.
const STEPS: [&str; 9] = [
    "Build the check",
    "Look whether the secrets are there",
    "Test the check, and build it",
    "Hide what the secrets say",
    "Try the check",
    "Fetch what is to be read",
    "Write down what the pull request says and changes",
    "Read it",
    "Only call it clean if it was read",
];

/// What comes before them for a base that does not have the crate.
const ELSEWHERE: &str = "Checkout the check, for a base from before 0.6.0";

#[test]
fn the_check_that_the_base_has_looks_and_otherwise_the_one_that_is_named() {
    for (check, ran, place) in [
        (CRATE, STEPS.to_vec(), "checkout"),
        (SCRIPT, [&[ELSEWHERE][..], &STEPS].concat(), "check"),
    ] {
        let played = Job::clean(check).play();
        assert!(played.is_good, "{}", played.log);
        assert_eq!(played.ran, ran);
        let started: Vec<_> = played
            .asked
            .iter()
            .filter(|asked| !asked.starts_with("git "))
            .collect();
        let asked = [
            "rustup toolchain install",
            "cargo install --debug --locked --path crates/xtask",
            "cargo test --locked --package openrunic-xtask -- --skip this_repository",
        ];
        let asked = asked.map(|asked| format!("{asked} in {place}"));
        assert_eq!(started, asked.each_ref());
        // GitHub hides something from where it is told to, so it is told before anything is tried or read.
        let told = played
            .log
            .lines()
            .map_while(|line| line.strip_prefix("::add-mask::"));
        let told: Vec<_> = told.collect();
        for line in [
            "acmehealth|acme health|acme-health",
            "acmehealth",
            "acme health",
            "acme-health",
            "Acme Health Ltd",
            "an acme-health chart",
        ] {
            assert!(told.contains(&line), "{line}: {told:?}");
        }
        let [tried, read] = shown(&played)[..] else {
            panic!("{}", played.log);
        };
        assert!(
            tried.contains("armed - pattern compiled, 6 known positives all matched"),
            "{tried}"
        );
        assert!(read.contains("clean - 6 surfaces read"), "{read}");
    }
}

/// The run is red, and it says where they are and not what they are.
#[test]
fn a_name_is_found_wherever_the_pull_request_has_it() {
    let change = |folder: &Path| {
        fs::write(folder.join("Acme-Health.md"), "Fine.\n").unwrap();
        fs::write(folder.join("note.md"), "Fine.\nLike Acme Health.\n").unwrap();
        // A file that becomes a link says no more than where it leads to.
        fs::remove_file(folder.join("other.md")).unwrap();
        std::os::unix::fs::symlink("acmehealth.md", folder.join("other.md")).unwrap();
    };
    for check in [CRATE, SCRIPT] {
        let mut job = Job::new(check, change, "feat(web): a chart\n\nLike acmehealth.");
        let said = &mut job.event["pull_request"];
        said["head"]["ref"] = json!("feat/acmehealth");
        said["title"] = json!("feat(web): the ACMEHEALTH chart");
        said["body"] = json!("A chart.\r\n\r\nLike acme health.");
        let played = job.play();
        assert!(!played.is_good);
        assert_eq!(played.ran.last().unwrap(), STEPS[7]);
        let shown = shown(&played);
        let places = shown.iter().filter_map(|line| line.strip_prefix("  "));
        assert_eq!(
            places.collect::<Vec<_>>(),
            [
                "[diff] note.md:2",
                "[diff] other.md:1",
                "[names] entry 1",
                "[messages] entry 3",
                "[branch] entry 1",
                "[title] entry 1",
                "[body] entry 3",
            ]
        );
        let shown = shown.concat().to_lowercase();
        assert!(!shown.contains("acme"), "{shown}");
    }
}

/// It has tried the list then, and there was no pull request to read.
#[test]
fn a_run_that_was_started_by_hand_is_never_green() {
    for check in [CRATE, SCRIPT] {
        let mut job = Job::clean(check);
        job.event = json!({"ref": "refs/heads/dev"});
        let played = job.play();
        assert!(!played.is_good);
        assert_eq!(played.ran.last().unwrap(), STEPS[8]);
        assert!(!played.asked.iter().any(|asked| asked.starts_with("git ")));
        let shown = shown(&played);
        assert!(shown[0].contains("armed"), "{shown:?}");
        assert_eq!(
            shown[1],
            "::error::Nothing was read in this run, so it cannot say that nothing was found."
        );
    }
}

/// Neither how a program ended nor that it was started says that it has looked.
#[test]
fn a_scan_that_only_ends_well_is_not_a_clean_one() {
    for check in [CRATE, SCRIPT] {
        let mut job = Job::clean(check);
        job.xtask = format!("if test \"$2\" = scan; then exit 0; fi\n{}", job.xtask);
        let played = job.play();
        assert!(!played.is_good);
        assert_eq!(played.ran.last().unwrap(), STEPS[8]);
        assert!(
            played.log.contains("::error::Nothing was read in this run"),
            "{}",
            played.log
        );
    }
}

#[test]
fn without_a_secret_the_run_is_red_and_says_who_can_do_something() {
    let fork = "This pull request comes from a fork, and GitHub gives no secrets to those. There is \
                nothing for you to change. A maintainer looks for the names by hand before this is merged.";
    let dependabot = "GitHub keeps the secrets for Dependabot apart from the others. A maintainer sets \
                      both there as well, with 'gh secret set --app dependabot'.";
    let maintainer = "FORBIDDEN_TERMS_PATTERN_B64 or FORBIDDEN_TERMS_CORPUS_B64 is not set in this \
                      repository. A maintainer has to set both.";
    for check in [CRATE, SCRIPT] {
        for (is_fork, author, secrets, why) in [
            (true, "testina", ["", ""], fork),
            (false, "dependabot[bot]", [NAMES_B64, ""], dependabot),
            (false, "testina", ["", KNOWN_B64], maintainer),
        ] {
            let mut job = Job::clean(check);
            job.secrets = secrets;
            let said = &mut job.event["pull_request"];
            said["head"]["repo"]["fork"] = json!(is_fork);
            said["user"]["login"] = json!(author);
            let played = job.play();
            assert!(!played.is_good);
            assert_eq!(played.ran.last().unwrap(), STEPS[1]);
            assert_eq!(shown(&played)[0], format!("::error::{why}"));
        }
    }
}

/// The names are only half there, so nothing that is said about a pull request would be true.
#[test]
fn a_secret_that_was_cut_short_is_noticed_before_anything_is_read() {
    for check in [CRATE, SCRIPT] {
        let mut job = Job::clean(check);
        job.secrets[1] = "YWNtZWhlYWx0aAphY21lIGhlYWx0aAphY21lLWhlYWx0aAo=";
        let played = job.play();
        assert!(!played.is_good);
        assert_eq!(played.ran.last().unwrap(), STEPS[4]);
        assert!(!played.asked.iter().any(|asked| asked.starts_with("git ")));
        assert!(
            played
                .log
                .contains("decoded to 3 entries, fewer than the 6"),
            "{}",
            played.log
        );
    }
}
