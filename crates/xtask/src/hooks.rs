//! `hooks`: Git runs the hooks of this repository before a commit and before a push.
//!
//! No repository can do that to a clone on its own, or cloning one would mean running whatever it
//! brings. So everybody asks for it, once for each clone. The hooks find what CI finds, at a time
//! when it is still quick to put right.

use crate::Failure;
use crate::repo::git;
use std::path::Path;
use std::{fs, io};

/// Where the hooks are, seen from the top of the repository. Git looks there in every worktree, so
/// each of them runs the hooks it has checked out.
pub const FOLDER: &str = "crates/xtask/hooks";

/// What this repository set before. Nobody chose it, so it is replaced.
const FORMER: &str = ".husky/_";

/// Has Git run the hooks, unless somebody chose others.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    println!("hooks: {}.", install(root)?);
    Ok(())
}

/// Does it, and says what came of it.
fn install(root: &Path) -> Result<String, Failure> {
    // Whoever unpacks a release can do that inside a repository of their own.
    if !root.join(FOLDER).is_dir() {
        let root = root.display();
        return Ok(format!("{root} has no {FOLDER}, so nothing was installed"));
    }
    let ask = |arguments: &[&str]| {
        git(root, arguments).map(|said| String::from_utf8_lossy(&said).trim().to_owned())
    };
    let chosen = ask(&["config", "--default", "", "--get", "core.hooksPath"])?;
    match chosen.as_str() {
        FOLDER => return Ok(format!("Git runs those in {FOLDER} already")),
        FORMER => {}
        "" => {
            let folder = root
                .join(ask(&["rev-parse", "--git-common-dir"])?)
                .join("hooks");
            let shown = folder.display();
            let hooks = hooks_in(&folder)
                .map_err(|error| Failure::CouldNotRun(format!("{shown}: {error}")))?;
            if !hooks.is_empty() {
                let hooks = hooks.join(", ");
                return Err(Failure::Found(format!(
                    "hooks: somebody put {hooks} into {shown}, and Git runs the hooks of one \
                     folder only.\nTo have those of this repository instead:\n  \
                     git config core.hooksPath {FOLDER}\nTo keep the others:\n  \
                     git config core.hooksPath '{shown}'"
                )));
            }
        }
        _ => {
            return Ok(format!(
                "core.hooksPath stays '{chosen}', because somebody chose it. Those of this \
                 repository run only if the ones there call them, in {FOLDER}"
            ));
        }
    }
    git(root, &["config", "core.hooksPath", FOLDER])?;
    Ok(format!("Git runs those in {FOLDER} from now on"))
}

/// The names of the hooks in a folder. Git puts examples there, and their names have an ending.
fn hooks_in(folder: &Path) -> io::Result<Vec<String>> {
    let mut hooks = Vec::new();
    if folder.is_dir() {
        for entry in fs::read_dir(folder)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if !name.contains('.') {
                hooks.push(name);
            }
        }
    }
    hooks.sort();
    Ok(hooks)
}
