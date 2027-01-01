//! Running tests, and leaving behind what came of them.

use crate::browser::Browser;
use crate::page::Page;
use crate::told::{list, word};
use crate::{Failure, Situation};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// What a test does, with a page that nobody has used yet.
type Steps<'a> = Box<dyn Fn(&mut Page<'_>) -> Result<(), Failure> + 'a>;

/// One test: what somebody does, and what they see.
pub struct Test<'a> {
    name: String,
    steps: Steps<'a>,
}

impl<'a> Test<'a> {
    /// A test with its name, which is a sentence.
    pub fn new(
        name: impl Into<String>,
        steps: impl Fn(&mut Page<'_>) -> Result<(), Failure> + 'a,
    ) -> Self {
        Self {
            name: name.into(),
            steps: Box::new(steps),
        }
    }

    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Tests about one thing, and who does them on what.
pub struct Suite<'a> {
    /// What they are about, such as `clinical-day`.
    pub name: String,
    /// On what, such as `phone-375`. The same tests can be there for several.
    pub project: String,
    /// Who looks at the pages.
    pub situation: Situation,
    /// The tests, in the order they are run.
    pub tests: Vec<Test<'a>>,
}

impl Suite<'_> {
    /// The project, the suite and the test, for each test in it.
    fn names(&self) -> impl Iterator<Item = [&str; 3]> {
        let tests = self.tests.iter();
        tests.map(|test| [self.project.as_str(), &self.name, &test.name])
    }
}

/// How tests are run.
pub struct Run {
    /// The folder for the report and for what a failure leaves behind.
    pub results: PathBuf,
    /// How often a test is tried before it has failed.
    pub attempts: u32,
    /// Whether a failure is also said in the way GitHub shows beside a change.
    pub annotates: bool,
    /// What the servers were started with and nobody else may see: names and values.
    pub private: Vec<(String, String)>,
}

/// The file that says what was run.
const REPORT: &str = "report.json";

/// What came of one test.
struct Outcome {
    /// `passed`, `passed after a failure`, `failed` or `not tried`.
    came_to: &'static str,
    /// Why each attempt failed that did, or why it was not tried.
    why: Vec<String>,
    /// What was checked besides the steps.
    notes: Vec<Value>,
}

impl Run {
    /// Runs every test, one after the other, and leaves a report. Fails if a test did, or if what is
    /// left does not say what was run.
    pub fn all(&self, browser: &mut Browser, suites: &[Suite<'_>]) -> Result<(), Failure> {
        self.empty()?;
        let mut reports = Vec::new();
        let mut failed = Vec::new();
        let mut stopped = Ok(());
        let tests = suites
            .iter()
            .flat_map(|suite| suite.tests.iter().map(move |test| (suite, test)));
        for (suite, test) in tests {
            let started = Instant::now();
            let Outcome {
                came_to,
                why,
                notes,
            } = match self.one(browser, suite, test) {
                Ok(outcome) => outcome,
                Err(failure) => {
                    stopped = Err(failure);
                    break;
                }
            };
            let seconds = started.elapsed().as_secs_f64();
            let name = format!("{} {}: {}", suite.project, suite.name, test.name);
            println!("{came_to:>9}  {name} ({seconds:.1} s)");
            reports.push(json!({
                "project": suite.project,
                "suite": suite.name,
                "test": test.name,
                "outcome": came_to,
                "seconds": seconds,
                "why": why,
                "accessibility": notes,
            }));
            match came_to {
                "failed" => failed.push((name, why.join("\n\n"))),
                "not tried" => println!("           {}", why.join("\n\n")),
                _ => {}
            }
        }
        for (name, why) in &failed {
            println!("\nFAILED {name}\n\n{why}");
            if self.annotates {
                println!("::error title={}::{}", escaped(name), escaped(why));
            }
        }
        self.write(REPORT, format!("{:#}\n", json!({ "tests": reports })))?;
        stopped?;
        let report = fs::read_to_string(self.results.join(REPORT));
        let planned: Vec<[&str; 3]> = suites.iter().flat_map(Suite::names).collect();
        println!("\n{}", summary(&report.unwrap_or_default(), &planned)?);
        match failed.len() {
            0 => Ok(()),
            some => Err(Failure::Found(format!(
                "{some} of {} tests failed. What they left behind is in {}",
                reports.len(),
                self.results.display()
            ))),
        }
    }

    fn one(
        &self,
        browser: &mut Browser,
        suite: &Suite<'_>,
        test: &Test<'_>,
    ) -> Result<Outcome, Failure> {
        let mut failures = Vec::new();
        let mut notes = Vec::new();
        for attempt in 1..=self.attempts {
            let mut page = browser.open(&suite.situation)?;
            let went = (test.steps)(&mut page);
            let failure = match (went, page.is_well()) {
                // What else went wrong on the page is told with a failure: it is often the reason.
                (Err(Failure::Found(what)), Err(Failure::Found(also))) => Err(Failure::Found(
                    format!("{what}\n\nWhat else went wrong:\n\n{also}"),
                )),
                // What this computer cannot do is no excuse for what went wrong on the way there.
                (Ok(()) | Err(Failure::NotHere(_)), Err(wrong)) => Err(wrong),
                (went, _) => went,
            };
            notes = page.take_notes();
            let failure = match failure {
                Ok(()) => {
                    let came_to = match failures.is_empty() {
                        true => "passed",
                        false => "passed after a failure",
                    };
                    return Ok(Outcome {
                        came_to,
                        why: failures,
                        notes,
                    });
                }
                Err(Failure::NotHere(why)) => {
                    return Ok(Outcome {
                        came_to: "not tried",
                        why: vec![why],
                        notes,
                    });
                }
                Err(Failure::Found(what)) => what,
                Err(could_not) => return Err(could_not),
            };
            let place = [&suite.project, &suite.name, &test.name];
            let place = place.iter().map(|name| plain(name)).collect::<PathBuf>();
            let place = place.join(format!("attempt-{attempt}"));
            for (name, bytes) in page.evidence(&failure) {
                self.write(place.join(name), bytes)?;
            }
            let place = self.results.join(place);
            failures.push(format!(
                "{failure}\n\nWhat it looked like is in {}",
                place.display()
            ));
        }
        Ok(Outcome {
            came_to: "failed",
            why: failures,
            notes,
        })
    }

    /// Fails if anything in the folder holds what is private. The folder is published and read by people
    /// who were not there, so such a run must not be.
    pub fn keeps_what_is_private(&self) -> Result<(), Failure> {
        for file in files(&self.results).map_err(|error| self.cannot_be_used(&error))? {
            let bytes = fs::read(&file).map_err(|error| self.cannot_be_used(&error))?;
            let holds = String::from_utf8_lossy(&bytes);
            let mut private = self.private.iter();
            if let Some((name, _)) = private.find(|(_, value)| holds.contains(value)) {
                return Err(Failure::Found(format!(
                    "{} holds the value of {name}, and the folder it is in is published",
                    file.display()
                )));
            }
        }
        Ok(())
    }

    /// Removes what an earlier run left, because it would be taken for a part of this one.
    fn empty(&self) -> Result<(), Failure> {
        match fs::remove_dir_all(&self.results) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                Err(self.cannot_be_used(&error))
            }
            _ => Ok(()),
        }
    }

    /// Writes a file into the folder with the results.
    pub fn write(&self, name: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> Result<(), Failure> {
        let file = self.results.join(name);
        fs::create_dir_all(file.parent().unwrap_or(&self.results))
            .and_then(|()| fs::write(&file, bytes))
            .map_err(|error| self.cannot_be_used(&error))
    }

    fn cannot_be_used(&self, error: &io::Error) -> Failure {
        let place = self.results.display();
        Failure::CouldNotRun(format!("the folder {place} cannot be used: {error}"))
    }
}

/// What a report says was run, given the project, the suite and the name of each test that was to be.
///
/// It fails for a report that cannot be read, that names nothing, or that misses a test. Without that, a
/// run that found nothing to do would look like one in which nothing was wrong.
pub fn summary(report: &str, planned: &[[&str; 3]]) -> Result<String, Failure> {
    let report: Value = serde_json::from_str(report).map_err(|error| {
        Failure::Found(format!(
            "there is no report that can be read, so this run does not count: {error}"
        ))
    })?;
    let tests: Vec<[&str; 3]> = list(&report, "/tests")
        .iter()
        .map(|test| ["/project", "/suite", "/test"].map(|key| word(test, key)))
        .collect();
    let missing: Vec<String> = planned
        .iter()
        .filter(|test| !tests.contains(test))
        .map(|test| format!("  {}", test.join(" ")))
        .collect();
    if !missing.is_empty() {
        return Err(Failure::Found(format!(
            "the report does not name everything that was to be run:\n{}",
            missing.join("\n")
        )));
    }
    let projects: BTreeSet<&str> = tests.iter().map(|[project, ..]| *project).collect();
    let suites: BTreeSet<&str> = tests.iter().map(|[_, suite, _]| *suite).collect();
    let is_blank = tests.iter().flatten().any(|name| name.is_empty());
    if tests.is_empty() || is_blank {
        return Err(Failure::Found(
            "the report does not name a project, a suite and a test for what was run, so nobody can \
             tell what this run was about"
                .to_owned(),
        ));
    }
    let listed = |names: BTreeSet<&str>| names.into_iter().collect::<Vec<_>>().join(", ");
    Ok(format!(
        "{} tests in {} projects and {} suites\n  projects: {}\n  suites:   {}",
        tests.len(),
        projects.len(),
        suites.len(),
        listed(projects),
        listed(suites)
    ))
}

/// Every file in a folder and the folders in it.
fn files(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut all = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        match path.is_dir() {
            true => all.extend(files(&path)?),
            false => all.push(path),
        }
    }
    Ok(all)
}

/// A name a file can have.
fn plain(name: &str) -> String {
    let letters = name.chars().map(|letter| match letter.is_alphanumeric() {
        true => letter,
        false => '-',
    });
    letters.collect()
}

/// A text as GitHub reads it in a line of the log.
fn escaped(text: &str) -> String {
    text.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}
