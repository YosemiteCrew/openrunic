//! Which upgrades are tried again, what counts as working, and what is left behind afterwards.

use openrunic_xtask::Failure;
use openrunic_xtask::retry_deferred::{
    Attempt, DEFERRED, Deferred, Outcome, attempt, held, report, still_held,
};
use std::cell::RefCell;

const CONFIGURATION: &str = "
ignore:
  - dependency-name: 'typescript'
    update-types: ['version-update:semver-major']
  - dependency-name: \"@types/node\" # pinned
    update-types: ['version-update:semver-major']
  # - dependency-name: 'vite'
  -   dependency-name: eslint
  - dependency-name: '@eslint/js'
  - update-types: ['version-update:semver-major']
    dependency-name: 'jsdom'
";

fn named(name: &str) -> &'static Deferred {
    DEFERRED.iter().find(|one| one.name == name).unwrap()
}

#[test]
fn the_names_are_read_however_they_are_written() {
    assert_eq!(
        held(CONFIGURATION),
        ["typescript", "@types/node", "eslint", "@eslint/js", "jsdom"]
    );
}

#[test]
fn only_what_is_still_held_back_is_tried() {
    let names = |configuration| -> Vec<_> {
        let upgrades = still_held(configuration).unwrap();
        upgrades.iter().map(|one| one.name).collect()
    };
    assert_eq!(
        names(CONFIGURATION),
        ["eslint", "jsdom", "@types/node", "typescript"]
    );
    // It is tried as long as anything that moves together with it is held.
    assert_eq!(names("- dependency-name: '@vitest/browser'"), ["vitest"]);
    assert_eq!(names(""), [""; 0]);
}

#[test]
fn one_that_nobody_has_said_how_to_try_is_refused() {
    let refused = still_held(&format!(
        "{CONFIGURATION}\n- dependency-name: 'made-up'\n- dependency-name:\n- dependency-name: other"
    ));
    let why = "retry-deferred: Deferred dependency has no revisit gate: made-up, , other";
    assert_eq!(refused, Err(Failure::Found(why.into())));
}

#[test]
fn everything_this_repository_holds_back_can_be_tried() {
    let configuration = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.github/dependabot.yml");
    let configuration = std::fs::read_to_string(configuration).unwrap();
    assert!(held(&configuration).contains(&"vitest"));
    still_held(&configuration).unwrap();
}

/// Tries an upgrade with one command failing, and gives what came of it and every command.
fn tried(name: &str, failing: &str, printed: &str) -> (Attempt, Vec<String>) {
    let commands = RefCell::new(Vec::new());
    let start = |program: &str, arguments: &[&str]| {
        let command = format!("{program} {}", arguments.join(" "));
        commands.borrow_mut().push(command.clone());
        match program {
            _ if command == failing => Err(printed.to_owned()),
            "npm" => Ok("10.1.0\n".to_owned()),
            _ => Ok(String::new()),
        }
    };
    let attempt = attempt(named(name), start);
    (attempt, commands.into_inner())
}

#[test]
fn everything_that_moves_together_is_upgraded_and_nothing_stays() {
    let (attempt, commands) = tried("eslint", "", "");
    assert_eq!(attempt.upgrade.name, "eslint");
    assert_eq!(
        (attempt.latest.as_str(), attempt.outcome),
        ("10.1.0", Outcome::Adoptable)
    );
    let all = [
        "npm view eslint version",
        "pnpm --recursive update eslint@latest",
        "pnpm --recursive update @eslint/js@latest",
        "pnpm install --no-frozen-lockfile",
        "pnpm run lint",
        "git checkout -- .",
    ];
    assert_eq!(commands, all);

    // It stops at what fails, and puts everything back all the same.
    for failing in 1..5 {
        let (attempt, commands) = tried("eslint", all[failing], "peer\n\n  eslint@^9.7\n");
        let why = "peer\n  eslint@^9.7".to_owned();
        assert_eq!(
            (attempt.latest.as_str(), attempt.outcome),
            ("10.1.0", Outcome::Blocked(why))
        );
        assert_eq!(commands, [&all[..=failing], &all[5..]].concat());
    }
    let (attempt, commands) = tried("eslint", all[5], "no index");
    assert_eq!((attempt.outcome, commands.len()), (Outcome::Adoptable, 6));
}

#[test]
fn an_upgrade_that_nobody_can_decide_elsewhere_is_not_installed() {
    let (attempt, commands) = tried("@types/node", "", "");
    assert_eq!(
        (attempt.latest.as_str(), attempt.outcome),
        ("10.1.0", Outcome::ByPolicy)
    );
    assert_eq!(commands, ["npm view @types/node version"]);
}

/// Without a version there is nothing to install, and saying that it still fails would be made up.
#[test]
fn a_registry_that_does_not_answer_is_not_an_upgrade_that_fails() {
    for name in ["jsdom", "@types/node"] {
        let asked = format!("npm view {name} version");
        let (attempt, commands) = tried(name, &asked, "ENOTFOUND");
        assert_eq!(
            (attempt.latest.as_str(), attempt.outcome),
            ("?", Outcome::Unknown)
        );
        assert_eq!(commands, [asked]);
    }
}

#[test]
fn the_end_of_what_a_failure_printed_is_kept() {
    let lines: Vec<_> = (1..=20).map(|line| line.to_string()).collect();
    for (from, to) in [(1, 20), (1, 13), (1, 12), (9, 20), (20, 20)] {
        let printed = lines[from - 1..to].join("\n\n") + "\n";
        let (attempt, _) = tried("jsdom", "pnpm run test", &printed);
        let kept = lines[from.max(to.saturating_sub(11)) - 1..to].join("\n");
        assert_eq!(attempt.outcome, Outcome::Blocked(kept));
    }
}

const TOP: &str = "## Deferred major upgrades

Each of these is held in `.github/dependabot.yml` with a reason and a revisit
condition. This report evaluates those conditions by installing the newest
version and running the gate that failed, so a revisit condition is something
that gets answered rather than something that gets written down.

A green row is evidence that an upgrade is worth attempting - not that it is
safe. Read the changelog of a major before taking it.

| Package | Latest | Status | Held because |
| --- | --- | --- | --- |
";

#[test]
fn the_report_tells_the_four_outcomes_apart() {
    let of = |name, latest: &str, outcome| Attempt {
        upgrade: named(name),
        latest: latest.to_owned(),
        outcome,
    };
    assert_eq!(report(&[]), TOP);

    let mut attempts = vec![
        of("eslint", "10.1.0", Outcome::Adoptable),
        of("jsdom", "30.0.1", Outcome::Blocked("one\ntwo".into())),
        of("@types/node", "26.0.0", Outcome::ByPolicy),
        of("typescript", "?", Outcome::Unknown),
    ];
    let rows = "\
| `eslint` | 10.1.0 | **adoptable** | eslint-plugin-react peers at ^9.7 and throws on ESLint 10 |
| `jsdom` | 30.0.1 | still blocked | jsdom 30 dropped the separator between adjacent children in \
accessible names |
| `@types/node` | 26.0.0 | held by policy | pinned to the Node version this project runs and CI \
tests |
| `typescript` | ? | unknown | typescript-eslint peers below 7; TS 7 has no JS compiler API until \
7.1 |
";
    let blocked = "
<details><summary><code>jsdom</code> still fails</summary>

Compare this against the reason recorded in `dependabot.yml`: the same failure
means the block still holds, a different one means the entry needs rewriting.

```
one
two
```

</details>
";
    let one = "
**1 upgrade now pass the gate that was blocking it:** `eslint`. Remove the matching `ignore` entry \
to let Dependabot offer it again.
";
    assert_eq!(report(&attempts), format!("{TOP}{rows}{blocked}{one}"));

    attempts[3].outcome = Outcome::Adoptable;
    let both = "
**2 upgrades now pass the gate that was blocking them:** `eslint`, `typescript`. Remove the \
matching `ignore` entry to let Dependabot offer them again.
";
    assert!(report(&attempts).ends_with(&format!("{blocked}{both}")));
}

/// The finished program, with a package manager of the test's own.
#[cfg(unix)]
mod running {
    use crate::stand_in::{path_with, stand_in};
    use crate::support::{Ran, Repository, xtask};
    use std::fs;

    /// Changes a file as an upgrade does. With Vitest the tests pass, and with jsdom they fail.
    const PACKAGE_MANAGER: &str = r#"
case "$(basename "$0") $*" in
"npm view vitest version") echo 5.0.2 ;;
"npm view jsdom version") echo 30.0.1 ;;
npm*) echo "no such package" >&2; exit 1 ;;
"pnpm run test")
    if grep -q jsdom package.json; then echo "2 failed"; echo "exit 1" >&2; exit 1; fi ;;
*) echo "$*" >> package.json ;;
esac"#;

    fn repository(configuration: &str) -> Repository {
        Repository::new()
            .with(".github/dependabot.yml", configuration)
            .with("package.json", "{}\n")
            .committed()
    }

    fn retry(made: &Repository) -> Ran {
        let manager = stand_in("pnpm", PACKAGE_MANAGER);
        fs::copy(manager.path().join("pnpm"), manager.path().join("npm")).unwrap();
        xtask(
            made.path(),
            &["retry-deferred"],
            &[("PATH", &path_with(&manager))],
        )
    }

    #[test]
    fn each_upgrade_is_tried_alone_and_the_files_are_as_before() {
        let made = repository(
            "- dependency-name: jsdom\n- dependency-name: vitest\n- dependency-name: typescript\n",
        );
        let Ran { code, out, err } = retry(&made);
        assert_eq!((code, err.as_str()), (Some(0), ""));
        let rows: Vec<_> = out.lines().filter(|line| line.starts_with("| `")).collect();
        assert!(rows[0].starts_with("| `jsdom` | 30.0.1 | still blocked | "));
        assert!(rows[1].starts_with("| `vitest` | 5.0.2 | **adoptable** | "));
        assert!(rows[2].starts_with("| `typescript` | ? | unknown | "));
        assert_eq!(rows.len(), 3);
        assert!(out.contains("\n```\n2 failed\nexit 1\n```\n"), "{out}");

        let read = |file| fs::read_to_string(made.path().join(file)).unwrap();
        assert_eq!(read("deferred-report.md"), out);
        assert_eq!(read("package.json"), "{}\n");
    }

    #[test]
    fn work_that_is_not_committed_is_not_thrown_away() {
        let made = repository("- dependency-name: vitest\n");
        fs::write(made.path().join("package.json"), "{ \"mine\": true }\n").unwrap();
        let ran = retry(&made);
        assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
        assert_eq!(
            ran.err,
            "retry-deferred could not run: there are changes that are not committed, and this would \
             throw them away\n"
        );
        let kept = fs::read_to_string(made.path().join("package.json")).unwrap();
        assert_eq!(kept, "{ \"mine\": true }\n");
    }

    #[test]
    fn a_configuration_it_cannot_follow_is_no_empty_report() {
        let ran = retry(&repository("- dependency-name: made-up\n"));
        assert_eq!(ran.code, Some(1));
        let why = "retry-deferred: Deferred dependency has no revisit gate: made-up\n";
        assert_eq!((ran.out.as_str(), ran.err.as_str()), ("", why));

        let ran = retry(&Repository::new());
        assert_eq!(ran.code, Some(2));
        let why = "retry-deferred could not run: .github/dependabot.yml: No such file";
        assert!(ran.err.starts_with(why), "{}", ran.err);
    }

    #[test]
    fn a_program_that_does_not_start_is_named_in_the_report() {
        let made = repository("- dependency-name: vitest\n");
        let manager = stand_in("npm", "echo 5.0.2");
        let git = manager.path().join("git");
        let real = String::from_utf8(
            std::process::Command::new("sh")
                .args(["-c", "command -v git"])
                .output()
                .unwrap()
                .stdout,
        );
        std::os::unix::fs::symlink(real.unwrap().trim(), git).unwrap();
        // Nothing but these two and what a shell needs is on the path.
        let path = format!("{}:/bin", manager.path().display());
        let ran = xtask(made.path(), &["retry-deferred"], &[("PATH", &path)]);
        assert_eq!(ran.code, Some(0), "{}", ran.err);
        assert!(
            ran.out.contains("\n```\npnpm did not start: No such file"),
            "{}",
            ran.out
        );
    }
}
