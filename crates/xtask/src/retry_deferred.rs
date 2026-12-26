//! `retry-deferred`: whether an upgrade that is held back works by now.
//!
//! `.github/dependabot.yml` holds back several major versions, each with a reason and a condition for
//! looking again. That is the honest way to carry an upgrade that does not work yet. It is also how a
//! repository stops upgrading without anybody deciding it: the cause goes away elsewhere, nobody
//! notices, and a temporary hold lasts for years. So this answers those conditions in the only way
//! that means anything. It installs the newest version and runs the gate that failed.
//!
//! What comes of it is a report, and neither a pull request nor a change to the list. A gate that
//! passes says that an upgrade is worth attempting and not that it is safe. One that still fails is
//! what everybody expects, so it is no failure of this task: a job that is red every month teaches
//! people to look past it.

use crate::Failure;
use crate::repo::git;
use std::path::Path;
use std::process::Command;
use std::{fs, iter};

const CONFIGURATION: &str = ".github/dependabot.yml";
const REPORT: &str = "deferred-report.md";

/// How much of what a failing program printed goes into the report. The end says what broke.
const LAST_LINES: usize = 12;

/// An upgrade that is held back, and what has to work before it can be taken.
#[derive(Debug, PartialEq)]
pub struct Deferred {
    /// The package.
    pub name: &'static str,
    /// The packages that have to move together with it.
    pub also: &'static [&'static str],
    /// Why it is held back.
    pub reason: &'static str,
    /// The script that failed with it. There is none when it is not waiting for a change elsewhere,
    /// and then it is listed so that the report shows everything that is held back.
    pub gate: Option<&'static str>,
}

/// Every upgrade that is held back or was, with what would have to work.
///
/// This is not worked out from what Dependabot is told, because that says only what not to offer.
pub const DEFERRED: [Deferred; 6] = [
    Deferred {
        name: "eslint",
        also: &["@eslint/js"],
        reason: "eslint-plugin-react peers at ^9.7 and throws on ESLint 10",
        gate: Some("lint"),
    },
    Deferred {
        name: "vite",
        also: &["@vitejs/plugin-react"],
        reason: "Rolldown, which Vite 8 uses, could not parse the TSX test files",
        gate: Some("test"),
    },
    Deferred {
        name: "jsdom",
        also: &[],
        reason: "jsdom 30 dropped the separator between adjacent children in accessible names",
        gate: Some("test"),
    },
    Deferred {
        name: "@types/node",
        also: &[],
        reason: "pinned to the Node version this project runs and CI tests",
        gate: None,
    },
    Deferred {
        name: "vitest",
        also: &[
            "@vitest/browser",
            "@vitest/browser-playwright",
            "@vitest/coverage-istanbul",
            "@vitest/coverage-v8",
        ],
        reason: "the DOM matchers do not support Vitest 5 and the web rejection tests change on it",
        gate: Some("test"),
    },
    Deferred {
        name: "typescript",
        also: &[],
        reason: "typescript-eslint peers below 7; TS 7 has no JS compiler API until 7.1",
        gate: Some("type-check"),
    },
];

impl Deferred {
    fn packages(&self) -> impl Iterator<Item = &'static str> {
        iter::once(self.name).chain(self.also.iter().copied())
    }
}

/// The packages that Dependabot is told to hold back.
pub fn held(configuration: &str) -> Vec<&str> {
    let names = configuration.lines().filter_map(|line| {
        let entry = line.trim_start().trim_start_matches('-').trim_start();
        entry.strip_prefix("dependency-name:")
    });
    names
        .map(|name| name.split('#').next().unwrap_or_default())
        .map(|name| name.trim().trim_matches(['\'', '"']))
        .collect()
}

/// The upgrades that Dependabot is still told to hold back.
///
/// One that it offers again was taken, and trying it here would report it as waiting. One that it
/// holds back without anybody having said here what would have to work is refused.
pub fn still_held(configuration: &str) -> Result<Vec<&'static Deferred>, Failure> {
    let held = held(configuration);
    let is_known = |name: &&str| {
        DEFERRED
            .iter()
            .any(|one| one.packages().any(|known| known == *name))
    };
    let unknown: Vec<_> = held
        .iter()
        .copied()
        .filter(|name| !is_known(name))
        .collect();
    if !unknown.is_empty() {
        return Err(Failure::Found(format!(
            "retry-deferred: Deferred dependency has no revisit gate: {}",
            unknown.join(", ")
        )));
    }
    let is_held = |one: &&Deferred| one.packages().any(|name| held.contains(&name));
    Ok(DEFERRED.iter().filter(is_held).collect())
}

/// What came of trying an upgrade.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// The script that failed passes.
    Adoptable,
    /// Something still fails, and this is the end of what it said. It may be what the upgrade is held
    /// back for or something new, and a reader has to be able to tell which.
    Blocked(String),
    /// Nothing was tried, because no change elsewhere decides this one.
    ByPolicy,
    /// The registry did not say which version is the newest.
    Unknown,
}

/// An upgrade that was tried.
#[derive(Debug, PartialEq)]
pub struct Attempt {
    /// Which one.
    pub upgrade: &'static Deferred,
    /// The newest version there is, or a question mark.
    pub latest: String,
    /// What came of it.
    pub outcome: Outcome,
}

/// Tries an upgrade. `start` starts a program with these arguments and gives what it printed, whether
/// it ended well or not.
pub fn attempt(
    upgrade: &'static Deferred,
    start: impl Fn(&str, &[&str]) -> Result<String, String>,
) -> Attempt {
    let of = |latest: &str, outcome| Attempt {
        upgrade,
        latest: latest.trim().to_owned(),
        outcome,
    };
    let Ok(latest) = start("npm", &["view", upgrade.name, "version"]) else {
        return of("?", Outcome::Unknown);
    };
    let Some(gate) = upgrade.gate else {
        return of(&latest, Outcome::ByPolicy);
    };
    let install = || {
        for name in upgrade.packages() {
            // Every workspace that has the package moves at once. A major version in one and not in
            // its neighbours is no upgrade, and what fails then does not name the package.
            start(
                "pnpm",
                &["--recursive", "update", &format!("{name}@latest")],
            )?;
        }
        start("pnpm", &["install", "--no-frozen-lockfile"])?;
        start("pnpm", &["run", gate])
    };
    let outcome = match install() {
        Ok(_) => Outcome::Adoptable,
        Err(printed) => Outcome::Blocked(end(&printed)),
    };
    // Nobody has decided to take the upgrade, so it does not stay.
    if let Err(why) = start("git", &["checkout", "--", "."]) {
        eprintln!(
            "retry-deferred: {} is still in the files: {why}",
            upgrade.name
        );
    }
    of(&latest, outcome)
}

fn end(printed: &str) -> String {
    let lines: Vec<_> = printed
        .split('\n')
        .filter(|line| !line.is_empty())
        .collect();
    let (_, last) = lines.split_at(lines.len().saturating_sub(LAST_LINES));
    last.join("\n")
}

/// What to tell people, in Markdown.
pub fn report(attempts: &[Attempt]) -> String {
    let mut report = "\
## Deferred major upgrades

Each of these is held in `.github/dependabot.yml` with a reason and a revisit
condition. This report evaluates those conditions by installing the newest
version and running the gate that failed, so a revisit condition is something
that gets answered rather than something that gets written down.

A green row is evidence that an upgrade is worth attempting - not that it is
safe. Read the changelog of a major before taking it.

| Package | Latest | Status | Held because |
| --- | --- | --- | --- |
"
    .to_owned();
    for Attempt {
        upgrade: Deferred { name, reason, .. },
        latest,
        outcome,
    } in attempts
    {
        let status = match outcome {
            Outcome::Adoptable => "**adoptable**",
            Outcome::Blocked(_) => "still blocked",
            Outcome::ByPolicy => "held by policy",
            Outcome::Unknown => "unknown",
        };
        report += &format!("| `{name}` | {latest} | {status} | {reason} |\n");
    }
    for Attempt {
        upgrade, outcome, ..
    } in attempts
    {
        if let Outcome::Blocked(why) = outcome {
            report += &format!(
                "
<details><summary><code>{}</code> still fails</summary>

Compare this against the reason recorded in `dependabot.yml`: the same failure
means the block still holds, a different one means the entry needs rewriting.

```
{why}
```

</details>
",
                upgrade.name
            );
        }
    }
    let adoptable = attempts
        .iter()
        .filter(|one| one.outcome == Outcome::Adoptable);
    let adoptable: Vec<_> = adoptable
        .map(|one| format!("`{}`", one.upgrade.name))
        .collect();
    let count = adoptable.len();
    if count > 0 {
        let (ending, them) = if count == 1 {
            ("", "it")
        } else {
            ("s", "them")
        };
        report += &format!(
            "\n**{count} upgrade{ending} now pass the gate that was blocking {them}:** {}. Remove the \
             matching `ignore` entry to let Dependabot offer {them} again.\n",
            adoptable.join(", ")
        );
    }
    report
}

/// The task. It writes the report to `deferred-report.md` and prints it.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let failed = |file: &str, error| Failure::CouldNotRun(format!("{file}: {error}"));
    let configuration = fs::read_to_string(root.join(CONFIGURATION))
        .map_err(|error| failed(CONFIGURATION, error))?;
    let upgrades = still_held(&configuration)?;
    // Every attempt ends with throwing away whatever has changed, and that would take the work of
    // whoever starts this with it.
    if !git(root, &["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
        let why = "there are changes that are not committed, and this would throw them away";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    let start = |program: &str, arguments: &[&str]| start(root, program, arguments);
    let attempts: Vec<_> = upgrades
        .into_iter()
        .map(|one| attempt(one, start))
        .collect();
    let report = report(&attempts);
    fs::write(root.join(REPORT), &report).map_err(|error| failed(REPORT, error))?;
    print!("{report}");
    Ok(())
}

fn start(root: &Path, program: &str, arguments: &[&str]) -> Result<String, String> {
    let started = Command::new(program)
        .current_dir(root)
        .args(arguments)
        .output();
    let ended = started.map_err(|error| format!("{program} did not start: {error}"))?;
    let printed = String::from_utf8_lossy(&ended.stdout);
    if ended.status.success() {
        return Ok(printed.into_owned());
    }
    Err(format!(
        "{printed}\n{}",
        String::from_utf8_lossy(&ended.stderr)
    ))
}
