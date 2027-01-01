//! Every Dockerfile that is here, for a workflow that has a job for each of them.
//!
//! It asks Git and has no list of its own, so an image that is added later is scanned without anybody thinking of it.

use crate::{Failure, repo};
use openrunic_ci::runner;
use serde_json::{Value, json};
use std::path::Path;

/// The task. The jobs are made from the output `images`. There, `name` is what the image, its reports and what is found in
/// it are called. Docker takes no capital in that, and the name of a file no slash.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let files = repo::tracked_files(root)?;
    let dockerfiles = files.iter().filter(|path| {
        let is_one = path.ends_with("Dockerfile") || path.contains("Dockerfile.");
        is_one && !path.ends_with(".dockerignore")
    });
    let images = dockerfiles.map(|path| {
        let name = path.to_ascii_lowercase().replace(['/', '.'], "-");
        json!({ "dockerfile": path, "name": name })
    });
    let images: Vec<_> = images.collect();
    if images.is_empty() {
        let why =
            "Git tracks no Dockerfile. There are some, so this did not look in the right place.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    let images = Value::from(images).to_string();
    println!("{images}");
    runner::output("images", &images)?;
    Ok(())
}
