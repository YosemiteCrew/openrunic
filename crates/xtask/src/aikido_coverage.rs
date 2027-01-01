//! `aikido-coverage`: Aikido has to have reviewed the head of a pull request.
//!
//! An app posts its checks, so nothing in this repository decides whether they run. One that declines
//! to run reports `skipped`, which is neither a failure nor a success: nothing turns red, nobody is
//! told, and the page of the pull request looks exactly as it does after a review. So this reads what
//! the app posted, and fails when a check declined, when one is missing and when there is none.
//!
//! That turns every pull request red when the app is not installed any more, or when it renames its
//! checks. It is meant to: somebody notices and mends it, whereas nobody notices a pull request that
//! is green because nothing looked at it.
//!
//! The workflow does not start this for a draft, which Aikido leaves alone and which cannot be merged.

use crate::Failure;
use crate::curl::{self, Answer};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;
use std::{env, fs, io};

const API: &str = "https://api.github.com";

/// How long the API has for each answer.
const LIMIT: Duration = Duration::from_secs(60);

/// How long to wait for the app, and how often to look. It posts its checks within seconds and
/// finishes them within a minute.
const DEADLINE: Duration = Duration::from_secs(5 * 60);
const INTERVAL: Duration = Duration::from_secs(15);

/// The app that posts the checks.
const APP: &str = "aikido-pr-checks";

/// Where the checks are listed that this repository's plan includes, from the root.
///
/// Each of them has to run, and another one that says it was skipped is reported and not required.
/// Without the file every check has to run.
pub const PLAN_FILE: &str = ".github/aikido-plan.json";

/// The check every plan has to list. Both rulesets of this repository require it, so whether it has to
/// run is not for the file to say.
pub const ALWAYS_INCLUDED: &str = "Aikido Security: check code";

/// The conclusions that mean a check reached a verdict. All others decline.
///
/// It is this list and not the other one, because GitHub publishes two that disagree about which
/// conclusions there are, and whatever a list of refusals forgets would pass. A failure is a verdict:
/// it is red already, and this does not say it a second time.
pub const REACHED_A_VERDICT: [&str; 3] = ["success", "failure", "timed_out"];

/// The one check, with the one conclusion, that is excused when a bot wrote the head commit.
///
/// Aikido declines it there before it looks at anything else, so there is no review to lose. It is
/// exactly this pair. Excusing every skipped check would excuse [`ALWAYS_INCLUDED`], which does run
/// for a bot and which is required.
pub const BOT_EXEMPT: (&str, &str) = ("Aikido Security: Deep Review", "skipped");

/// A check on a commit, as the API describes it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Check {
    /// What it is called.
    pub name: String,
    /// `completed`, or how far it is.
    pub status: String,
    /// What it came to, once it is completed.
    pub conclusion: Option<String>,
    /// The app that posted it.
    pub app: Option<App>,
    /// What it says about itself.
    pub output: Option<Output>,
}

/// An app, as the API describes it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct App {
    /// Its name in an address.
    pub slug: Option<String>,
}

/// What a check says about itself.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Output {
    /// The heading.
    pub title: Option<String>,
    /// The text. `skipped` is the same word for several causes, and this names the one it was.
    pub summary: Option<String>,
}

/// The checks this repository's plan includes, or nothing when there is no such file.
///
/// Only a missing file is nothing. One that is there and cannot be read does not make this any less
/// strict, and fails it.
pub fn load_plan(root: &Path) -> Result<Option<Vec<String>>, Failure> {
    match fs::read_to_string(root.join(PLAN_FILE)) {
        Ok(text) => parse_plan(&text).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(refused(&format!("it cannot be read ({error})"))),
    }
}

/// Reads a plan, which is `{ "included": [<name of a check>, ...] }` and nothing else.
///
/// Another key is refused and not passed over, because somebody expects it to mean something.
pub fn parse_plan(text: &str) -> Result<Vec<String>, Failure> {
    let plan: Value = serde_json::from_str(text)
        .map_err(|error| refused(&format!("not valid JSON ({error})")))?;
    let Value::Object(plan) = plan else {
        return Err(refused("expected a JSON object"));
    };
    let keys: Vec<_> = plan.keys().collect();
    if keys != ["included"] {
        let found = json!(keys);
        return Err(refused(&format!(
            "expected exactly one key, \"included\", found {found}"
        )));
    }
    let included = plan.values().next().and_then(Value::as_array);
    let name = |value: &Value| {
        value
            .as_str()
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
    };
    let included: Vec<String> = included
        .and_then(|names| names.iter().map(name).collect())
        .filter(|names: &Vec<_>| !names.is_empty())
        .ok_or_else(|| refused("\"included\" must be a non-empty list of check names"))?;
    if included.iter().any(|name| name == ALWAYS_INCLUDED) {
        return Ok(included);
    }
    Err(refused(&format!(
        "\"included\" must list \"{ALWAYS_INCLUDED}\""
    )))
}

fn refused(why: &str) -> Failure {
    Failure::Found(format!(
        "aikido-coverage: {PLAN_FILE}: {why}. The plan is not applied and the job fails; fix the \
         file, or delete it to require every Aikido check."
    ))
}

/// Whether Aikido reviewed a commit.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// Every check that has to reached a verdict.
    Reviewed,
    /// A check was not run.
    Declined,
    /// These checks of the plan were not posted.
    Missing(Vec<String>),
    /// A check is not finished.
    Running,
    /// There is only the check that is excused, so nothing looked at the commit.
    OnlyExempt,
    /// None of the checks is one of Aikido's, and there are this many. None at all is a wrong commit,
    /// or one on which nothing has started.
    Absent(usize),
}

/// A verdict and the checks behind it.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    /// What they come to.
    pub verdict: Verdict,
    /// The ones that led to it.
    pub checks: Vec<Check>,
    /// The ones that are excused.
    pub exempt: Vec<Check>,
    /// The ones that were skipped and are not in the plan.
    pub notices: Vec<Check>,
}

/// What the checks on a commit say about whether Aikido reviewed it.
pub fn classify(checks: &[Check], is_by_bot: bool, plan: Option<&[String]>) -> Review {
    let is_mine = |check: &Check| {
        let app = check.app.as_ref();
        app.and_then(|app| app.slug.as_deref()) == Some(APP)
    };
    let is_exempt = |check: &Check| {
        is_by_bot
            && (
                check.name.as_str(),
                check.conclusion.as_deref().unwrap_or_default(),
            ) == BOT_EXEMPT
    };
    let is_notice = |check: &Check| {
        plan.is_some_and(|plan| !plan.contains(&check.name))
            && check.conclusion.as_deref() == Some("skipped")
            && !is_exempt(check)
    };
    let mine = |wanted: &dyn Fn(&Check) -> bool| -> Vec<Check> {
        let mine = checks
            .iter()
            .filter(|check| is_mine(check) && wanted(check));
        mine.cloned().collect()
    };
    let review = |verdict, checks| Review {
        verdict,
        checks,
        exempt: mine(&is_exempt),
        notices: mine(&is_notice),
    };
    let all = mine(&|_| true);
    if all.is_empty() {
        return review(Verdict::Absent(checks.len()), all);
    }
    if all.iter().any(|check| check.status != "completed") {
        // A notice is given all the same, or nobody would hear of it when the time runs out.
        return review(Verdict::Running, mine(&|check| !is_notice(check)));
    }
    let required = |check: &Check| !is_exempt(check) && !is_notice(check);
    let declined = mine(&|check| {
        let conclusion = check.conclusion.as_deref().unwrap_or_default();
        required(check) && !REACHED_A_VERDICT.contains(&conclusion)
    });
    if !declined.is_empty() {
        return review(Verdict::Declined, declined);
    }
    let is_posted = |name: &String| all.iter().any(|check| check.name == *name);
    let missing = plan
        .unwrap_or_default()
        .iter()
        .filter(|name| !is_posted(name));
    let missing: Vec<_> = missing.cloned().collect();
    if !missing.is_empty() {
        return review(Verdict::Missing(missing), all);
    }
    let ran = mine(&required);
    if ran.is_empty() {
        return review(Verdict::OnlyExempt, all);
    }
    review(Verdict::Reviewed, ran)
}

/// Whether a bot is the author of a commit.
///
/// The author and not the committer, which is GitHub itself for a commit made on its pages. And of
/// the commit, not of the pull request: when somebody pushes to a bot's branch, Aikido does review
/// it, and a check that is skipped then has another cause. An author GitHub does not know is no bot,
/// and a commit that cannot be read is an error, so that nothing is excused by accident.
pub fn is_by_bot(
    repository: &str,
    commit: &str,
    ask: impl Fn(&str) -> Result<Answer, String>,
) -> Result<bool, Failure> {
    #[derive(Deserialize)]
    struct Commit {
        author: Option<Author>,
    }
    #[derive(Deserialize)]
    struct Author {
        #[serde(rename = "type")]
        kind: Option<String>,
    }
    let address = format!("{API}/repos/{repository}/commits/{commit}");
    let commit: Commit = read(&format!("commit {commit}"), ask(&address))?;
    Ok(commit.author.and_then(|author| author.kind).as_deref() == Some("Bot"))
}

/// Every check on a commit, from all apps.
///
/// The API says how many there are, and it is that many or an error. Fewer would be a smaller answer
/// that looks like any other.
pub fn list_checks(
    repository: &str,
    commit: &str,
    ask: impl Fn(&str) -> Result<Answer, String>,
) -> Result<Vec<Check>, Failure> {
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Page {
        total_count: usize,
        check_runs: Vec<Check>,
    }
    let what = format!("check-runs for {commit}");
    let mut checks = Vec::new();
    let mut number = 1;
    loop {
        let address = format!(
            "{API}/repos/{repository}/commits/{commit}/check-runs?filter=latest&per_page=100&page={number}"
        );
        let page: Page = read(&what, ask(&address))?;
        let is_last = page.check_runs.is_empty();
        checks.extend(page.check_runs);
        let (listed, all) = (checks.len(), page.total_count);
        if listed == all {
            return Ok(checks);
        }
        if is_last || listed > all {
            return Err(Failure::CouldNotRun(format!(
                "{what}: read {listed} of {all} the API reported"
            )));
        }
        number += 1;
    }
}

/// What the API answered, or why that is no answer.
fn read<T: DeserializeOwned>(what: &str, answer: Result<Answer, String>) -> Result<T, Failure> {
    let answer = answer.map_err(|why| Failure::CouldNotRun(format!("{what}: {why}")))?;
    if !(200..300).contains(&answer.status) {
        return Err(Failure::CouldNotRun(format!(
            "{what} returned {}",
            answer.status
        )));
    }
    serde_json::from_str(&answer.body)
        .map_err(|error| Failure::CouldNotRun(format!("{what}: {error}")))
}

/// Looks at the checks until the verdict cannot change any more, or until `wait` says that the time
/// is up. Whatever is true then is the answer, and a review that has not finished is none.
///
/// A check that declined has declined, whatever comes after it. A pass has to be seen twice in a row
/// over the same checks, because the app posts them one after the other: a look in between sees one
/// that is done and nothing outstanding, and would take half a review for a whole one.
pub fn await_review(
    mut look: impl FnMut() -> Result<Vec<Check>, Failure>,
    mut wait: impl FnMut() -> bool,
    is_by_bot: bool,
    plan: Option<&[String]>,
) -> Result<Review, Failure> {
    let mut passed = None;
    loop {
        let review = classify(&look()?, is_by_bot, plan);
        let mut names: Vec<_> = review
            .checks
            .iter()
            .map(|check| check.name.clone())
            .collect();
        names.sort();
        let passes = (review.verdict == Verdict::Reviewed).then_some(names);
        let is_settled =
            review.verdict == Verdict::Declined || (passes.is_some() && passes == passed);
        if is_settled || !wait() {
            return Ok(review);
        }
        passed = passes;
    }
}

/// A text from the API as part of a line of the log.
///
/// The runner takes a line that starts with two colons for a command to itself, whatever spaces are
/// in front of them. So no line begins inside such a text, and none begins with one.
fn quoted(text: &str) -> String {
    let parts: Vec<_> = text
        .split(['\r', '\n'])
        .filter(|part| !part.is_empty())
        .collect();
    let line = parts.join(" ");
    if line.trim_start().starts_with("::") {
        return format!("\"{line}\"");
    }
    line
}

/// The announcement, which is the point of all this: it has the sentence that names the cause.
pub fn describe(review: &Review, commit: &str) -> String {
    let conclusion = |check: &Check| quoted(check.conclusion.as_ref().unwrap_or(&check.status));
    let title = |check: &Check| {
        let title = check
            .output
            .as_ref()
            .and_then(|output| output.title.as_deref());
        quoted(title.unwrap_or("(no title)"))
    };
    let summary = |check: &Check| {
        let summary = check
            .output
            .as_ref()
            .and_then(|output| output.summary.as_deref());
        quoted(
            summary
                .unwrap_or("(no summary)")
                .split('\n')
                .next()
                .unwrap_or_default(),
        )
    };
    let checks: String = review
        .checks
        .iter()
        .map(|check| {
            let (name, conclusion) = (quoted(&check.name), conclusion(check));
            let (title, summary) = (title(check), summary(check));
            format!("  {name}  {conclusion}\n    {title}\n    {summary}\n")
        })
        .collect();
    // What is excused and what is not required is said all the same. A check that leaves part of
    // itself out in silence is what this one is against.
    let exempt = review.exempt.iter().map(|check| {
        format!(
            "  {}  {}  EXEMPT: the head is bot-authored, and\n\
             \x20   Aikido declines this context on every bot-authored head.\n\
             \x20   Accepted 2026-09-22, #549. See docs/security-gates.md.\n",
            quoted(&check.name),
            conclusion(check)
        )
    });
    // Twice: beside the checks that ran, and as a notice, which the page of the run shows.
    let notices = review.notices.iter().map(|check| {
        let (name, conclusion) = (quoted(&check.name), conclusion(check));
        let notice = format!(
            "{} reported {conclusion}. It is not a check this repository's plan includes \
             ({PLAN_FILE}), so it is not required.",
            check.name
        );
        let notice = notice
            .replace('%', "%25")
            .replace('\r', "%0D")
            .replace('\n', "%0A");
        format!(
            "  {name}  {conclusion}  NOTICE: not a check this repository's\n\
             \x20   plan includes ({PLAN_FILE}), so it is reported and not required.\n\
             \x20   {}\n\
             ::notice::{notice}\n",
            summary(check)
        )
    });
    let notices: String = notices.collect();
    let said = match &review.verdict {
        Verdict::Reviewed => {
            let exempt: String = exempt.collect();
            format!(
                "{} Aikido check(s) ran.\n{checks}{exempt}{notices}",
                review.checks.len()
            )
        }
        Verdict::Declined => format!(
            "Aikido did not review this pull request.\n\n{checks}\n\
             A declined check is not a passed check. Read the summary above: it names the\n\
             cause, and the conclusion does not. Until that cause is resolved, no Aikido\n\
             review is happening on this pull request, whatever the pull request page shows.\n\
             {notices}"
        ),
        Verdict::Missing(names) => {
            let missing = names
                .iter()
                .map(|name| format!("  missing: {}\n", quoted(name)));
            let missing: String = missing.collect();
            format!(
                "a check this repository's plan includes was not posted.\n\n{missing}\n{checks}\n\
                 Every check listed in {PLAN_FILE} has to run on the head. Check that the app is\n\
                 still installed and has not renamed the context, or correct the name in the file.\n\
                 {notices}"
            )
        }
        Verdict::Running => format!(
            "Aikido was still running at the deadline.\n\n{checks}\n\
             A review that has not finished has not reviewed anything. Re-run this check once\n\
             the Aikido checks above have completed.\n\
             {notices}"
        ),
        Verdict::OnlyExempt => format!(
            "the only Aikido check on this head is the one a bot-authored head is\n\
             excused, so nothing scanned it.\n\n{checks}\n\
             The exemption covers {} and nothing else.\n\
             {ALWAYS_INCLUDED} is the required context, it carries the SCA, and it\n\
             runs on a bot-authored head - so its absence here is a real absence. Check that\n\
             the app is still installed and has not renamed the context this gate matches.",
            BOT_EXEMPT.0
        ),
        Verdict::Absent(0) => "no check runs at all on this head.\n\n\
             Nothing has started, or the sha is wrong. This gate cannot say anything about a\n\
             head no app has looked at."
            .to_owned(),
        Verdict::Absent(all) => format!(
            "{all} check run(s) on this head and none from {APP}.\n\n\
             Other apps posted, so the head is right and checks are running; Aikido is the one\n\
             that is missing. Check that the app is still installed, and that it has not\n\
             renamed the app slug this gate matches on."
        ),
    };
    format!("aikido-coverage: {commit}: {}", said.trim_end())
}

/// Waits for the review of a commit, and gives the announcement of one that took place.
pub fn enforce(
    repository: &str,
    commit: &str,
    plan: Option<&[String]>,
    ask: impl Fn(&str) -> Result<Answer, String>,
    wait: impl FnMut() -> bool,
) -> Result<String, Failure> {
    let is_by_bot = is_by_bot(repository, commit, &ask)?;
    let look = || list_checks(repository, commit, &ask);
    let review = await_review(look, wait, is_by_bot, plan)?;
    let said = describe(&review, commit);
    if review.verdict == Verdict::Reviewed {
        Ok(said)
    } else {
        Err(Failure::Found(said))
    }
}

/// The task. It is told the repository, as `<owner>/<name>`, and the commit.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let argument = |number| {
        arguments
            .get(number)
            .map(String::as_str)
            .unwrap_or_default()
    };
    let (repository, commit) = (argument(0), argument(1));
    let token = env::var("GITHUB_TOKEN").unwrap_or_default();
    if [repository, commit, &token].contains(&"") {
        return Err(Failure::CouldNotRun(
            "usage: GITHUB_TOKEN=... cargo xtask aikido-coverage <owner/repo> <sha>".to_owned(),
        ));
    }
    let plan = load_plan(root)?;
    match &plan {
        Some(plan) => println!(
            "aikido-coverage: {PLAN_FILE} includes: {}.",
            plan.join(", ")
        ),
        None => println!("aikido-coverage: no {PLAN_FILE}, so every Aikido check has to run."),
    }
    let authorization = format!("authorization: Bearer {token}");
    let settings = [
        ("header", "accept: application/vnd.github+json"),
        ("header", "x-github-api-version: 2022-11-28"),
        ("header", authorization.as_str()),
    ];
    let ask = |address: &str| curl::get(address, &settings, LIMIT);
    let wait = curl::patience(INTERVAL, DEADLINE);
    enforce(repository, commit, plan.as_deref(), ask, wait).map(|said| println!("{said}"))
}
