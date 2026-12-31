//! Asking GitHub how often this repository was cloned, and keeping the history of it.

use crate::support::{Ran, Runner};
use openrunic_ci::traffic::date;

const REPOSITORY: (&str, &str) = ("GITHUB_REPOSITORY", "YosemiteCrew/openrunic");
const TOKEN: (&str, &str) = ("GH_TOKEN", "made-up-token");

/// GitHub, with the answers that a test has written down for it. The real one filters what it prints as `jq` does.
const GH: &str = r#"echo "$GH_TOKEN asks $*" >> "$here/asked"
jq --compact-output "$4" < "$here/answers/${2##*/}""#;

fn could_not_run(why: &str) -> Ran {
    Ran {
        code: Some(2),
        out: format!("::error::traffic could not run: {why}\n"),
        err: String::new(),
    }
}

fn is_done(said: &str) -> Ran {
    Ran {
        code: Some(0),
        out: said.to_owned(),
        err: String::new(),
    }
}

/// Asks a GitHub that answers this about the clones and this about the views.
fn ask(clones: &str, views: &str) -> (Runner, Ran) {
    let runner = Runner::new()
        .with_program("gh", GH)
        .with("answers/clones", clones)
        .with("answers/views", views);
    let ran = runner.ci(&["traffic", "ask", "traffic"], &[REPOSITORY, TOKEN]);
    (runner, ran)
}

const CLONES: &str = r#"{"count": 7, "uniques": 3, "clones": [
    {"timestamp": "2026-01-30T00:00:00Z", "count": 2, "uniques": 1},
    {"timestamp": "2026-01-31T00:00:00Z", "count": 5, "uniques": 2}
]}"#;

/// Nobody has looked at it, and GitHub says so with a list that has nothing in it.
const NO_VIEWS: &str = r#"{"count": 0, "uniques": 0, "views": []}"#;

#[test]
fn the_days_that_github_gives_are_there_for_the_next_job() {
    let (runner, ran) = ask(CLONES, NO_VIEWS);
    assert_eq!(ran, is_done(""));
    assert_eq!(
        runner.read("work/traffic/clones.json"),
        "{\"days\":[{\"timestamp\":\"2026-01-30T00:00:00Z\",\"count\":2,\"uniques\":1},\
         {\"timestamp\":\"2026-01-31T00:00:00Z\",\"count\":5,\"uniques\":2}]}\n"
    );
    assert_eq!(runner.read("work/traffic/views.json"), "{\"days\":[]}\n");
    assert_eq!(runner.read("outputs"), "asked=true\n");
    let asked = ["clones", "views"].map(|what| {
        format!(
            "made-up-token asks api repos/YosemiteCrew/openrunic/traffic/{what} \
             --jq {{days: .{what}}} | select(.days | type == \"array\")\n"
        )
    });
    assert_eq!(runner.read("asked"), asked.concat());
}

/// It would look like a time in which nobody came.
#[test]
fn an_answer_without_days_is_refused() {
    let no_days = |what| {
        let question = format!("repos/YosemiteCrew/openrunic/traffic/{what}");
        could_not_run(&format!(
            "GitHub has answered {question} without a list of days."
        ))
    };
    for answer in [
        "",
        "null",
        "{}",
        r#"{"message": "made up"}"#,
        r#"{"clones": null, "views": null}"#,
        r#"{"clones": {"2026-01-31": 5}, "views": {"2026-01-31": 5}}"#,
        r#"{"clones": "none", "views": 0}"#,
    ] {
        let (runner, ran) = ask(answer, NO_VIEWS);
        assert_eq!(ran, no_days("clones"), "{answer}");
        assert_eq!(runner.read("outputs"), "", "{answer}");

        let (runner, ran) = ask(CLONES, answer);
        assert_eq!(ran, no_days("views"), "{answer}");
        assert_eq!(runner.read("outputs"), "", "{answer}");
    }
    let (runner, ran) = ask("[]", NO_VIEWS);
    assert_eq!((ran.code, runner.read("outputs").as_str()), (Some(2), ""));
    assert!(ran.out.contains("gh failed: "), "{}", ran.out);
}

#[test]
fn a_question_that_github_refuses_is_a_failure() {
    let says_no =
        "echo '{\"message\":\"made up\"}'\necho 'gh: Not accessible (HTTP 403)' >&2\nexit 1";
    let runner = Runner::new().with_program("gh", says_no);
    let ran = runner.ci(&["traffic", "ask", "traffic"], &[REPOSITORY, TOKEN]);
    assert_eq!(
        ran,
        could_not_run("gh failed: gh: Not accessible (HTTP 403)")
    );
    assert_eq!(runner.read("outputs"), "");
}

/// A run that is red every morning for a setting that nobody has made teaches people to look past it.
#[test]
fn without_the_token_it_is_said_what_is_missing_and_nothing_fails() {
    for token in [vec![], vec![("GH_TOKEN", "")]] {
        let runner = Runner::new().with_program("gh", GH);
        let variables = [vec![REPOSITORY], token].concat();
        let ran = runner.ci(&["traffic", "ask", "traffic"], &variables);
        assert_eq!(
            ran,
            is_done("::notice::No traffic was recorded, because TRAFFIC_READ_TOKEN is not set.\n")
        );
        assert_eq!(
            runner.read("summary"),
            "### No traffic was recorded\n\n\
             GitHub only gives these numbers to somebody with the permission Administration: read, and a\n\
             workflow cannot have it. Make a fine-grained personal access token with that permission for\n\
             this repository, and save it as the secret TRAFFIC_READ_TOKEN. Until then every day that is\n\
             older than fourteen is lost.\n"
        );
        // Neither was GitHub asked, nor do the jobs after this one have anything to do.
        assert_eq!(
            (runner.read("asked"), runner.read("outputs")),
            Default::default()
        );
        assert!(!runner.path().join("work/traffic").exists());
    }
}

#[test]
fn a_folder_that_is_there_already_is_not_taken_for_the_answer() {
    let runner = Runner::new()
        .with_program("gh", GH)
        .with("work/traffic/clones.json", "from before\n");
    let ran = runner.ci(&["traffic", "ask", "traffic"], &[REPOSITORY, TOKEN]);
    assert_eq!((ran.code, runner.read("outputs").as_str()), (Some(2), ""));
    let why = "::error::traffic could not run: traffic cannot be made: ";
    assert!(ran.out.starts_with(why), "{}", ran.out);
    assert_eq!(runner.read("work/traffic/clones.json"), "from before\n");
}

#[test]
fn an_answer_that_cannot_be_written_down_is_a_failure() {
    let in_the_way = "mkdir traffic/clones.json\necho '{\"days\":[]}'";
    let runner = Runner::new().with_program("gh", in_the_way);
    let ran = runner.ci(&["traffic", "ask", "traffic"], &[REPOSITORY, TOKEN]);
    assert_eq!((ran.code, runner.read("outputs").as_str()), (Some(2), ""));
    let why = "::error::traffic could not run: traffic/clones.json cannot be made: ";
    assert!(ran.out.starts_with(why), "{}", ran.out);
}

/// Whatever stands in the place of a program is not there either.
#[test]
fn a_program_that_is_not_there_is_named() {
    let runner = Runner::new();
    let nowhere = ("PATH", runner.path().to_str().unwrap());
    for (what, program) in [("ask", "gh"), ("keep", "git")] {
        let ran = runner.ci(&["traffic", what, "traffic"], &[REPOSITORY, TOKEN, nowhere]);
        assert_eq!(ran.code, Some(2));
        let why = format!("::error::traffic could not run: {program} did not start: ");
        assert!(ran.out.starts_with(&why), "{}", ran.out);
    }
    assert_eq!(runner.read("outputs"), "");
}

#[test]
fn what_it_is_asked_has_to_be_complete() {
    let usage = "Usage: cargo ci traffic ask <folder> | keep <folder>";
    for arguments in [
        ["traffic"].as_slice(),
        &["traffic", "ask"],
        &["traffic", "keep"],
        &["traffic", "forget", "traffic"],
        &["traffic", "ask", "traffic", "again"],
    ] {
        let ran = Runner::new().ci(arguments, &[REPOSITORY, TOKEN]);
        assert_eq!(ran, could_not_run(usage), "{arguments:?}");
    }
    for (task, variables, missing) in [
        ("ask", [TOKEN].as_slice(), "GITHUB_REPOSITORY"),
        ("keep", &[TOKEN], "GITHUB_REPOSITORY"),
        ("keep", &[REPOSITORY], "GH_TOKEN"),
    ] {
        let ran = Runner::new().ci(&["traffic", task, "traffic"], variables);
        assert_eq!(ran, could_not_run(&format!("{missing} is not set.")));
    }
}

/// Commits something in this checkout of the history, and GitHub has it then.
fn add(runner: &Runner, folder: &str, subject: &str) {
    let testina = [
        "-c",
        "user.name=Testina Patientsson",
        "-c",
        "user.email=testina@example.org",
        "-c",
        "commit.gpgsign=false",
    ];
    let commit = ["commit", "--quiet", "--allow-empty", "--message", subject];
    runner.does("git", &[&["-C", folder], &testina[..], &commit].concat());
    let push = ["push", "--quiet", "origin", "HEAD:traffic-data"];
    runner.does("git", &[&["-C", folder], &push[..]].concat());
}

/// The checkout of the code with the history in a folder of it, and GitHub, which is a folder beside that.
fn checkout() -> Runner {
    let runner = Runner::new().with_git();
    let branch = "--initial-branch=traffic-data";
    runner.does("git", &["init", "--quiet", "--bare", branch, "../github"]);
    runner.does("git", &["clone", "--quiet", "../github", "traffic-data"]);
    add(&runner, "traffic-data", "Begin");
    // Git goes by the longer one of two addresses that fit, so nothing here ever leaves this computer.
    let there = runner.path().join("github").display().to_string();
    let github = "https://github.com/YosemiteCrew/openrunic.git";
    runner.with(
        "settings",
        format!("[url \"{there}\"]\n\tinsteadOf = {github}\n"),
    )
}

fn keep(runner: &Runner) -> Ran {
    let settings = runner.path().join("settings");
    let settings = ("GIT_CONFIG_GLOBAL", settings.to_str().unwrap());
    runner.ci(
        &["traffic", "keep", "traffic-data"],
        &[REPOSITORY, TOKEN, settings],
    )
}

/// What GitHub has on the branch with the history, the last commit first.
fn kept(runner: &Runner, form: &str) -> Vec<String> {
    let form = format!("--format={form}");
    let said = runner.does(
        "git",
        &["--git-dir=../github", "log", &form, "traffic-data"],
    );
    said.lines().map(str::to_owned).collect()
}

#[test]
fn what_is_new_is_committed_and_pushed() {
    let runner = checkout()
        .with("work/traffic-data/history/clones.json", "{}\n")
        .with("work/traffic-data/README.md", "# Traffic history\n");
    assert_eq!(keep(&runner), is_done(""));

    let commits = kept(&runner, "%an|%ae|%cn|%ct|%s");
    let [last, first] = commits.as_slice() else {
        panic!("{commits:?}");
    };
    assert!(first.ends_with("|Begin"), "{first}");
    let [name, address, committer, seconds, subject] = last.split('|').collect::<Vec<_>>()[..]
    else {
        panic!("{last}");
    };
    let bot = "github-actions[bot]";
    assert_eq!((name, committer), (bot, bot));
    assert_eq!(
        address,
        "41898282+github-actions[bot]@users.noreply.github.com"
    );
    // The day may have ended between the message and the commit.
    let seconds: u64 = seconds.parse().unwrap();
    let days = [seconds, seconds - 60].map(|seconds| date(seconds / 86_400));
    let through = subject
        .strip_prefix("chore(repo): record traffic through ")
        .unwrap();
    assert!(
        days.contains(&through.to_owned()),
        "{through} and not {days:?}"
    );

    let files = [
        "--git-dir=../github",
        "ls-tree",
        "-r",
        "--name-only",
        "traffic-data",
    ];
    assert_eq!(
        runner.does("git", &files),
        "README.md\nhistory/clones.json\n"
    );
    // The checkout of the code around it is as it was.
    assert_eq!(runner.does("git", &["ls-files"]), "");

    assert_eq!(keep(&runner), is_done("Nothing is new.\n"));
    assert_eq!(kept(&runner, "%s").len(), 2);
}

#[test]
fn a_history_that_somebody_else_has_added_to_is_left_as_it_is() {
    let runner = checkout().with("work/traffic-data/README.md", "# Traffic history\n");
    runner.does("git", &["clone", "--quiet", "../github", "../elsewhere"]);
    add(&runner, "../elsewhere", "Somebody else");

    let ran = keep(&runner);
    assert_eq!(ran.code, Some(2));
    let why = "::error::traffic could not run: git push failed: ";
    assert!(ran.out.starts_with(why), "{}", ran.out);
    assert!(ran.out.contains("rejected"), "{}", ran.out);
    assert_eq!(kept(&runner, "%s"), ["Somebody else", "Begin"]);
}

/// Git looks for a repository in every folder above, and the next one is that of the code.
#[test]
fn a_folder_that_is_no_checkout_is_refused() {
    let runner = Runner::new()
        .with_git()
        .with("settings", "")
        .with("work/traffic-data/README.md", "# Traffic history\n");
    let ran = keep(&runner);
    assert_eq!(ran.code, Some(2));
    let why = "::error::traffic could not run: git failed: fatal: not a git repository";
    assert!(ran.out.starts_with(why), "{}", ran.out);
    assert_eq!(runner.does("git", &["ls-files"]), "");
}

/// Git that only writes down what it is to do, and fails at one of these.
const FAILS: &str = r#"for word in "$@"; do
  case $word in
  add | diff | commit | push)
    echo "$word" >> "$here/asked"
    if [ "$word" = "$(cat "$here/fails")" ]; then echo 'fatal: made up' >&2; exit 128; fi
    if [ "$word" = diff ]; then exit 1; fi
    exit 0 ;;
  esac
done"#;

#[test]
fn nothing_is_done_after_git_has_failed() {
    let does = ["add", "diff", "commit", "push"];
    for (place, fails) in (1..).zip(does) {
        let runner = Runner::new()
            .with_program("git", FAILS)
            .with("fails", fails);
        let ran = runner.ci(&["traffic", "keep", "traffic-data"], &[REPOSITORY, TOKEN]);
        let what = match fails {
            "diff" | "push" => format!("git {fails}"),
            _ => "git".to_owned(),
        };
        assert_eq!(
            ran,
            could_not_run(&format!("{what} failed: fatal: made up"))
        );
        let asked: Vec<_> = does[..place]
            .iter()
            .map(|word| format!("{word}\n"))
            .collect();
        assert_eq!(runner.read("asked"), asked.concat());
    }
}

/// Git, which takes the part of it that speaks to GitHub from here when it pushes.
const PUSHES: &str = r#"PATH=${PATH#"$here/programs:"}
case "$*" in
*push*)
  echo "git $*" >> "$here/asked"
  export GIT_EXEC_PATH="$here/programs" ;;
esac
exec git "$@""#;

/// That part. It writes down what it was started with and who Git says that it is, as it would for GitHub, and fails.
const SPEAKS: &str = r#"echo "${0##*/} $*" >> "$here/asked"
unset GIT_EXEC_PATH
git=$(PATH=${PATH#"$here/programs:"}; command -v git)
printf 'protocol=https\nhost=github.com\n\n' | PATH="$here/programs:$PATH" "$git" credential fill >> "$here/asked"
echo "fatal: refused with $GH_TOKEN" >&2
exit 128"#;

/// `gh` as Git asks it for the name and the password.
const KNOWS: &str = r#"[ "$*" = 'auth git-credential get' ]
printf 'username=x-access-token\npassword=%s\n' "$GH_TOKEN""#;

/// A checkout with somebody in its settings who remembers passwords, and whom nobody may ask.
fn with_somebody_who_remembers() -> Runner {
    let runner = checkout();
    let remembers = "!f() { echo username=somebody; echo password=else; }; f";
    let settings = ["-C", "traffic-data", "config", "credential.helper"];
    runner.does("git", &[&settings[..], &[remembers]].concat());
    runner
}

#[test]
fn the_token_goes_to_github_and_nowhere_else() {
    let runner = with_somebody_who_remembers()
        .with_program("git", PUSHES)
        .with_program("git-remote-https", SPEAKS)
        .with_program("gh", KNOWS)
        .with("settings", "")
        .with("work/traffic-data/README.md", "# Traffic history\n");
    let ran = keep(&runner);
    let (_, token) = TOKEN;
    assert_eq!((ran.code, ran.err.as_str()), (Some(2), ""));
    // What Git adds to that is not the same in every version.
    let why = "::error::traffic could not run: git push failed: fatal: refused with ***";
    assert!(ran.out.starts_with(why), "{}", ran.out);
    assert!(!ran.out.contains(token), "{}", ran.out);
    let address = "https://github.com/YosemiteCrew/openrunic.git";
    let asked = format!(
        "git -C traffic-data --git-dir=.git push --quiet {address} HEAD:traffic-data\n\
         git-remote-https {address} {address}\n\
         protocol=https\nhost=github.com\nusername=x-access-token\npassword={token}\n"
    );
    assert_eq!(runner.read("asked"), asked);
}

#[test]
fn a_day_is_told_by_how_many_came_before_it() {
    for (days, expected) in [
        (0, "1970-01-01"),
        (30, "1970-01-31"),
        (31, "1970-02-01"),
        (58, "1970-02-28"),
        (59, "1970-03-01"),
        (119, "1970-04-30"),
        (120, "1970-05-01"),
        (180, "1970-06-30"),
        (242, "1970-08-31"),
        (272, "1970-09-30"),
        (333, "1970-11-30"),
        (364, "1970-12-31"),
        (365, "1971-01-01"),
        // Every fourth year has a day more, but not every hundredth, and yet every four hundredth.
        (789, "1972-02-29"),
        (790, "1972-03-01"),
        (1_095, "1972-12-31"),
        (1_096, "1973-01-01"),
        (11_016, "2000-02-29"),
        (11_017, "2000-03-01"),
        (20_818, "2026-12-31"),
        (47_540, "2100-02-28"),
        (47_541, "2100-03-01"),
    ] {
        assert_eq!(date(days), expected);
    }
}
