//! `sonar-thresholds`: every project that was just analysed has to meet the bar this repository sets.
//!
//! The scan waits for a quality gate, and the only gate the plan of this organisation offers asks for
//! less: 80% coverage and 3% duplication on new code, and nothing about issues. It judges a change by
//! its new lines, so a change without any passes whatever state the project is in. So this reads the
//! measures the analysis published and holds them to the numbers in `docs/quality-gates.md`.
//!
//! What they mean depends on what was analysed. For the main branch all three are of the whole
//! project. For a pull request, coverage and duplication are of the whole project as well, and the
//! issues are the ones the change brings.
//!
//! The measures of a public project are public, so this needs no token. The job that has one only
//! scans, and this runs in another.

use crate::Failure;
use crate::curl::{self, Answer};
use form_urlencoded::Serializer;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

/// Where the analyses are published.
const SERVER: &str = "https://sonarcloud.io";

/// How long the server has for each answer, and how long to wait before asking again.
const LIMIT: Duration = Duration::from_secs(60);
const PAUSE: Duration = Duration::from_secs(5);

/// How long it may take until an analysis is published, and how often to look.
const DEADLINE: Duration = Duration::from_secs(300);
const INTERVAL: Duration = Duration::from_secs(5);

/// The measures the bar is written in: coverage, duplication and issues.
const METRICS: [&str; 3] = ["coverage", "duplicated_lines", "violations"];

/// The least share of lines that tests cover, in percent, and the greatest numbers of lines that are
/// there twice and of open issues. The share that is there twice is published with one digit, so a
/// large project can have dozens of such lines and 0.0%.
const COVERAGE: f64 = 95.0;
const DUPLICATES: f64 = 0.0;
const ISSUES: f64 = 0.0;

/// What was analysed.
#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    /// The key of the project.
    pub project: String,
    /// The commit.
    pub commit: String,
    /// The number of the pull request that ends with this commit. Without one it is the main branch,
    /// which is the only branch the plan gives measures for.
    pub pull_request: Option<String>,
}

impl Analysis {
    fn place(&self) -> String {
        match &self.pull_request {
            Some(number) => format!("pull request {number}"),
            None => "the main branch".to_owned(),
        }
    }
}

/// The measures of an analysis, after waiting until it is published.
///
/// Sonar gives the numbers of the last analysis there was, and does not say with them of which commit
/// they are. After a scan that came to nothing they would be the ones of the commit before, and would
/// pass. So it is asked which commit it knows, until that is the one to be measured.
pub fn published(
    analysis: &Analysis,
    get: impl Fn(&str) -> Result<Value, String>,
    mut wait: impl FnMut() -> bool,
) -> Result<BTreeMap<String, String>, String> {
    let address = |question: &str, about: &[(&str, &str)]| {
        let about = Serializer::new(String::new()).extend_pairs(about).finish();
        format!("{SERVER}/api/{question}?{about}")
    };
    let project = analysis.project.as_str();
    let (question, list, field, value) = match &analysis.pull_request {
        Some(number) => (
            "project_pull_requests/list",
            "pullRequests",
            "key",
            Value::from(number.as_str()),
        ),
        None => (
            "project_branches/list",
            "branches",
            "isMain",
            Value::from(true),
        ),
    };
    let question = address(question, &[("project", project)]);
    loop {
        let answer = get(&question)?;
        let entries = answer.get(list).and_then(Value::as_array);
        let mut entries = entries
            .ok_or_else(|| format!("{question} gave no list"))?
            .iter();
        let last = entries
            .find(|entry| entry.get(field) == Some(&value))
            .and_then(|entry| entry.pointer("/commit/sha")?.as_str());
        if last == Some(analysis.commit.as_str()) {
            break;
        }
        if !wait() {
            return Err(format!(
                "{project} has published no analysis of {} for {}. The last one is of {}.",
                analysis.commit,
                analysis.place(),
                last.unwrap_or("nothing"),
            ));
        }
    }

    // The main branch is asked for by not naming it, because the plan refuses any question that names a
    // branch, that one included.
    let metrics = METRICS.join(",");
    let mut about = vec![("component", project), ("metricKeys", metrics.as_str())];
    about.extend(
        analysis
            .pull_request
            .as_deref()
            .map(|number| ("pullRequest", number)),
    );
    let answer = get(&address("measures/component", &about))?;
    let measures = answer
        .pointer("/component/measures")
        .and_then(Value::as_array);
    let measure = |measure: &Value| {
        let of_measure = |name: &str| measure.get(name)?.as_str().map(str::to_owned);
        Some((of_measure("metric")?, of_measure("value")?))
    };
    Ok(measures.into_iter().flatten().filter_map(measure).collect())
}

/// Every way in which the measures miss the bar.
///
/// One that was not published is a failure and not a zero or a pass. No coverage at all is what
/// comes of a report that was not found, so something broke on the way.
pub fn breaches(measures: &BTreeMap<String, String>) -> Vec<String> {
    let value = |metric: &str| {
        let value = measures.get(metric)?.parse::<f64>().ok();
        value.filter(|value| value.is_finite())
    };
    let [Some(coverage), Some(duplicates), Some(issues)] = METRICS.map(value) else {
        let missing = METRICS.into_iter().filter(|metric| value(metric).is_none());
        let why = "was not published by this analysis. That is a broken pipeline rather than a \
                   clean project, so it fails here instead of passing quietly.";
        return missing.map(|metric| format!("{metric} {why}")).collect();
    };
    let mut breaches = Vec::new();
    if coverage < COVERAGE {
        breaches.push(format!(
            "coverage {coverage}% is below the {COVERAGE}% floor"
        ));
    }
    if duplicates > DUPLICATES {
        breaches.push(format!(
            "{duplicates} duplicated line(s), and the ceiling is {DUPLICATES}."
        ));
    }
    if issues > ISSUES {
        breaches.push(format!(
            "{issues} open issue(s), and the ceiling is {ISSUES}. Fix them, or record a narrow \
             exclusion with its rationale in the project's sonar-project.properties."
        ));
    }
    breaches
}

/// Asks the server for something and gives the JSON it answers with.
///
/// It is asked three times when it does not answer, is too busy or is broken, because a single
/// hiccup would otherwise turn a project red that meets the bar. A refusal is an answer, and asking
/// again does not change it.
pub fn get_json(
    address: &str,
    pause: Duration,
    ask: impl Fn(&str) -> Result<Answer, String>,
) -> Result<Value, String> {
    const ATTEMPTS: u32 = 3;
    let is_final = |answer: &Answer| answer.status != 429 && answer.status < 500;
    let answer = curl::persist(ATTEMPTS, pause, is_final, || ask(address))
        .map_err(|why| format!("{address} failed after {ATTEMPTS} attempts: {why}"))?;
    let Answer { status, body } = answer;
    let Ok(answer) = serde_json::from_str::<Value>(&body) else {
        return Err(format!("{address} returned HTTP {status} and no JSON"));
    };
    if (200..300).contains(&status) {
        return Ok(answer);
    }
    let errors = answer.get("errors").and_then(Value::as_array);
    let messages = errors
        .into_iter()
        .flatten()
        .filter_map(|error| error.get("msg")?.as_str());
    let why = match messages.collect::<Vec<_>>().join("; ") {
        messages if messages.is_empty() => body.chars().take(200).collect(),
        messages => messages,
    };
    Err(format!("{address} returned HTTP {status}: {why}"))
}

/// The task. It is told a commit, the number of the pull request that ends with it, which is empty when
/// there is none, and the keys of the projects. It looks at every one of them before it fails.
pub fn run(_root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let (commit, number, projects) = match arguments {
        [commit, number, projects @ ..] if !commit.is_empty() && !projects.is_empty() => {
            (commit, number, projects)
        }
        _ => {
            return Err(Failure::CouldNotRun(
                "it needs a commit, the number of its pull request or nothing in quotes, and the \
                 projects."
                    .to_owned(),
            ));
        }
    };
    let ask = |address: &str| curl::get(address, &[], LIMIT);
    let get = |address: &str| get_json(address, PAUSE, ask);
    let (mut missed, mut unmeasured) = (Vec::new(), Vec::new());
    for project in projects {
        let analysis = Analysis {
            project: project.clone(),
            commit: commit.clone(),
            pull_request: Some(number.clone()).filter(|number| !number.is_empty()),
        };
        match published(&analysis, get, curl::patience(INTERVAL, DEADLINE)) {
            Ok(measures) => {
                show(&analysis, &measures);
                let breaches = breaches(&measures).into_iter();
                missed.extend(breaches.map(|why| format!("sonar-thresholds: {project}: {why}")));
            }
            Err(why) => unmeasured.push(why),
        }
    }
    if !unmeasured.is_empty() {
        unmeasured.append(&mut missed);
        return Err(Failure::CouldNotRun(unmeasured.join("\n")));
    }
    if !missed.is_empty() {
        return Err(Failure::Found(missed.join("\n")));
    }
    println!("sonar-thresholds: the bar is met.");
    Ok(())
}

/// Prints the measures of a project beside the bar.
fn show(analysis: &Analysis, measures: &BTreeMap<String, String>) {
    let Analysis {
        project,
        commit,
        pull_request,
    } = analysis;
    let shown = |metric: &str| measures.get(metric).map_or("(none)", String::as_str);
    let [coverage, duplicates, issues] = METRICS.map(shown);
    let of_pull_request = pull_request
        .as_ref()
        .map(|number| format!("&pullRequest={number}"));
    println!("sonar-thresholds: {project}");
    println!("  analysed:    {commit}, {}", analysis.place());
    println!("  coverage:    {coverage}%  (floor {COVERAGE}%)");
    println!("  duplicates:  {duplicates}  (ceiling {DUPLICATES})");
    println!("  issues:      {issues}  (ceiling {ISSUES})");
    println!(
        "  dashboard:   {SERVER}/dashboard?id={project}{}",
        of_pull_request.unwrap_or_default()
    );
}
