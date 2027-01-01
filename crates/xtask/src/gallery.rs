//! Every component of the design system can be looked at in its gallery.
//!
//! The gallery is what CI opens in a real browser, to see that a component is drawn, that nothing runs
//! out of it and that everybody can use it. About one that it does not show, nobody learns anything. So
//! this holds it against the library: what a page can put into its markup has an example there.

use crate::{Failure, blobs};
use regex::Regex;
use std::collections::BTreeSet;
use std::path::Path;

/// Where the components are, and below them their gallery.
const COMPONENTS: &str = "crates/ui/src/";
const GALLERY: &str = "crates/ui/src/gallery/";

/// Compares the two as they are staged.
///
/// They are read in the form in which they are written here. A component that has another form in the
/// gallery is reported as missing, so nothing is passed over there without a word.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    // What other crates can use, and what can be written into markup. A component is both.
    let public = Regex::new(r"(?m)^pub (?:struct|enum) (\w+)")?;
    let written = Regex::new(r"\bToHtml for (\w+)")?;
    // With a story in it. The browser is given the stories, so one without any is not looked at.
    let example = Regex::new(
        r#"\bComponent \{\s*group: "[^"]*",\s*name: "(\w+)",\s*about: "[^"]*",\s*stories: vec!\[\s*\w"#,
    )?;

    let mut files = blobs::tracked(root)?;
    files.retain(|file| file.path.starts_with(COMPONENTS) && file.path.ends_with(".rs"));
    let (mut types, mut drawn, mut shown) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for (file, text) in files.iter().zip(blobs::texts(root, &files)?) {
        let text = text.unwrap_or_default();
        let names = |pattern: &Regex| {
            let found = pattern.captures_iter(&text);
            let names = found.filter_map(|found| Some(found.get(1)?.as_str().to_owned()));
            names.collect::<Vec<_>>()
        };
        if file.path.starts_with(GALLERY) {
            shown.extend(names(&example));
        } else {
            types.extend(names(&public));
            drawn.extend(names(&written));
        }
    }
    let components: Vec<_> = types.intersection(&drawn).collect();
    if components.is_empty() {
        return Err(Failure::CouldNotRun(format!(
            "there is no component in {COMPONENTS}, so this did not look in the right place."
        )));
    }
    let missing: Vec<_> = components
        .iter()
        .filter(|name| !shown.contains(**name))
        .map(|name| name.as_str())
        .collect();
    if missing.is_empty() {
        println!(
            "gallery: each of the {} components has an example.",
            components.len()
        );
        return Ok(());
    }
    Err(Failure::Found(format!(
        "gallery: nobody can look at these, and no browser tests them:\n  {}\n\
         Add an example of each to {GALLERY}stories.",
        missing.join("\n  ")
    )))
}
