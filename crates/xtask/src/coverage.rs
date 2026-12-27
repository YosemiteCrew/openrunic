//! Every crate is tested, each by itself.
//!
//! One number for the whole repository hides the crate that nobody tests behind twenty that are tested
//! well. So all the tests run once, and then every crate has to reach the bar alone: for its lines, for
//! its functions and for its regions. A region is a piece of code that always runs as a whole. That is
//! finer than a line, and the only place where half a condition shows that was never the case.
//!
//! What a report leaves out is worse than a bad number, because nothing says so. A file with a function
//! in it that no test was built with is a finding here.
//!
//! SonarQube Cloud gets the lines of the same run, in a file for each of its projects.

use crate::{Failure, blobs};
use regex::Regex;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt::{self, Display, Formatter};
use std::io::ErrorKind;
use std::path::Path;
use std::process::Command;
use std::{fs, io};

/// The least share that has to be covered, in percent.
const BAR: u64 = 95;

/// Where the reports go, from the root.
const FOLDER: &str = "target/coverage";

/// The one place that is not held to the bar. Only a build for a browser has it, so no test can call it
/// here.
const LEFT_OUT: &str = "crates/client/src/browser/";

/// How much there is of something, and how much of it a test ran.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
struct Share {
    count: u64,
    covered: u64,
}

impl Share {
    fn is_enough(self) -> bool {
        self.count > 0 && self.covered * 100 >= self.count * BAR
    }
}

impl Display for Share {
    /// In percent. Cut off and not rounded, or 94.996 would be told as 95.00 and refused.
    fn fmt(&self, form: &mut Formatter<'_>) -> fmt::Result {
        let hundredths = (self.covered * 10_000).checked_div(self.count);
        let hundredths = hundredths.unwrap_or_default();
        write!(form, "{}.{:02}%", hundredths / 100, hundredths % 100)
    }
}

/// The numbers of a file, or of a crate.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
struct Numbers {
    lines: Share,
    functions: Share,
    regions: Share,
}

impl Numbers {
    fn each(&self) -> [(&'static str, Share); 3] {
        [
            ("lines", self.lines),
            ("functions", self.functions),
            ("regions", self.regions),
        ]
    }

    fn add(&mut self, other: &Self) {
        for (sum, share) in [
            (&mut self.lines, other.lines),
            (&mut self.functions, other.functions),
            (&mut self.regions, other.regions),
        ] {
            sum.count += share.count;
            sum.covered += share.covered;
        }
    }
}

/// What `cargo llvm-cov --json --summary-only` writes.
#[derive(Deserialize)]
struct Report {
    data: Vec<Export>,
}

#[derive(Deserialize)]
struct Export {
    files: Vec<File>,
}

#[derive(Deserialize)]
struct File {
    filename: String,
    summary: Numbers,
}

/// Runs every test, holds each crate to the bar, and writes what SonarQube Cloud reads.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let could_not = |what: &str, why: &dyn Display| Failure::CouldNotRun(format!("{what}: {why}"));
    // A report of an earlier run would be taken for one of this.
    let folder = root.join(FOLDER);
    match fs::remove_dir_all(&folder) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            return Err(could_not(FOLDER, &error));
        }
        _ => fs::create_dir_all(&folder).map_err(|error| could_not(FOLDER, &error))?,
    }
    let tests = "--workspace --locked --no-fail-fast --json --summary-only";
    let summary = measured(root, tests, "summary.json")?;
    let lines = measured(root, "report --lcov", "lines.lcov")?;

    let report: Report =
        serde_json::from_str(&summary).map_err(|error| could_not("summary.json", &error))?;
    let mut files = BTreeMap::new();
    for file in report.data.into_iter().flat_map(|export| export.files) {
        files.insert(from_root(root, &file.filename)?, file.summary);
    }
    let projects = lines_by_project(root, &lines)?;
    if files.is_empty() || projects.is_empty() {
        let why = "the report has no file in it, so no test ran or nothing was counted.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    for (project, lines) in projects {
        let file = folder.join(format!("{project}.lcov"));
        fs::write(file, lines).map_err(|error| could_not(project, &error))?;
    }
    judge(root, &files)
}

/// Has `cargo llvm-cov` write a report, and reads it.
fn measured(root: &Path, arguments: &str, name: &str) -> Result<String, Failure> {
    let place = root.join(FOLDER).join(name);
    let run = || -> io::Result<_> {
        let mut cargo = Command::new("cargo");
        cargo.current_dir(root).arg("llvm-cov");
        cargo.args(arguments.split(' '));
        if cargo.arg("--output-path").arg(&place).status()?.success() {
            return fs::read_to_string(&place);
        }
        Err(io::Error::other("it did not succeed, and says why above"))
    };
    run().map_err(|error| Failure::CouldNotRun(format!("cargo llvm-cov {arguments}: {error}")))
}

/// The path of a file from the root.
///
/// One that is not there comes from another checkout, and what the report says about it has nothing to
/// do with this one. SonarQube Cloud would leave it out without a word.
fn from_root(root: &Path, file: &str) -> Result<String, Failure> {
    let refused = |why| Failure::CouldNotRun(format!("the report has {file}, which {why}"));
    let path = Path::new(file).strip_prefix(root).ok();
    let path = path.and_then(Path::to_str).map(str::to_owned);
    match path {
        Some(path) if crate_of(&path).is_some() => {
            if root.join(&path).is_file() {
                Ok(path)
            } else {
                Err(refused("is not there"))
            }
        }
        // Tests are not code that needs a test, and would lift every number.
        _ => Err(refused("is not the source of a crate here")),
    }
}

/// The crate whose source a file belongs to.
fn crate_of(path: &str) -> Option<&str> {
    let (name, rest) = path.strip_prefix("crates/")?.split_once('/')?;
    rest.starts_with("src/").then_some(name)
}

/// The project of SonarQube Cloud that a crate is in. `sonar-project.properties` of each says the same.
fn project_of(name: &str) -> &'static str {
    match name.split('-').next() {
        Some("web") => "web",
        Some("portal") => "portal",
        _ => "api",
    }
}

/// Which lines were run and how often, for each project, from a report of all of them.
fn lines_by_project(root: &Path, report: &str) -> Result<BTreeMap<&'static str, String>, Failure> {
    let mut projects = BTreeMap::new();
    let mut lines = &mut String::new();
    for entry in report.lines() {
        let (kind, value) = entry.split_once(':').unwrap_or((entry, ""));
        match kind {
            "SF" => {
                let path = from_root(root, value)?;
                let project = project_of(crate_of(&path).unwrap_or_default());
                lines = projects.entry(project).or_insert_with(String::new);
                *lines += &format!("SF:{path}\n");
            }
            "DA" => {
                let (line, times) = value.split_once(',').unwrap_or_default();
                let times: u64 = times.parse().map_err(|_| {
                    Failure::CouldNotRun(format!("the report has a line that is none: {entry}"))
                })?;
                // It is read into 32 bits, and a line that ran more often would count as not run.
                let times = times.min(i32::MAX.unsigned_abs().into());
                *lines += &format!("DA:{line},{times}\n");
            }
            "end_of_record" => *lines += "end_of_record\n",
            _ => {}
        }
    }
    Ok(projects)
}

/// Holds every crate to the bar, and says which files nothing was measured of.
fn judge(root: &Path, files: &BTreeMap<String, Numbers>) -> Result<(), Failure> {
    let mut crates: BTreeMap<_, Numbers> = BTreeMap::new();
    for (path, numbers) in files {
        let name = crate_of(path).unwrap_or_default();
        crates.entry(name).or_default().add(numbers);
    }
    let mut problems = Vec::new();
    println!("coverage of each crate, by lines, functions and regions:");
    for (name, numbers) in &crates {
        let [lines, functions, regions] = numbers.each().map(|(_, share)| share.to_string());
        println!("  {name:<20} {lines:>8} {functions:>8} {regions:>8}");
        for (what, share) in numbers.each() {
            if !share.is_enough() {
                problems.push(format!("{name} has {share} of its {what} covered"));
            }
        }
    }

    let sources: Vec<_> = blobs::tracked(root)?
        .into_iter()
        .filter(|file| file.path.ends_with(".rs"))
        .filter(|file| crate_of(&file.path).is_some() && !file.path.starts_with(LEFT_OUT))
        .collect();
    // With its body. A trait can name a function without one, and there is nothing of that to run. The
    // `;` that ends such a line is not the one inside the type of an array.
    let function = r"(?m)^ *(?:pub(?:\([^)]*\))? )?(?:const |async )*fn \w(?:[^{;]|;[^\n])*\{";
    let function = Regex::new(function)?;
    for (file, text) in sources.iter().zip(blobs::texts(root, &sources)?) {
        let has_function = text.is_some_and(|text| function.is_match(&text));
        if has_function && !files.contains_key(&file.path) {
            problems.push(format!("no test was built with {}", file.path));
        }
    }
    println!(
        "  {LEFT_OUT} is not held to the bar, because only a build for a browser has it. \
         The tests of crates/client-files drive it there."
    );
    if problems.is_empty() {
        println!("coverage: every crate has at least {BAR}% of each.");
        return Ok(());
    }
    Err(Failure::Found(format!(
        "coverage: every crate needs {BAR}% of its lines, functions and regions covered:\n  {}\n\
         `cargo llvm-cov --package openrunic-<crate> --show-missing-lines` lists the lines.",
        problems.join("\n  ")
    )))
}
