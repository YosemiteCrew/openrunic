//! The workflows and the actions of this repository, read the way GitHub and its shell read them.
//!
//! `only_rust.rs` and `pipelines.rs` hold them to something, and neither would hear of a step that is passed over here. So
//! a file is read as YAML, in whatever form somebody has written it, and what a step runs is split into commands as Bash
//! does it. What cannot be read is a finding.

use crate::{Failure, yaml};
use serde_json::{Map, Value};
use std::iter::Peekable;
use std::str::Chars;

/// Where they are.
const FOLDERS: [&str; 2] = [".github/workflows/", ".github/actions/"];

/// A workflow or an action.
pub struct File {
    /// Its path from the root.
    pub path: String,
    /// Everything that it says.
    pub about: Map<String, Value>,
    /// Its jobs. The steps of an action are in one that has no name.
    pub jobs: Vec<Job>,
}

/// A job of a workflow.
pub struct Job {
    /// What the other jobs call it.
    pub id: String,
    /// Everything that is said about it.
    pub about: Map<String, Value>,
    /// What it does, one after the other.
    pub steps: Vec<Step>,
}

/// A step of a job.
pub struct Step {
    /// Its name, or nothing when it has none.
    pub name: String,
    /// Where somebody finds it.
    pub place: String,
    /// Everything that is said about it.
    pub about: Map<String, Value>,
    /// What it runs, one after the other. There is nothing when it uses an action.
    pub commands: Vec<Command>,
}

/// One command of a step.
#[derive(Debug, PartialEq)]
pub struct Command {
    /// It, on one line.
    pub written: String,
    /// The program and what it is given, without the quotes. A variable stays as it is.
    pub words: Vec<String>,
    /// The first thing in it that needs a shell, or a quote that is never closed.
    pub shell: Option<char>,
}

impl Command {
    /// Whether it begins with these words, which have one space between them.
    #[must_use]
    pub fn begins(&self, words: &str) -> bool {
        begin(&self.words, words)
    }

    /// It, and the command that two of our tasks are given to run.
    #[must_use]
    pub fn and_inner(&self) -> Vec<&[String]> {
        let ours = self.words.strip_prefix(&["cargo".to_owned()]);
        let ours = ours.unwrap_or(&self.words);
        let runs_another = ["xtask each", "xtask within"].iter();
        let inner = ours.iter().position(|word| word == "--");
        let inner = inner.and_then(|at| ours.get(at + 1..));
        let inner = inner.filter(|_| runs_another.clone().any(|task| begin(ours, task)));
        [Some(self.words.as_slice()), inner]
            .into_iter()
            .flatten()
            .collect()
    }
}

/// Whether a command begins with these words, which have one space between them.
#[must_use]
pub fn begin(command: &[String], words: &str) -> bool {
    let mut command = command.iter();
    words
        .split(' ')
        .all(|word| command.next().is_some_and(|given| given == word))
}

/// What a step or a job is set to under this name, when that is text.
#[must_use]
pub fn text<'a>(about: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    about.get(name).and_then(Value::as_str)
}

/// What is set below a name, one inside the other.
#[must_use]
pub fn inside<'a>(about: &'a Map<String, Value>, names: &[&str]) -> Option<&'a Value> {
    let (first, others) = names.split_first()?;
    let first = about.get(*first);
    others
        .iter()
        .fold(first, |value, name| value.and_then(|value| value.get(name)))
}

/// Every workflow and every action among these files.
pub fn read_all(files: &[(String, String)]) -> Result<Vec<File>, Failure> {
    let is_one = |path: &str| {
        let is_yaml = path.ends_with(".yml") || path.ends_with(".yaml");
        is_yaml && FOLDERS.iter().any(|folder| path.starts_with(folder))
    };
    let (mut read_here, mut problems) = (Vec::new(), Vec::new());
    for (path, text) in files.iter().filter(|(path, _)| is_one(path)) {
        match read(path, text) {
            Ok(file) => read_here.push(file),
            Err(why) => problems.push(format!("{path}: {why}")),
        }
    }
    if problems.is_empty() {
        return Ok(read_here);
    }
    Err(Failure::Found(format!(
        "no check can read these, so nobody knows what they do:\n  {}",
        problems.join("\n  ")
    )))
}

/// Reads one, or says why nobody can tell what it does.
pub fn read(path: &str, text: &str) -> Result<File, String> {
    let Value::Object(about) = yaml::read(text)? else {
        return Err("it is no workflow and no action.".to_owned());
    };
    check_shell(&about, "it")?;
    let mut jobs = Vec::new();
    if path.starts_with(".github/workflows/") {
        for (id, job) in object(about.get("jobs"), "jobs")? {
            let job = object(Some(job), id)?;
            check_shell(job, id)?;
            let steps = match job.get("steps") {
                Some(steps) => steps_in(steps, &format!("{path}, job {id}"))?,
                None if job.contains_key("uses") => Vec::new(),
                None => return Err(format!("the job {id} has no steps.")),
            };
            jobs.push(Job {
                id: id.clone(),
                about: job.clone(),
                steps,
            });
        }
    } else {
        let runs = object(about.get("runs"), "runs")?;
        // Another one starts a container, or a program that is written in JavaScript.
        if text_of(runs, "using")? != "composite" {
            return Err("an action here is made of steps, `using: composite`.".to_owned());
        }
        let steps = runs.get("steps").ok_or("it has no steps.")?;
        jobs.push(Job {
            id: String::new(),
            about: runs.clone(),
            steps: steps_in(steps, path)?,
        });
    }
    Ok(File {
        path: path.to_owned(),
        about,
        jobs,
    })
}

fn object<'a>(value: Option<&'a Value>, name: &str) -> Result<&'a Map<String, Value>, String> {
    let value = value.and_then(Value::as_object);
    value.ok_or_else(|| format!("{name} is not there, or has nothing below it."))
}

fn text_of<'a>(about: &'a Map<String, Value>, name: &str) -> Result<&'a str, String> {
    text(about, name).ok_or_else(|| format!("{name} is not there, or is no text."))
}

/// Commands are only read here as Bash reads them, and nothing may come before them.
fn check_shell(about: &Map<String, Value>, place: &str) -> Result<(), String> {
    let shells = [
        about.get("shell"),
        inside(about, &["defaults", "run", "shell"]),
    ];
    if let Some(shell) = shells.into_iter().flatten().find(|shell| *shell != "bash") {
        return Err(format!(
            "{place} runs its commands with {shell}, and not with bash."
        ));
    }
    if inside(about, &["env", "BASH_ENV"]).is_some() {
        return Err(format!(
            "{place} has a file run before its commands, with BASH_ENV."
        ));
    }
    Ok(())
}

fn steps_in(steps: &Value, place: &str) -> Result<Vec<Step>, String> {
    let steps = steps.as_array().ok_or("its steps are no list.")?;
    let step = |(number, about): (usize, &Value)| {
        let number = number + 1;
        let about = object(Some(about), &format!("step {number}"))?;
        let name = text(about, "name").unwrap_or_default().to_owned();
        let place = match name.as_str() {
            "" => format!("{place}, step {number}"),
            name => format!("{place}, step {number} ({name})"),
        };
        check_shell(about, &place)?;
        let commands = match (about.get("run"), about.get("uses")) {
            (Some(Value::String(run)), None) => commands(run),
            (None, Some(Value::String(_))) => Vec::new(),
            _ => return Err(format!("{place} has to run something or to use an action.")),
        };
        Ok(Step {
            name,
            place,
            about: about.clone(),
            commands,
        })
    };
    steps.iter().enumerate().map(step).collect()
}

/// Splits what a step runs into its commands. A line that has nothing in it is none.
#[must_use]
pub fn commands(run: &str) -> Vec<Command> {
    let mut rest = run.chars().peekable();
    let mut commands = Vec::new();
    while rest.peek().is_some() {
        let command = next_command(&mut rest);
        if !command.written.is_empty() {
            commands.push(command);
        }
    }
    commands
}

/// Whether a backslash takes away what the next sign means. In double quotes it is one itself, unless it stands before
/// something that means something there, and in single quotes always.
fn takes_away(quote: Option<char>, next: Option<&char>) -> bool {
    next.is_some_and(|next| match quote {
        None => true,
        Some('"') => "$`\"\\\n".contains(*next),
        Some(_) => false,
    })
}

/// Whether only a shell can do what a sign asks for where it stands. `rest` is what comes after it.
fn needs_a_shell(sign: char, quote: Option<char>, rest: &Peekable<Chars>) -> bool {
    match sign {
        // The value of a variable is all that a step may ask for.
        '$' => quote != Some('\'') && !is_variable(rest.clone()),
        '`' => quote != Some('\''),
        '|' | '&' | ';' | '<' | '>' | '(' | ')' => quote.is_none(),
        _ => false,
    }
}

/// Goes past what comes next, for as long as it is this.
fn pass(rest: &mut Peekable<Chars>, is_this: impl Fn(&char) -> bool) {
    while rest.next_if(&is_this).is_some() {}
}

/// The next command. It goes up to the end of a line, where no quote is open.
fn next_command(rest: &mut Peekable<Chars>) -> Command {
    let (mut written, mut words, mut shell) = (String::new(), Vec::new(), None);
    let (mut word, mut quote): (Option<String>, Option<char>) = (None, None);
    while let Some(sign) = rest.next() {
        if sign == '\\' && takes_away(quote, rest.peek()) {
            // At the end of a line it only takes away the end of the line.
            if let Some(literal) = rest.next().filter(|literal| *literal != '\n') {
                word.get_or_insert_default().push(literal);
                written.extend([sign, literal]);
            }
            continue;
        }
        if quote.is_none() {
            if sign == '\n' {
                break;
            }
            if sign.is_ascii_whitespace() {
                words.extend(word.take());
                if !written.is_empty() && !written.ends_with(' ') {
                    written.push(' ');
                }
                continue;
            }
            // Only at the beginning of a word is it one that a person reads.
            if sign == '#' && word.is_none() {
                pass(rest, |sign| *sign != '\n');
                continue;
            }
        }
        if shell.is_none() && needs_a_shell(sign, quote, rest) {
            shell = Some(sign);
        }
        written.push(sign);
        let begun = word.get_or_insert_default();
        match quote {
            None if matches!(sign, '\'' | '"') => quote = Some(sign),
            Some(open) if open == sign => quote = None,
            _ => begun.push(sign),
        }
    }
    words.extend(word);
    Command {
        written: written.trim_end().to_owned(),
        words,
        shell: shell.or(quote),
    }
}

/// Whether what comes after a `$` is the name of a variable, with nothing that is to be done to its value.
fn is_variable(mut rest: Peekable<Chars>) -> bool {
    let has_braces = rest.next_if_eq(&'{').is_some();
    let is_letter = |sign: &char| sign.is_ascii_alphabetic() || *sign == '_';
    if rest.next_if(is_letter).is_none() {
        return false;
    }
    pass(&mut rest, |sign| is_letter(sign) || sign.is_ascii_digit());
    !has_braces || rest.next() == Some('}')
}
