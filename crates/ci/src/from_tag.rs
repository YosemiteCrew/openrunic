//! A run that publishes something for a tag was started from that tag.
//!
//! It builds and describes the commit it runs on. Started from anywhere else, it would give the name of a release to
//! other code than was released.

use crate::Failure;
use crate::runner::needed;

/// The task. It is told the tag that the run is about.
pub fn run(arguments: &[String]) -> Result<(), Failure> {
    let [tag] = arguments else {
        return Err(Failure::CouldNotRun("it needs one tag.".to_owned()));
    };
    let (started, tag) = (needed("GITHUB_REF")?, format!("refs/tags/{tag}"));
    if started == tag {
        return Ok(());
    }
    Err(Failure::Found(format!(
        "This run was started from {started}. Start it from {tag}."
    )))
}
