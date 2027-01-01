//! What is in an image says what our program was built from.
//!
//! `cargo auditable` writes that into a program. Without it no scanner can see it, and an image with an old package in it
//! looks as clean as one without.

use crate::Failure;
use openrunic_ci::runner;
use serde::Deserialize;
use std::path::Path;
use std::{fs, io};

/// The list that syft makes of an image, as far as it is read here.
#[derive(Deserialize)]
struct List {
    artifacts: Vec<Artifact>,
}

#[derive(Deserialize)]
struct Artifact {
    #[serde(rename = "type")]
    kind: String,
}

/// The task. It is told where that list is, and the Dockerfile the image was built from.
pub fn run(_root: &Path, arguments: &[String]) -> Result<(), Failure> {
    let [list, dockerfile] = arguments else {
        let why = "it needs the list that syft has made of an image, and the Dockerfile of it.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    };
    let read = || -> io::Result<List> { Ok(serde_json::from_str(&fs::read_to_string(list)?)?) };
    let artifacts = read()
        .map_err(|error| Failure::CouldNotRun(format!("{list}: {error}")))?
        .artifacts;
    let is_crate = |artifact: &&Artifact| artifact.kind == "rust-crate";
    let crates = artifacts.iter().filter(is_crate).count();
    println!("{crates} Rust packages, and {} in all", artifacts.len());
    if crates > 0 {
        return Ok(());
    }
    let what = "Nothing in the image says what our program was built from.";
    runner::error_in(dockerfile, what);
    let how = "image-contents: it does when the program is built with `cargo auditable`.";
    Err(Failure::Found(how.to_owned()))
}
