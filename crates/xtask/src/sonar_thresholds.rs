//! `sonar-thresholds`: a project that was just analysed has to meet the bar this repository sets.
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
//! It is started in the folder that was scanned and takes no path: the one file it reads always has
//! the same name.

use crate::Failure;
use crate::curl::{self, Answer};
use form_urlencoded::Serializer;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;
use std::{env, fs, io};

/// What the scanner leaves behind in the folder it scanned.
const REPORT: &str = ".scannerwork/report-task.txt";

/// How long the server has for each answer, and how long to wait before asking again.
const LIMIT: Duration = Duration::from_secs(60);
const PAUSE: Duration = Duration::from_secs(5);

/// How long an analysis may still be under way, and how often to look.
const DEADLINE: Duration = Duration::from_secs(300);
const INTERVAL: Duration = Duration::from_secs(5);

/// What every project of this organisation calls its main branch, which is the only branch the plan
/// gives measures for.
const MAIN_BRANCH: &str = "main";

/// The measures the bar is written in: coverage, duplication and issues.
const METRICS: [&str; 3] = ["coverage", "duplicated_lines_density", "violations"];

/// The bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// The least share of lines that tests cover, in percent.
    pub coverage: f64,
    /// The greatest share of lines that are duplicated, in percent.
    pub duplication: f64,
    /// The greatest number of open issues.
    pub issues: f64,
}

/// What the scanner says about an analysis.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// The address of the server.
    pub server: String,
    /// The project.
    pub project: String,
    /// The task that publishes the analysis.
    pub task: String,
    /// The page that shows it.
    pub dashboard: String,
}

/// Reads the report the scanner left behind, or says what is missing in it.
pub fn read_report(text: &str) -> Result<Report, String> {
    let entries: BTreeMap<_, _> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with(['#', '!']))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim(), unescaped(value)))
        .collect();
    let entry = |key: &str| {
        let value = entries.get(key).filter(|value| !value.is_empty());
        value
            .cloned()
            .ok_or_else(|| format!("{REPORT} has no {key}"))
    };
    Ok(Report {
        server: entry("serverUrl")?,
        project: entry("projectKey")?,
        task: entry("ceTaskId")?,
        dashboard: entry("dashboardUrl")?,
    })
}

/// A value of a Java properties file, which has a backslash in front of every colon and every equals
/// sign. With those in it, no address leads anywhere.
fn unescaped(value: &str) -> String {
    let mut letters = value.chars();
    let mut plain = String::new();
    while let Some(letter) = letters.next() {
        plain.extend(if letter == '\\' {
            letters.next()
        } else {
            Some(letter)
        });
    }
    plain
}

/// What was analysed.
#[derive(Clone, Debug, PartialEq)]
pub enum Scope {
    /// The pull request with this number.
    PullRequest(String),
    /// The branch with this name, or the main one when the address names none.
    Branch(Option<String>),
}

/// Works out what was analysed from the address of the page that shows it.
///
/// The scanner wrote that address. Working it out from the event that started the workflow could come
/// to something else when a job is started again, and then the wrong numbers would be read.
pub fn scope(dashboard: &str) -> Result<Scope, String> {
    if !dashboard.starts_with("https://") && !dashboard.starts_with("http://") {
        return Err(format!("the dashboard is at no address: {dashboard}"));
    }
    let address = dashboard.split('#').next().unwrap_or_default();
    let query = address.split_once('?').unwrap_or_default().1;
    let parameter = |name: &str| {
        form_urlencoded::parse(query.as_bytes())
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
            .filter(|value| !value.is_empty())
    };
    Ok(match parameter("pullRequest") {
        Some(number) => Scope::PullRequest(number),
        None => Scope::Branch(parameter("branch")),
    })
}

/// The question for the measures of an analysis.
///
/// The main branch is asked for by not naming it, because the plan refuses any question that names a
/// branch, that one included. Another branch is refused here: the answer would be the numbers of the
/// main branch under the name of another, which is how this could pass without measuring anything.
pub fn measures_query(project: &str, scope: &Scope) -> Result<String, String> {
    let mut query = Serializer::new(String::new());
    query
        .append_pair("component", project)
        .append_pair("metricKeys", &METRICS.join(","));
    match scope {
        Scope::PullRequest(number) => {
            query.append_pair("pullRequest", number);
        }
        Scope::Branch(Some(branch)) if branch != MAIN_BRANCH => {
            return Err(format!(
                "this analysis published to branch '{branch}', and this organisation's SonarCloud \
                 plan serves '{MAIN_BRANCH}' only. Measuring it would read {MAIN_BRANCH}'s numbers \
                 under another branch's name, so it stops here instead."
            ));
        }
        Scope::Branch(_) => {}
    }
    Ok(query.finish())
}

/// Every way in which the measures miss the bar.
///
/// One that was not published is a failure and not a zero or a pass. No coverage at all is what
/// comes of a report that was not found, so something broke on the way.
pub fn breaches(measures: &BTreeMap<String, String>, limits: &Limits) -> Vec<String> {
    let value = |metric: &str| {
        let value = measures.get(metric)?.parse::<f64>().ok();
        value.filter(|value| value.is_finite())
    };
    let [Some(coverage), Some(duplication), Some(issues)] = METRICS.map(value) else {
        let missing = METRICS.into_iter().filter(|metric| value(metric).is_none());
        let why = "was not published by this analysis. That is a broken pipeline rather than a \
                   clean project, so it fails here instead of passing quietly.";
        return missing.map(|metric| format!("{metric} {why}")).collect();
    };
    let mut breaches = Vec::new();
    if coverage < limits.coverage {
        breaches.push(format!(
            "coverage {coverage}% is below the {}% floor",
            limits.coverage
        ));
    }
    if duplication > limits.duplication {
        breaches.push(format!(
            "duplicated lines {duplication}% exceeds the {}% ceiling",
            limits.duplication
        ));
    }
    if issues > limits.issues {
        breaches.push(format!(
            "{issues} open issue(s), and the ceiling is {}. Fix them, or record a narrow exclusion \
             with its rationale in the app's sonar-project.properties.",
            limits.issues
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

/// Waits until the server has published an analysis, and gives the project it belongs to.
///
/// The scan has usually waited already. It is done again because that can be turned off in another
/// place, and then this would read the numbers of the analysis before and pass on them.
pub fn await_analysis(
    report: &Report,
    get: impl Fn(&str) -> Result<Value, String>,
    mut wait: impl FnMut() -> bool,
) -> Result<Option<String>, String> {
    let Report {
        server, task: id, ..
    } = report;
    let query = Serializer::new(String::new())
        .append_pair("id", id)
        .finish();
    let address = format!("{server}/api/ce/task?{query}");
    loop {
        let answer = get(&address)?;
        let of_task = |name: &str| answer.get("task")?.get(name)?.as_str();
        let status = of_task("status").ok_or_else(|| format!("{address} gave no status"))?;
        match status {
            "SUCCESS" => return Ok(of_task("componentKey").map(str::to_owned)),
            "FAILED" | "CANCELED" => return Err(format!("analysis task {id} ended as {status}")),
            _ if wait() => {}
            _ => {
                let all = DEADLINE.as_millis();
                return Err(format!(
                    "analysis task {id} was still {status} after {all}ms"
                ));
            }
        }
    }
}

/// The measures an analysis published, after waiting for it.
pub fn published(
    report: &Report,
    scope: &Scope,
    get: impl Fn(&str) -> Result<Value, String>,
    wait: impl FnMut() -> bool,
) -> Result<BTreeMap<String, String>, String> {
    let Report {
        server, project, ..
    } = report;
    // A report left over from another scan agrees with itself, and would have this measure another
    // project.
    if let Some(owner) = await_analysis(report, &get, wait)?
        && owner != *project
    {
        return Err(format!(
            "{REPORT} names {project}, but its analysis task belongs to {owner}. That report is not \
             this scan's."
        ));
    }
    let query = measures_query(project, scope)?;
    let answer = get(&format!("{server}/api/measures/component?{query}"))?;
    let measures = answer
        .pointer("/component/measures")
        .and_then(Value::as_array);
    let measure = |measure: &Value| {
        let of_measure = |name: &str| measure.get(name)?.as_str().map(str::to_owned);
        Some((of_measure("metric")?, of_measure("value")?))
    };
    Ok(measures.into_iter().flatten().filter_map(measure).collect())
}

/// The task. The bar can be given as `--coverage`, `--duplication` and `--issues`, each with a number.
///
/// Whatever goes wrong counts as a finding: a project that nobody could measure does not meet it.
pub fn run(_root: &Path, arguments: &[String]) -> Result<(), Failure> {
    measure(arguments).map_err(|why| Failure::Found(format!("sonar-thresholds: {why}")))
}

fn measure(arguments: &[String]) -> Result<(), String> {
    // The server answers a question about a task that comes without a token as if there were no such
    // project, so a missing one is named here.
    let token = env::var("SONAR_TOKEN").unwrap_or_default();
    if token.is_empty() {
        return Err(
            "SONAR_TOKEN is empty. The scan that produced this analysis needed it too, so this is a \
             wiring problem in the job rather than anything about the project's code."
                .to_owned(),
        );
    }
    let limits = Limits {
        coverage: number(arguments, "--coverage", 95.0)?,
        duplication: number(arguments, "--duplication", 0.0)?,
        issues: number(arguments, "--issues", 0.0)?,
    };
    let text = fs::read_to_string(REPORT).map_err(|error| {
        if error.kind() != io::ErrorKind::NotFound {
            return format!("{REPORT}: {error}");
        }
        let here = env::current_dir().unwrap_or_default();
        format!(
            "no {REPORT} under {}. Either the scan did not run, or this was not called from the \
             directory it scanned. Neither is a pass.",
            here.display()
        )
    })?;
    let report = read_report(&text)?;
    let scope = scope(&report.dashboard)?;
    // The token is the name of the user, without a password. The server accepts every kind of token
    // that way, and does not accept every kind as a bearer token.
    let user = format!("{}:", token.trim());
    let ask = |address: &str| curl::get(address, &[("user", &user)], LIMIT);
    let get = |address: &str| get_json(address, PAUSE, ask);
    let measures = published(&report, &scope, get, curl::patience(INTERVAL, DEADLINE))?;

    let shown = |metric: &str| measures.get(metric).map_or("(none)", String::as_str);
    let [coverage, duplication, issues] = METRICS.map(shown);
    let analysed = match &scope {
        Scope::PullRequest(number) => format!("pullRequest {number}"),
        Scope::Branch(name) => format!("branch {}", name.as_deref().unwrap_or("(main)")),
    };
    println!("sonar-thresholds: {}", report.project);
    println!("  analysed:    {analysed}");
    println!("  coverage:    {coverage}%  (floor {}%)", limits.coverage);
    println!(
        "  duplication: {duplication}%  (ceiling {}%)",
        limits.duplication
    );
    println!("  issues:      {issues}  (ceiling {})", limits.issues);
    println!("  dashboard:   {}", report.dashboard);
    let breaches = breaches(&measures, &limits);
    if breaches.is_empty() {
        println!("sonar-thresholds: the bar is met.");
        return Ok(());
    }
    Err(breaches.join("\nsonar-thresholds: "))
}

/// The number after an option, or this one when the option is not given.
fn number(arguments: &[String], option: &str, otherwise: f64) -> Result<f64, String> {
    let mut rest = arguments.iter().skip_while(|argument| *argument != option);
    if rest.next().is_none() {
        return Ok(otherwise);
    }
    rest.next()
        .and_then(|number| number.parse::<f64>().ok())
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("{option} needs a number"))
}
