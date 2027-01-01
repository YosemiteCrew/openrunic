//! Every crate is tested, each by itself.
//!
//! One number for the whole repository hides the crate that nobody tests behind twenty that are tested
//! well. So all the tests run once, and then every crate has to reach the bar alone: for its lines, for
//! its functions and for its regions. A region is a piece of code that always runs as a whole. That is
//! finer than a line, and the only place where half a condition shows that was never the case.
//!
//! What a report leaves out is worse than a bad number, because nothing says so. A file with a function
//! in it that no test was built with is a finding here, and so is a file with tests that nothing builds.
//! What it counts too much is no better: tests beside the code they test would be code that is covered.
//!
//! The program that runs in a browser is measured there. The tests of `crates/client-files` open their pages with one
//! that counts, and write down what each page has counted. That makes a report of its own, for the files that no build
//! for this computer has.
//!
//! SonarQube Cloud gets the lines of the same run, in a file for each of its projects.

use crate::{Failure, blobs, sonar_settings};
use openrunic_ci::program;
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

/// What only a build for a browser has.
const IN_A_BROWSER: &str = "crates/client/src/browser";

/// Where the pages of the tests say what they have counted. The program that counts is beside it, with the same name.
/// `crates/client-files` builds one when this variable is set, and finds the folder in it.
const COUNTS: (&str, &str) = ("OPENRUNIC_CLIENT_COUNTS", "target/coverage/client");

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
        _ => fs::create_dir_all(root.join(COUNTS.1)).map_err(|error| could_not(FOLDER, &error))?,
    }
    let tests = "--workspace --locked --no-fail-fast --json --summary-only";
    let summary = measured(root, tests, "summary.json")?;
    let lines = measured(root, "report --lcov", "lines.lcov")?;
    let [of_the_pages, lines_of_the_pages] = measured_in_a_browser(root)?;

    let mut files = BTreeMap::new();
    for (name, summary) in [("summary.json", summary), (IN_A_BROWSER, of_the_pages)] {
        let report: Report =
            serde_json::from_str(&summary).map_err(|error| could_not(name, &error))?;
        for file in report.data.into_iter().flat_map(|export| export.files) {
            files.insert(from_root(root, &file.filename)?, file.summary);
        }
    }
    // The first of the two ends without a line break.
    let projects = lines_by_project(root, &[lines, lines_of_the_pages].join("\n"))?;
    if files.is_empty() || projects.is_empty() {
        let why = "the report has no file in it, so no test ran or nothing was counted.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    // The job that hands these over runs nothing of ours. It would not notice that one is missing.
    for project in sonar_settings::PROJECTS {
        let is_scanned = root.join(sonar_settings::place(project)).exists();
        if is_scanned && !projects.contains_key(project) {
            let why = format!("the report has no file of the project {project} in it.");
            return Err(Failure::CouldNotRun(why));
        }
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
        cargo.env(COUNTS.0, root.join(COUNTS.1));
        if cargo.arg("--output-path").arg(&place).status()?.success() {
            return fs::read_to_string(&place);
        }
        Err(io::Error::other("it did not succeed, and says why above"))
    };
    run().map_err(|error| Failure::CouldNotRun(format!("cargo llvm-cov {arguments}: {error}")))
}

/// Puts together what the pages of the tests have counted, and gives the same two reports about it.
///
/// Only the tools that come with the compiler are sure to read what it has made. They fail when no page has counted
/// anything.
fn measured_in_a_browser(root: &Path) -> Result<[String; 2], Failure> {
    let run = |program: &Path, arguments: &[&str], places: &[&Path]| {
        let mut command = Command::new(program);
        command.current_dir(root).args(arguments).args(places);
        program::said(&mut command)
    };
    let libraries = run(Path::new("rustc"), &["--print", "target-libdir"], &[])?;
    let tool = |name: &str| Path::new(libraries.trim()).with_file_name("bin").join(name);

    let counts = root.join(COUNTS.1);
    let (all, counting) = (
        counts.with_extension("profdata"),
        counts.with_extension("wasm"),
    );
    run(
        &tool("llvm-profdata"),
        &["merge", "-sparse", "-o"],
        &[&all, &counts],
    )?;
    let report = |form: &str| {
        let places = [&*all, &*counting, &*root.join(IN_A_BROWSER)];
        run(
            &tool("llvm-cov"),
            &["export", form, "-instr-profile"],
            &places,
        )
    };
    Ok([report("-summary-only")?, report("-format=lcov")?])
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

    problems.extend(unmeasured(root, files)?);
    if problems.is_empty() {
        println!("coverage: every crate has at least {BAR}% of each.");
        return Ok(());
    }
    Err(Failure::Found(format!(
        "coverage: every crate needs {BAR}% of its lines, functions and regions covered:\n  {}\n\
         `cargo llvm-cov --package openrunic-<crate> --show-missing-lines` lists the lines, and \
         crates/client-files/README.md says how to see those that run in a browser.",
        problems.join("\n  ")
    )))
}

/// What is wrong with the files themselves, which no report says.
fn unmeasured(root: &Path, files: &BTreeMap<String, Numbers>) -> Result<Vec<String>, Failure> {
    let is_read = |path: &str| path.ends_with(".rs") || path.ends_with("/Cargo.toml");
    let tracked: Vec<_> = blobs::tracked(root)?
        .into_iter()
        .filter(|file| file.path.starts_with("crates/") && is_read(&file.path))
        .collect();
    let texts = blobs::texts(root, &tracked)?
        .into_iter()
        .map(Option::unwrap_or_default);
    let texts: BTreeMap<_, _> = tracked
        .iter()
        .map(|file| file.path.as_str())
        .zip(texts)
        .collect();

    // With its body. A trait can name a function without one, and there is nothing of that to run. The
    // `;` that ends such a line is not the one inside the type of an array.
    let function = r"(?m)^ *(?:pub(?:\([^)]*\))? )?(?:const |async )*fn \w(?:[^{;]|;[^\n])*\{";
    let function = Regex::new(function)?;
    let tests_inside =
        r"(?m)^ *#\[cfg\(test\)\]\n(?: *#\[.*\]\n)* *(?:pub(?:\([^)]*\))? )?mod \w+ \{";
    let tests_inside = Regex::new(tests_inside)?;
    let module = Regex::new(r"(?m)^ *(?:pub(?:\([^)]*\))? )?mod (\w+);")?;

    let mut problems = Vec::new();
    for (path, text) in &texts {
        if has_tests(path) {
            if !is_built(path, &texts, &module) {
                problems.push(format!(
                    "no `mod` line leads to {path}, so nothing builds it"
                ));
            }
        } else if crate_of(path).is_some() {
            if tests_inside.is_match(text) {
                problems.push(format!(
                    "{path} has tests in it, which would count as code that is covered: they need a file \
                     of their own"
                ));
            }
            if function.is_match(text) && !files.contains_key(*path) {
                problems.push(format!("no test was built with {path}"));
            }
        }
    }
    Ok(problems)
}

/// Whether a file has tests in it and nothing else, by its name. The report leaves out the same ones.
fn has_tests(path: &str) -> bool {
    path.ends_with("/tests.rs") || path.contains("/tests/")
}

/// Whether the compiler ever sees a file with tests: cargo begins with it, or another file names it.
fn is_built(path: &str, texts: &BTreeMap<&str, String>, module: &Regex) -> bool {
    let Some((folder, file)) = path.rsplit_once('/') else {
        return false;
    };
    let (folder, name) = match file {
        "mod.rs" => folder.rsplit_once('/').unwrap_or_default(),
        _ => (folder, file.trim_end_matches(".rs")),
    };
    // The file whose module it is stands beside its folder, or in it if it is the first of a crate.
    let is_above = |other: &str| {
        let is_first = |file: &str| file == "mod.rs" || is_begun_with(other, texts);
        other.strip_suffix(".rs") == Some(folder)
            || other
                .rsplit_once('/')
                .is_some_and(|(beside, file)| beside == folder && is_first(file))
    };
    let names_it = |text: &str| module.captures_iter(text).any(|line| &line[1] == name);
    is_begun_with(path, texts)
        || texts
            .iter()
            .any(|(other, text)| is_above(other) && names_it(text))
}

/// Whether cargo begins a library, a program or a test with a file: by its place, or because the
/// `Cargo.toml` of the crate says so.
fn is_begun_with(path: &str, texts: &BTreeMap<&str, String>) -> bool {
    let mut parts = path.splitn(3, '/');
    let (Some(_), Some(home), Some(file)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let is_test = |file: &str| match file.split_once('/') {
        None => true,
        Some((_, rest)) => rest == "main.rs",
    };
    matches!(file, "src/lib.rs" | "src/main.rs")
        || file.strip_prefix("tests/").is_some_and(is_test)
        || texts
            .get(format!("crates/{home}/Cargo.toml").as_str())
            .is_some_and(|manifest| manifest.contains(&format!("path = \"{file}\"")))
}
