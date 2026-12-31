//! `staged-files`: what is about to be committed is formatted, and there is no secret in it.
//!
//! The `pre-commit` hook runs this. It goes by what is staged, and that is not always what is on
//! the disk: whoever stages one half of what they did to a file commits that half, and is still at
//! work on the other. So the staged contents are looked at in a folder of their own. What the
//! formatter changes there is staged in its place, and changed on the disk as well, around
//! everything that is not staged.
//!
//! Nothing is touched until all of that has worked out. After a secret, or a file that cannot be
//! read as what it says it is, everything is as it was.

use crate::repo::git;
use crate::{Failure, format, secrets};
use openrunic_ci::program::feed;
use std::collections::BTreeSet;
use std::fmt::Display;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::{env, io, mem};

/// What a commit does to one path.
struct Change {
    path: String,
    /// What was committed there, as Git writes it down: the mode of the file, a space, and the name
    /// of its contents.
    before: String,
    /// What is staged there.
    after: String,
}

/// What the formatter changed.
#[derive(Default)]
struct Formatted {
    paths: Vec<String>,
    /// The same in the words Git takes to stage them.
    entries: String,
    on_disk: Vec<OnDisk>,
    /// Those that stay as they are on the disk, because of what is not staged there.
    left_alone: Vec<String>,
}

/// What a file on the disk says before and after. What is not staged is in both.
struct OnDisk {
    path: String,
    before: Vec<u8>,
    after: Vec<u8>,
}

/// Looks at everything that is staged, and stages what the formatter made of it.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let folder = ask_git(root, &["rev-parse", "--absolute-git-dir"])?;
    let folder = folder.trim_end_matches('\n');
    let mut changes = staged(root)?;
    let is_merge = Path::new(folder).join("MERGE_HEAD").exists();
    let own = is_merge.then(|| not_merged(root)).transpose()?;
    let files: Vec<_> = changes
        .iter_mut()
        // A link and a submodule only name something else, and nothing is left of a deleted file.
        .filter(|change| change.after.starts_with("100"))
        .filter(|change| own.as_ref().is_none_or(|own| own.contains(&change.path)))
        .collect();
    if files.is_empty() {
        println!("staged-files: there is no file to look at.");
        return Ok(());
    }

    // It is in Git's own folder, where nobody can read it who cannot read the repository either.
    let folder = format!("{folder}/staged-files-{}", process::id());
    at(&folder, fs::create_dir(&folder))?;
    let formatted = look_at(root, &folder, files);
    let removed = at(&folder, fs::remove_dir_all(&folder));
    let mut formatted = formatted?;
    removed?;
    if formatted.paths.is_empty() {
        return Ok(());
    }

    stage(root, &formatted.entries, None)?;
    if let Some(index) = waiting_index() {
        stage(root, &formatted.entries, Some(&index))?;
    }
    for file in formatted.on_disk {
        let path = root.join(&file.path);
        // Whoever has it open in an editor can have saved it in the meantime.
        if fs::read(&path).is_ok_and(|there| there == file.before) {
            at(path.display(), replace(&path, &file.after))?;
        } else {
            formatted.left_alone.push(file.path);
        }
    }
    println!(
        "staged-files: formatted, and staged again: {}.",
        formatted.paths.join(", ")
    );
    if !formatted.left_alone.is_empty() {
        println!(
            "staged-files: not formatted on the disk, because of changes there that are not \
             staged: {}.",
            formatted.left_alone.join(", ")
        );
    }
    // Git looked for something to commit before it ran the hook, and does not look again.
    if !is_merge && changes.iter().all(|change| change.before == change.after) {
        return Err(Failure::Found(
            "staged-files: that is what was committed before, so there is nothing to commit."
                .to_owned(),
        ));
    }
    Ok(())
}

/// Every change that is staged.
fn staged(root: &Path) -> Result<Vec<Change>, Failure> {
    let printed = differing(root, &["diff", "--cached", "--raw", "--no-abbrev"])?;
    let mut parts = printed.split_terminator('\0');
    let mut changes = Vec::new();
    while let Some(about) = parts.next() {
        // It is `:<mode> <mode> <contents> <contents> <what happened>`, and then the path.
        let words: Vec<_> = about.trim_start_matches(':').split(' ').collect();
        let ([mode, new_mode, contents, new_contents, _], Some(path)) =
            (words.as_slice(), parts.next())
        else {
            return Err(Failure::CouldNotRun(format!(
                "git diff printed what it never prints: {about}"
            )));
        };
        changes.push(Change {
            path: path.to_owned(),
            before: format!("{mode} {contents}"),
            after: format!("{new_mode} {new_contents}"),
        });
    }
    Ok(changes)
}

/// The paths in a merge that are not simply what is being merged. The others were looked at when
/// they were committed there.
fn not_merged(root: &Path) -> Result<BTreeSet<String>, Failure> {
    let paths = differing(root, &["diff", "--cached", "--name-only", "MERGE_HEAD"])?;
    Ok(paths.split_terminator('\0').map(str::to_owned).collect())
}

/// What Git prints about a difference, with every path in full and as it is.
fn differing(root: &Path, diff: &[&str]) -> Result<String, Failure> {
    let paths = ["-z", "--no-renames", "--no-relative", "--"];
    ask_git(root, &[diff, &paths].concat())
}

/// Has the staged contents of these files looked at and formatted, in this folder.
fn look_at(root: &Path, folder: &str, files: Vec<&mut Change>) -> Result<Formatted, Failure> {
    let staged = format!("{folder}/staged");
    let names: String = files
        .iter()
        .map(|file| format!("{}\0", file.path))
        .collect();
    let prefix = format!("--prefix={staged}/");
    let checkout = ["checkout-index", "-z", "--stdin", &prefix];
    tell_git(root, &checkout, names.as_bytes(), None)?;
    let paths: Vec<_> = files
        .iter()
        .map(|file| format!("{staged}/{}", file.path))
        .collect();
    secrets::run(Path::new(&staged), &paths)?;

    let mut formatted = Formatted::default();
    for (file, path) in files.into_iter().zip(&paths) {
        let before = at(path, fs::read(path))?;
        let after = laid_out(root, &file.path, &before)?.unwrap_or_else(|| before.clone());
        if after == before {
            continue;
        }
        let mode = file.after.split(' ').next().unwrap_or_default().to_owned();
        let as_path = format!("--path={}", file.path);
        let store = ["hash-object", "-w", "--stdin", &as_path];
        let stored = tell_git(root, &store, &after, None)?;
        let staged = mem::replace(&mut file.after, format!("{mode} {}", stored.trim_end()));
        formatted
            .entries
            .push_str(&format!("{}\t{}\0", file.after, file.path));
        formatted.paths.push(file.path.clone());

        // It may be deleted there already, or behind a link, and that leads to another file.
        let on_disk = root.join(&file.path);
        let is_linked = on_disk
            .ancestors()
            .take_while(|part| *part != root)
            .any(Path::is_symlink);
        if is_linked || !on_disk.is_file() {
            continue;
        }
        let shown = on_disk.display().to_string();
        let there = at(&shown, fs::read(&on_disk))?;
        let name = ask_git(root, &["hash-object", &as_path, "--", &shown])?;
        let after = if format!("{mode} {}", name.trim_end()) == staged {
            Some(after)
        } else {
            let base = format!("{folder}/before");
            for (copy, contents) in [(&base, before), (path, after)] {
                at(copy, fs::write(copy, contents))?;
            }
            // It fails where a change that is not staged is on the same line as a formatted one, or
            // on the next. Which part of that is staged cannot be told any more.
            git(root, &["merge-file", "-q", "-p", &shown, &base, path]).ok()
        };
        let Some(after) = after else {
            formatted.left_alone.push(file.path.clone());
            continue;
        };
        // This finds out whether it can be written, while everything is still as it was.
        at(&shown, OpenOptions::new().write(true).open(&on_disk))?;
        formatted.on_disk.push(OnDisk {
            path: file.path.clone(),
            before: there,
            after,
        });
    }
    Ok(formatted)
}

/// What is in a file as its formatter writes it. Nothing when its language has none.
fn laid_out(root: &Path, path: &str, contents: &[u8]) -> Result<Option<Vec<u8>>, Failure> {
    if !path.ends_with(".rs") {
        let laid_out = format::laid_out(path, contents).transpose();
        return laid_out
            .map(|text| text.map(String::into_bytes))
            .map_err(|why| Failure::Found(format!("staged-files: {path}: {why}")));
    }
    // This one gets the text and not the file, or it would go on to the modules that are named in
    // there, and those are not here unless they are staged as well.
    let mut rustfmt = Command::new("rustfmt");
    rustfmt.current_dir(root).args(["--edition", "2024"]);
    let laid_out = feed(&mut rustfmt, contents);
    laid_out
        .map(Some)
        .map_err(|why| Failure::CouldNotRun(format!("{path}: {why}")))
}

/// Gives a file other contents all at once. When the disk is full it keeps the ones it has, and what
/// is not staged in there is nowhere else.
fn replace(file: &Path, contents: &[u8]) -> io::Result<()> {
    let new = file.with_file_name(format!("staged-files-{}", process::id()));
    let replaced = fs::write(&new, contents)
        .and_then(|()| fs::metadata(file))
        .and_then(|old| fs::set_permissions(&new, old.permissions()))
        .and_then(|()| fs::rename(&new, file));
    if replaced.is_err() {
        // Whether this works or not, why the file was not replaced is what has to be said.
        let _ = fs::remove_file(&new);
    }
    replaced
}

/// The usual index, when it is not the one that is committed.
///
/// `git commit <path>` makes an index of its own for that. The usual one has the same change in it
/// already and waits beside it, to take over when the commit is made.
fn waiting_index() -> Option<PathBuf> {
    let index = PathBuf::from(env::var_os("GIT_INDEX_FILE")?);
    let name = index.file_name()?.to_string_lossy();
    let usual = index.with_file_name("index.lock");
    // It is somewhere else when Git was told to keep it there, and nothing says where that is.
    (name.starts_with("next-index-") && usual.exists()).then_some(usual)
}

/// Stages these entries, in this index or in the one that is in use.
fn stage(root: &Path, entries: &str, index: Option<&Path>) -> Result<(), Failure> {
    let update = ["update-index", "-z", "--index-info"];
    tell_git(root, &update, entries.as_bytes(), index).map(drop)
}

/// What Git prints.
fn ask_git(root: &Path, arguments: &[&str]) -> Result<String, Failure> {
    text(git(root, arguments)?)
}

/// What Git prints when it gets this on its standard input.
fn tell_git(
    root: &Path,
    arguments: &[&str],
    input: &[u8],
    index: Option<&Path>,
) -> Result<String, Failure> {
    let mut git = Command::new("git");
    git.current_dir(root).args(arguments);
    if let Some(index) = index {
        git.env("GIT_INDEX_FILE", index);
    }
    let printed = feed(&mut git, input)
        .map_err(|why| Failure::CouldNotRun(format!("git {}: {why}", arguments.join(" "))))?;
    text(printed)
}

fn text(printed: Vec<u8>) -> Result<String, Failure> {
    String::from_utf8(printed)
        .map_err(|_| Failure::CouldNotRun("a staged file has a name that is not UTF-8".to_owned()))
}

/// Says which file or folder it is that something did not work with.
fn at<T>(path: impl Display, result: io::Result<T>) -> Result<T, Failure> {
    result.map_err(|error| Failure::CouldNotRun(format!("{path}: {error}")))
}
