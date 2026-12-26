//! Finds the statements in a history of migrations that destroy data, or break the version that is
//! still running while they are applied.
//!
//! openrunic is upgraded in two halves. A release may only add what a running older version can
//! ignore, and may only take something away a release after the code that used it is gone. A
//! migration that does both at once cannot be applied without downtime, and cannot be taken back.
//!
//! Nothing here forbids anything. It quotes the statement, says what it does and names the safe
//! way to the same end, so that shipping it is something a person decided.

mod changes;
mod column_type;
mod schema;
mod statements;

use std::{cell::LazyCell, fmt, fs, io::ErrorKind, path::Path};

use crate::Error;
use schema::Schema;

/// One migration, read from its folder.
#[derive(Clone, Debug)]
pub struct Migration {
    /// The name of its folder, which starts with the time it was made.
    pub name: String,
    /// What it runs.
    pub sql: String,
}

/// The ways a statement can do harm.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rule {
    /// Drops a table that an earlier migration created.
    DropTable,
    /// Drops a column of such a table.
    DropColumn,
    /// Asks for a value that rows already there do not have.
    NotNullWithoutDefault,
    /// Changes a type to one that is not known to hold everything the old one held.
    TypeNarrowing,
    /// Takes away a name that the running version uses.
    Rename,
}

impl Rule {
    fn title(self) -> &'static str {
        match self {
            Self::DropTable => "Table dropped",
            Self::DropColumn => "Column dropped",
            Self::NotNullWithoutDefault => "NOT NULL without a default",
            Self::TypeNarrowing => "Column type narrowed",
            Self::Rename => "Renamed in place",
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DropTable => "drop-table",
            Self::DropColumn => "drop-column",
            Self::NotNullWithoutDefault => "not-null-without-default",
            Self::TypeNarrowing => "type-narrowing",
            Self::Rename => "rename",
        })
    }
}

/// A statement somebody has to agree to.
#[derive(Clone, Debug)]
pub struct Finding {
    /// What is wrong with it.
    pub rule: Rule,
    /// The line of the file it starts on.
    pub line: usize,
    /// The statement itself, cut short when it is long.
    pub statement: String,
    /// What it does to the data that is there.
    pub message: String,
    /// How to get the same result safely.
    pub remedy: &'static str,
}

/// One migration, and what was found in it.
#[derive(Clone, Debug)]
pub struct Reviewed {
    /// The name of the migration.
    pub name: String,
    /// Everything found in it, in the order it would run. Without any, the migration only adds.
    pub findings: Vec<Finding>,
}

/// What was found in a whole history.
#[derive(Clone, Debug)]
pub struct Report(pub Vec<Reviewed>);

/// Reads the `migration.sql` of every folder in a folder, in the order they are applied in, which
/// is that of their names. What has no such file is not a migration, and does not stop the rest.
///
/// # Errors
///
/// When the folder or one of the files cannot be read.
pub fn read(folder: &Path) -> Result<Vec<Migration>, Error> {
    let mut migrations = Vec::new();
    for entry in fs::read_dir(folder).map_err(Error::file(folder))? {
        let entry = entry.map_err(Error::file(folder))?;
        let file = entry.path().join("migration.sql");
        match fs::read(&file) {
            Ok(sql) => migrations.push(Migration {
                name: entry.file_name().to_string_lossy().into_owned(),
                sql: String::from_utf8_lossy(&sql).into_owned(),
            }),
            Err(cause)
                if matches!(cause.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
            Err(cause) => return Err(Error::file(&file)(cause)),
        }
    }
    migrations.sort_by(|one, other| one.name.cmp(&other.name));
    Ok(migrations)
}

/// Reviews a history from its first migration to its last.
#[must_use]
pub fn lint(history: &[Migration]) -> Report {
    let mut schema = Schema::default();
    let review = |(index, migration): (usize, &Migration)| {
        let mut findings = Vec::new();
        for statement in statements::statements(&migration.sql) {
            let quoted = LazyCell::new(|| shortened(&statement.text));
            for step in changes::steps(&statement.words) {
                if let Some((rule, message, remedy)) = schema.problem(&step, index) {
                    findings.push(Finding {
                        rule,
                        line: statement.line,
                        statement: quoted.clone(),
                        message,
                        remedy,
                    });
                }
                schema.apply(step, index);
            }
        }
        Reviewed {
            name: migration.name.clone(),
            findings,
        }
    };
    Report(history.iter().enumerate().map(review).collect())
}

/// A `CREATE TABLE` of four kilobytes would fill the reviewer's screen.
fn shortened(statement: &str) -> String {
    let statement: Vec<&str> = statement.split_whitespace().collect();
    let statement = statement.join(" ");
    if statement.chars().count() <= 160 {
        return statement;
    }
    let start: String = statement.chars().take(157).collect();
    format!("{start}...")
}

impl Report {
    /// The report for a person: every statement, what it does, and what to do instead. `folder` is
    /// where the migrations are, as the reader would write it.
    #[must_use]
    pub fn describe(&self, folder: &Path) -> String {
        let all = self.0.len();
        let destructive = || {
            self.0
                .iter()
                .filter(|migration| !migration.findings.is_empty())
        };
        if destructive().next().is_none() {
            return format!(
                "Migration safety: {all} migration(s), all expand-only.\n\
                 No statement in this history destroys data or breaks a running older version."
            );
        }
        let mut report = "Migration safety: destructive statements found.\n\
            \n\
            These are not automatically wrong. They are the half of an upgrade that cannot be\n\
            rolled back, so they need a reviewer to agree the expand step already shipped.\n\n"
            .to_owned();
        for migration in destructive() {
            report.push_str(&format!("  {}  [contract]\n", migration.name));
            for finding in &migration.findings {
                report.push_str(&finding.describe(&migration.file(folder)));
            }
        }
        let findings: usize = destructive()
            .map(|migration| migration.findings.len())
            .sum();
        let destructive = destructive().count();
        let only_add = all - destructive;
        report.push_str(&format!(
            "{findings} finding(s) across {destructive} migration(s); {only_add} expand-only."
        ));
        report
    }

    /// The findings as GitHub reads them from the output of a workflow, to show each on the line it
    /// is about. They are warnings: whether the check passes is for the exit code to say, and an
    /// error on a check that passed is how people stop believing them.
    #[must_use]
    pub fn annotations(&self, folder: &Path) -> String {
        let lines = self.0.iter().flat_map(|migration| {
            let file = migration.file(folder);
            let annotation = move |finding: &Finding| finding.annotation(&file);
            migration.findings.iter().map(annotation)
        });
        lines.collect::<Vec<_>>().join("\n")
    }
}

impl Reviewed {
    fn file(&self, folder: &Path) -> String {
        let file = folder.join(&self.name).join("migration.sql");
        file.display().to_string()
    }
}

impl Finding {
    fn describe(&self, file: &str) -> String {
        let Self {
            rule,
            line,
            statement,
            message,
            remedy,
        } = self;
        let title = rule.title();
        format!(
            "    {title}  ({rule})\n      {file}:{line}\n      {statement}\n      What it does: \
             {message}\n      Instead: {remedy}\n\n"
        )
    }

    fn annotation(&self, file: &str) -> String {
        // The text ends at the first line break, so GitHub wants breaks written another way.
        let text = format!(
            "{}\n\nInstead: {}\n\n{}",
            self.message, self.remedy, self.statement
        );
        let text = text.replace('%', "%25").replace('\n', "%0A");
        let title = self.rule.title();
        format!(
            "::warning file={file},line={},title={title}::{text}",
            self.line
        )
    }
}
