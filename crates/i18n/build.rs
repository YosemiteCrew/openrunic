//! Turns the files in `languages/` into the Rust code that `src/language.rs` includes. What is
//! wrong with one of them stops the build with its name and its line.

use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "src/catalogue.rs"]
mod catalogue;
#[path = "src/placeholder.rs"]
mod placeholder;
#[path = "src/plural.rs"]
mod plural;

use catalogue::File;

fn main() -> Result<(), Box<dyn Error>> {
    let folder = PathBuf::from(variable("CARGO_MANIFEST_DIR")?).join("languages");
    println!("cargo::rerun-if-changed={}", folder.display());
    let mut files = Vec::new();
    for language in names_in(&folder)? {
        let folder = folder.join(&language);
        for name in names_in(&folder)? {
            let content = read(&folder.join(&name), |path| fs::read_to_string(path))?;
            files.push(File {
                language: language.clone(),
                name,
                content,
            });
        }
    }
    match catalogue::as_rust(&files) {
        Ok(code) => fs::write(
            PathBuf::from(variable("OUT_DIR")?).join("languages.rs"),
            code,
        )?,
        Err(problems) => {
            for problem in problems {
                println!("cargo::error=crates/i18n/languages/{problem}");
            }
        }
    }
    Ok(())
}

fn variable(name: &str) -> Result<OsString, String> {
    env::var_os(name).ok_or_else(|| format!("cargo did not set {name}"))
}

/// The names of everything in a folder, in order, without what an operating system hides there.
fn names_in(folder: &Path) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for entry in read(folder, |path| fs::read_dir(path))? {
        let name = entry.map_err(|error| error.to_string())?.file_name();
        names.push(name.to_string_lossy().into_owned());
    }
    names.retain(|name| !name.starts_with('.'));
    names.sort_unstable();
    Ok(names)
}

fn read<T>(path: &Path, how: impl Fn(&Path) -> std::io::Result<T>) -> Result<T, String> {
    how(path).map_err(|error| format!("{}: {error}", path.display()))
}
