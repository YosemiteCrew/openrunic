//! A migration that was merged stays as it is, and every migration is on the list of what is applied.
//!
//! A database never runs a migration a second time. If one that was merged says something else later,
//! only a new database gets to see it. The database of every practice stays as it was, with nothing to
//! say so, and every test passes, because each starts with a new database. So a mistake in a migration
//! is put right by another migration.
//!
//! A migration is known by its name and by what it says, and not by the place it is in. The folder can
//! move without a finding, and a migration that was changed on the way is still found.

use crate::blobs::{self, Tracked};
use crate::{Failure, repo};
use std::path::Path;

/// Where migrations are. The second folder is where a branch has them that was made before they moved,
/// and it can go when nothing is compared with one of those any more.
pub(crate) const FOLDERS: [&str; 2] = [
    "crates/database/migrations/",
    "packages/database/prisma/migrations/",
];

/// The file with the list of what a database is given. A migration that is not on it is applied to none.
const LIST: &str = "crates/database/src/migrate.rs";

/// The line that the list begins with.
const BEGINS: &str = "const MIGRATIONS: &[(&str, &str)] = &[\n";

/// The commit to compare with, which is `origin/dev` when none is named. A workflow that has none to
/// name gives an empty argument.
pub(crate) fn compared_with(arguments: &[String]) -> Result<&str, Failure> {
    match arguments {
        [] => Ok("origin/dev"),
        [commit] if commit.is_empty() => Ok("origin/dev"),
        // Git would take it for an option, and one of them compares a branch with itself.
        [commit] if !commit.starts_with('-') => Ok(commit),
        _ => Err(Failure::CouldNotRun(
            "name one commit to compare with, or none.".to_owned(),
        )),
    }
}

/// Compares what is staged with a commit, or with `origin/dev` when none is named.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let could_not_run = |why| Err(Failure::CouldNotRun(why));
    let other = compared_with(arguments)?;
    // Where this branch and the other one parted, and not where the other one has got to since. A
    // migration that was merged there in the meantime is not missing here.
    let parted = repo::git(root, &["merge-base", other, "HEAD"])?;
    let parted = String::from_utf8_lossy(&parted);
    // In the form that `git ls-files --stage` has, so that both are read by the same words.
    let form = "--format=%(objectmode) %(objectname) 0%x09%(path)";
    let listed = ["ls-tree", "--full-tree", "-r", "-z", form, parted.trim()];
    let then = blobs::index(&repo::git(root, &listed)?)?;
    let now = blobs::tracked(root)?;
    let (merged, here) = (migrations(&then), migrations(&now));
    // There have been migrations since the first release. With none to compare, every change would pass.
    if merged.is_empty() {
        return could_not_run(format!(
            "{other} has no migration in {}. If they have moved, this has to know where to.",
            FOLDERS.join(" or ")
        ));
    }

    let mut problems = String::new();
    for (name, contents) in &merged {
        let mut found = here.iter().filter(|(here, _)| here == name).peekable();
        if found.peek().is_none() {
            problems += &format!("  {name} is not there any more\n");
        } else if found.any(|(_, here)| here != contents) {
            problems += &format!("  {name} does not say what it said\n");
        }
    }
    if !problems.is_empty() {
        return Err(Failure::Found(format!(
            "migrations: these were merged and are not what they were:\n{problems}\
             A database that has one of them never runs it again, so every practice would keep the\n\
             tables it has while a new database gets others. Put it back as it was, and write\n\
             another migration."
        )));
    }

    let list: Vec<_> = now
        .iter()
        .filter(|file| file.path == LIST)
        .cloned()
        .collect();
    let [Some(list)] = &blobs::texts(root, &list)?[..] else {
        return could_not_run(format!(
            "{LIST} is not there, and it has the list of what a database is given."
        ));
    };
    let given = given(list)?;
    let forgotten: Vec<_> = here
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !given.contains(name))
        .collect();
    if !forgotten.is_empty() {
        return Err(Failure::Found(format!(
            "migrations: no database is given these, because {LIST} does not name them:\n  {}",
            forgotten.join("\n  ")
        )));
    }
    let is_new = |name: &str| !merged.iter().any(|(merged, _)| *merged == name);
    println!(
        "migrations: {} that were merged are what they were, and {} are new.",
        merged.len(),
        here.iter().filter(|(name, _)| is_new(name)).count()
    );
    Ok(())
}

/// The names on the list of what a database is given.
///
/// Each has a line that is exactly `migration!("<name>"),`. Between them there can be empty lines and comments
/// that begin with `//`. Anything else is refused, because it can make the lines around it count for nothing:
/// a comment that goes over several of them, for instance, or a condition.
fn given(list: &str) -> Result<Vec<&str>, Failure> {
    let parts: Vec<_> = list.split(BEGINS).collect();
    let [_, list] = parts[..] else {
        return Err(Failure::CouldNotRun(format!(
            "{LIST} has to have one list that begins with `{}`.",
            BEGINS.trim_end()
        )));
    };
    let lines = list.lines().map(str::trim).take_while(|line| *line != "];");
    let entries = lines.filter(|line| !line.is_empty() && !line.starts_with("//"));
    let names = entries.map(|line| {
        let name = line.strip_prefix("migration!(\"");
        let name = name.and_then(|name| name.strip_suffix("\"),"));
        name.ok_or_else(|| {
            Failure::CouldNotRun(format!("cannot parse the list in {LIST} - {line}"))
        })
    });
    names.collect()
}

/// The name of every migration among these files, and what Git calls its contents.
fn migrations(files: &[Tracked]) -> Vec<(&str, &str)> {
    let mut migrations = Vec::new();
    for file in files {
        let place = FOLDERS
            .iter()
            .find_map(|folder| file.path.strip_prefix(folder));
        if let Some(name) = place.and_then(|place| place.strip_suffix(".sql")) {
            let name = name.strip_suffix("/migration").unwrap_or(name);
            migrations.push((name, file.object.as_str()));
        }
    }
    migrations
}
