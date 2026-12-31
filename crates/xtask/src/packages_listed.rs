//! Every package of `Cargo.lock` is on the list of what this is made of.
//!
//! A package that is not on the list is never looked at, and nothing is ever found in it. Those that have a source come
//! from somebody else. Our own have none, and syft leaves them out.

use crate::Failure;
use openrunic_ci::runner;
use regex::Regex;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::Path;
use std::{fs, io};

/// The whole of a lock file, as cargo writes it.
const LAYOUT: &str = concat!(
    r#"^(#.*\n)*version = [0-9]+\n"#,
    r#"(\n\[\[(package|patch\.unused)\]\]\nname = "[^"]+"\nversion = "[^"]+"\n"#,
    r#"(source = "[^"]+"\n)?(checksum = "[^"]+"\n)?(dependencies = \[\n( "[^"]+",\n)+\]\n)?)+$"#
);

/// A list in the form of SPDX, as far as it is read here.
#[derive(Deserialize)]
struct List {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    /// A list may leave it out.
    #[serde(default, rename = "versionInfo")]
    version: String,
}

/// The task. It is told where the list is.
pub fn run(root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let [list] = arguments else {
        let why = "it needs the list that syft has made of this folder, as SPDX in JSON.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    };
    let could_not = |file, error| Failure::CouldNotRun(format!("{file}: {error}"));
    let lock = fs::read_to_string(root.join("Cargo.lock"))
        .map_err(|error| could_not("Cargo.lock", error))?;
    let locked = with_a_source(&lock)?;
    let read = || -> io::Result<List> { Ok(serde_json::from_str(&fs::read_to_string(list)?)?) };
    let listed = read().map_err(|error| could_not(list, error))?.packages;
    let listed = listed
        .into_iter()
        .map(|Package { name, version }| format!("{name} {version}"))
        .collect();
    let missing: Vec<_> = locked.difference(&listed).map(String::as_str).collect();
    if missing.is_empty() {
        println!(
            "packages-listed: all {} packages of Cargo.lock that have a source are on the list.",
            locked.len()
        );
        return Ok(());
    }
    runner::error("These packages of Cargo.lock are not on the list of what this is made of.");
    Err(Failure::Found(missing.join("\n")))
}

/// Each package of a lock file that has a source, by its name and its version.
fn with_a_source(lock: &str) -> Result<BTreeSet<String>, Failure> {
    // cargo takes one in any layout, with `--locked` as well. A package that is written in another way than cargo does it
    // would not be seen here, and nobody would hear that it is not on the list.
    if !Regex::new(LAYOUT)?.is_match(lock) {
        let why = "Cargo.lock is not laid out as cargo does it, so this cannot read it. \
                   `cargo check` writes it again.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    let package = Regex::new(r#"name = "([^"]+)"\nversion = "([^"]+)"\nsource = "#)?;
    let packages: BTreeSet<_> = package
        .captures_iter(lock)
        .map(|package| {
            let (_, [name, version]) = package.extract();
            format!("{name} {version}")
        })
        .collect();
    if packages.is_empty() {
        let why = "Cargo.lock names no package from somebody else. There are some, so this did not \
                   read it right.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    Ok(packages)
}
