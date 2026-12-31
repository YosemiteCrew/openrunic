//! `commit-message`: a change says what it does in one form, `type(scope): subject`.
//!
//! The form is known as Conventional Commits, and the notes of a release are drafted from it. It is
//! asked for three times. The `commit-msg` hook asks while whoever wrote the message still has it
//! in mind. A hook runs only where it was installed, so CI reads every commit of a pull request
//! once more. And the title of the pull request is held to the same two lists, so that they cannot
//! drift apart. The one difference is that a title may not leave the scope out.

use crate::{Failure, curl, repo};
use openrunic_ci::program::feed;
use regex::Regex;
use serde::Deserialize;
use std::fmt::{self, Display, Formatter};
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use std::{env, fs};

/// What kind of change it can be.
pub const TYPES: [&str; 11] = [
    "build", "chore", "ci", "docs", "feat", "fix", "perf", "refactor", "revert", "style", "test",
];

/// What part of the repository it can be about.
pub const SCOPES: [&str; 11] = [
    "web", "portal", "api", "database", "fhir", "types", "ui", "lib", "repo", "ci", "docs",
];

/// The most characters a line can have. Most emoji count as two.
const LONGEST: usize = 100;

/// How long GitHub has to give the title of a pull request.
const LIMIT: Duration = Duration::from_secs(15);

/// Something that is wrong with a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// It does not begin with `type(scope): subject`.
    Form,
    /// A type that is not one of [`TYPES`].
    Type(String),
    /// A scope that is not one of [`SCOPES`].
    Scope(String),
    /// No scope, where there has to be one.
    NoScope,
    /// A breaking change that is announced where the type belongs.
    BreakingChange,
    /// A first line of this many characters.
    LongFirstLine(usize),
    /// A first line with a space in front of it or behind it.
    Space,
    /// A first line that ends with a full stop.
    FullStop,
    /// Another line that is too long.
    LongLine(String),
    /// No empty line in front of this part. It is said, and the message is not refused for it.
    NotApart(&'static str),
}

impl Problem {
    /// Whether the message cannot stay as it is.
    pub fn is_refused(&self) -> bool {
        !matches!(self, Self::NotApart(_))
    }
}

impl Display for Problem {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        let (types, scopes) = (TYPES.join(", "), SCOPES.join(", "));
        match self {
            Self::Form => write!(
                to,
                "It has to begin with `type(scope): subject`, with a space after the colon, such \
                 as `fix(api): show the last page of results`."
            ),
            Self::Type(given) => write!(to, "`{given}` is not one of the types: {types}."),
            Self::Scope(given) => write!(to, "`{given}` is not one of the scopes: {scopes}."),
            Self::NoScope => write!(to, "It needs a scope in brackets, one of {scopes}."),
            Self::BreakingChange => write!(
                to,
                "A breaking change is marked with `!` in front of the colon, or with a line \
                 further down that begins with `BREAKING CHANGE: `."
            ),
            Self::LongFirstLine(length) => write!(
                to,
                "The first line has {length} characters, and {LONGEST} is the most."
            ),
            Self::Space => write!(to, "The first line begins or ends with a space."),
            Self::FullStop => write!(to, "The first line ends with a full stop."),
            Self::LongLine(line) => write!(
                to,
                "The line \"{}...\" has {} characters, and {LONGEST} is the most unless there is a \
                 link in it.",
                line.chars().take(40).collect::<String>(),
                length(line)
            ),
            Self::NotApart(part) => write!(to, "An empty line belongs in front of the {part}."),
        }
    }
}

/// What the messages are held to.
pub struct Rules {
    /// The first line, first as a change that breaks something and then as any other. A subject can
    /// have brackets and a colon of its own, and in this order they do not end up in the scope.
    form: [Regex; 2],
    by_a_program: Regex,
    chore: Regex,
    skip: [Regex; 2],
    version: Regex,
    footer: Regex,
    link: Regex,
}

impl Rules {
    /// Fails when one of the patterns is not a pattern.
    pub fn new() -> Result<Self, Failure> {
        // Some programs also end a line at a carriage return, or at one of these two separators.
        // What came after one would be seen in one place and not in another, so it is never let
        // through.
        let any = r"[^\n\r\u{2028}\u{2029}]*";
        let form = |mark: &str| Regex::new(&format!(r"^(\w*)(?:\(({any})\))?{mark}: ({any})$"));
        let number = "(?: 0 | [1-9][0-9]{0,14} )";
        let word = "(?: [0-9]*[A-Za-z-][0-9A-Za-z-]* | 0 | [1-9][0-9]* )";
        Ok(Self {
            form: [form("!")?, form("!?")?],
            by_a_program: Regex::new(&format!(
                r"(?x) ^ (?:
                    Merge\ (?: pull\ request | remote-tracking\ branch )
                  | Merge\ (?: {any}\ into\  | branch\  | tag\  ) {any} (?: \r?\n | $ )
                  | Merged\ (?: {any} (?: in | into )\  | PR\ {any}:\  )
                  | Automatic\ merge
                  | (?: Auto-merged\ {any}\ into | [Rr]e (?: vert | apply ) )\ {any}
                  | (?: amend | fixup | squash ) !
                )"
            ))?,
            chore: Regex::new(r"^chore(?:\([^)]+\))?:")?,
            skip: [
                Regex::new(r"(?i-u)\[(?:skip|ci)[ -](?:ci|skip)\]")?,
                Regex::new(r"(?i-u)\((?:skip|ci)[ -](?:ci|skip)\)")?,
            ],
            version: Regex::new(&format!(
                r"(?x) ^ v? {number} \. {number} \. {number}
                    (?: - {word} (?: \. {word} )* )?
                    (?: \+ [0-9A-Za-z-]+ (?: \. [0-9A-Za-z-]+ )* )? $"
            ))?,
            footer: Regex::new(
                r"(?x) ^ (?:
                    (?: \*\s+ )? (?i-u: BREAKING[\ -]CHANGE ) :
                  | (?: (?i-u: BREAKING\ CHANGE ) | (?-u: [\w-]+ ) ) (?: :\s+ | \s+\# )
                        [^\r\u{2028}\u{2029}]
                )",
            )?,
            link: Regex::new(&format!(
                r"(?x) (?-u: \b) https?://\S
                     | ^ (?-u: [\w-]+ ) :\s {any} < [^<>\s@]+ @ [^<>\s@]+ > \s* $"
            ))?,
        })
    }

    /// What is wrong with the message of a commit. In the file that Git gives to a hook there are
    /// comments as well, and they are not part of the message. This is the mark they begin with.
    pub fn problems(&self, message: &str, comment: Option<&str>) -> Vec<Problem> {
        let whole = message.trim_end_matches(is_space);
        if self.by_a_program.is_match(whole) || self.is_release(whole) {
            return Vec::new();
        }
        let lines = message.trim_matches(['\r', '\n']).lines();
        let lines: Vec<_> = match comment {
            Some(mark) => without_comments(lines, mark).collect(),
            None => lines.collect(),
        };
        let (first, rest) = lines.split_first().unwrap_or((&"", &[]));

        let mut problems = Vec::new();
        match self.type_and_scope(first) {
            Some((kind, scope)) => {
                problems.extend(unknown_type(kind));
                // Several can be named, with a slash or a comma between them.
                let scopes = scope.replace(", ", ",");
                if !scopes.is_empty() {
                    problems.extend(unknown_scopes(scopes.split(['/', '\\', ','])));
                }
            }
            None => problems.push(Problem::Form),
        }
        if first.starts_with("BREAKING CHANGE:") || first.starts_with("BREAKING-CHANGE:") {
            problems.push(Problem::BreakingChange);
        }
        let length_of_first = length(first);
        if length_of_first > LONGEST {
            problems.push(Problem::LongFirstLine(length_of_first));
        }
        if first.trim_matches(is_space) != *first {
            problems.push(Problem::Space);
        }
        if first.ends_with('.') && !first.ends_with("...") {
            problems.push(Problem::FullStop);
        }
        let too_long = rest
            .iter()
            .filter(|line| length(line) > LONGEST && !self.link.is_match(line));
        problems.extend(too_long.map(|line| Problem::LongLine((*line).to_owned())));

        let is_footer = |line: &&str| self.footer.is_match(line);
        let (body, footer) = rest.split_at(rest.iter().position(is_footer).unwrap_or(rest.len()));
        if body.iter().any(|line| !line.is_empty()) && body.first() != Some(&"") {
            problems.push(Problem::NotApart("body"));
        }
        if !footer.is_empty() && body.last() != Some(&"") {
            problems.push(Problem::NotApart("footer"));
        }
        problems
    }

    /// What is wrong with the title of a pull request. Nothing is excused here: whatever wrote the
    /// commits, a person can edit the title.
    pub fn title_problems(&self, title: &str) -> Vec<Problem> {
        let Some((kind, scope)) = self.type_and_scope(title) else {
            return vec![Problem::Form];
        };
        let mut problems: Vec<_> = unknown_type(kind).into_iter().collect();
        if scope.is_empty() {
            problems.push(Problem::NoScope);
        } else {
            let scopes = scope.split(',').map(|scope| scope.trim_matches(is_space));
            problems.extend(unknown_scopes(scopes));
        }
        problems
    }

    /// The type and the scope, or nothing when there is no type or no subject. A scope that is not
    /// there is empty.
    fn type_and_scope<'a>(&self, line: &'a str) -> Option<(&'a str, &'a str)> {
        let found = self.form.iter().find_map(|form| form.captures(line))?;
        let part = |number| found.get(number).map_or("", |part| part.as_str());
        let is_whole = !part(1).is_empty() && !part(3).is_empty();
        is_whole.then(|| (part(1), part(2)))
    }

    /// Whether the first line is a version and nothing else, as the programs that make a release
    /// write it. They may put `chore: ` in front of it, and ask CI to leave the commit out.
    fn is_release(&self, message: &str) -> bool {
        let line = message.lines().next().unwrap_or_default();
        let mut line = self.chore.replace(line, "").into_owned();
        for skip in &self.skip {
            line = skip.replace(&line, "").into_owned();
        }
        let line = line.trim_matches(' ');
        line.len() <= 256 && self.version.is_match(line)
    }
}

/// Without the lines that begin with the mark, and without everything from the line below which Git
/// shows the changes themselves. An empty line that is at the top then stays, and the message is
/// refused for it. What was above it can come from the command line, and Git makes that the title.
fn without_comments<'a>(
    lines: impl Iterator<Item = &'a str>,
    mark: &str,
) -> impl Iterator<Item = &'a str> {
    let changes = format!("{mark} ------------------------ >8 ------------------------");
    lines
        .take_while(move |line| *line != changes)
        .filter(move |line| !line.starts_with(mark))
}

fn unknown_type(kind: &str) -> Option<Problem> {
    (!TYPES.contains(&kind)).then(|| Problem::Type(kind.to_owned()))
}

fn unknown_scopes<'a>(scopes: impl Iterator<Item = &'a str>) -> impl Iterator<Item = Problem> {
    scopes
        .filter(|scope| !SCOPES.contains(scope))
        .map(|scope| Problem::Scope(scope.to_owned()))
}

fn length(line: &str) -> usize {
    line.encode_utf16().count()
}

/// The mark some editors put at the beginning of a file shows as nothing at all, like a space.
fn is_space(letter: char) -> bool {
    letter.is_whitespace() || letter == '\u{feff}'
}

/// Looks at the message in a file, at every commit of a range, or at the title of a pull request.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let rules = Rules::new()?;
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match arguments.as_slice() {
        ["--from", from, "--to", to] => {
            let commits = commits(root, from, to)?;
            let judged = commits.iter().map(|(name, message)| {
                let first = message.trim_start().lines().next().unwrap_or_default();
                (format!("{name} \"{first}\""), rules.problems(message, None))
            });
            judge(
                judged,
                &format!("`git rebase --interactive {from}` rewords a commit."),
            )?;
            println!("commit-message: {} commits are in form.", commits.len());
            Ok(())
        }
        ["--pull-request", repository, number] => {
            let title = title(repository, number)?;
            judge(
                [(format!("\"{title}\""), rules.title_problems(&title))],
                "edit the title of the pull request, and this looks at it again.",
            )?;
            println!("commit-message: the title is in form.");
            Ok(())
        }
        [file] if !file.starts_with("--") => {
            let message = fs::read(root.join(file))
                .map_err(|error| Failure::CouldNotRun(format!("{file}: {error}")))?;
            let message = String::from_utf8_lossy(&message);
            let problems = rules.problems(&message, Some(&comment_mark(root)?));
            judge(
                [("The message".to_owned(), problems)],
                &format!(
                    "nothing was committed. Commit again with `--edit --file=\"{}\"` to go on with \
                     this message.",
                    root.join(file).display()
                ),
            )
        }
        _ => Err(Failure::CouldNotRun(
            "usage: cargo xtask commit-message <file>\n\
             \x20   or: cargo xtask commit-message --from <commit> --to <commit>\n\
             \x20   or: GITHUB_TOKEN=... cargo xtask commit-message --pull-request <owner/repo> \
             <number>"
                .to_owned(),
        )),
    }
}

/// Says what is wrong with each of these, and fails when one of them is refused.
fn judge(
    judged: impl IntoIterator<Item = (String, Vec<Problem>)>,
    remedy: &str,
) -> Result<(), Failure> {
    let mut said = String::new();
    let mut is_refused = false;
    for (name, problems) in judged {
        let verdict = if problems.iter().any(Problem::is_refused) {
            is_refused = true;
            "is refused"
        } else if problems.is_empty() {
            continue;
        } else {
            "could be better"
        };
        let mut say = |line: String| {
            // What is quoted from a message stays on one line, whatever characters are in it.
            said.push_str(&line.replace(char::is_control, " "));
            said.push('\n');
        };
        say(format!("{name} {verdict}:"));
        for problem in problems {
            say(format!("  - {problem}"));
        }
    }
    if is_refused {
        return Err(Failure::Found(format!("{said}commit-message: {remedy}")));
    }
    print!("{said}");
    Ok(())
}

/// What Git puts in front of a comment. Everybody can set it for themselves.
fn comment_mark(root: &Path) -> Result<String, Failure> {
    let mut git = Command::new("git");
    git.current_dir(root)
        .args(["stripspace", "--comment-lines"]);
    let comment = feed(&mut git, b"x")
        .map_err(|why| Failure::CouldNotRun(format!("git stripspace: {why}")))?;
    let comment = String::from_utf8_lossy(&comment);
    Ok(comment.trim_end_matches(" x\n").to_owned())
}

/// The commits that are in one and not in the other, each with its short name and its message.
fn commits(root: &Path, from: &str, to: &str) -> Result<Vec<(String, String)>, Failure> {
    if from == to {
        return Err(Failure::CouldNotRun(format!(
            "--from and --to are both {from}, so there is nothing to look at"
        )));
    }
    // Git lists the commits it has. In a clone that does not go back far enough some are missing,
    // and the list looks the same without them.
    let common = repo::git(root, &["merge-base", "--end-of-options", from, to]);
    if let Err(Failure::CouldNotRun(why)) = common {
        return Err(Failure::CouldNotRun(format!(
            "{why}\n{from} and {to} need a commit in common. If they have one, it was not fetched: \
             fetch the whole history."
        )));
    }
    let range = format!("{from}..{to}");
    let log = [
        "log",
        "-z",
        "--no-show-signature",
        "--format=%h%n%B",
        "--end-of-options",
        &range,
    ];
    let log = repo::git(root, &log)?;
    Ok(String::from_utf8_lossy(&log)
        .split_terminator('\0')
        .map(|commit| commit.split_once('\n').unwrap_or((commit, "")))
        .map(|(name, message)| (name.to_owned(), message.to_owned()))
        .collect())
}

/// The title of a pull request as it is now.
///
/// GitHub also hands a workflow the title as it was when it started. Started once more, it would go
/// on judging that one, whatever the title was changed to in the meantime.
fn title(repository: &str, number: &str) -> Result<String, Failure> {
    #[derive(Deserialize)]
    struct PullRequest {
        title: String,
    }
    let failed = |why| Failure::CouldNotRun(format!("pull request {number}: {why}"));
    let token = env::var("GITHUB_TOKEN").map_err(|_| failed("GITHUB_TOKEN is not set".into()))?;
    let authorization = format!("authorization: Bearer {token}");
    let settings = [
        ("header", "accept: application/vnd.github+json"),
        ("header", "x-github-api-version: 2022-11-28"),
        ("header", authorization.as_str()),
    ];
    let address = format!("https://api.github.com/repos/{repository}/pulls/{number}");
    let answer = curl::get(&address, &settings, LIMIT).map_err(failed)?;
    if answer.status != 200 {
        return Err(failed(format!("GitHub answered {}", answer.status)));
    }
    let pull_request: PullRequest =
        serde_json::from_str(&answer.body).map_err(|error| failed(error.to_string()))?;
    Ok(pull_request.title)
}
