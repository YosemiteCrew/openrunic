//! No document that GitHub serves from the default branch names a version of openrunic.
//!
//! These documents reach people who never looked at the repository, and no step of a release edits
//! them. A version named in one is right for a single release and wrong for every one after it, and
//! nothing notices. A security policy that still calls a retired line the supported one is read by
//! exactly the person who has a vulnerability to report.
//!
//! So the check asks for no number at all and not for the right one. There is nothing to compare it
//! with: the released version is a tag, which a shallow checkout does not have, and the manifests
//! carry the version being prepared, which is another one for most of the time. A document that
//! states the rule and points at the Releases page has no release at which it becomes false.
//!
//! It is only these documents, because nearly everywhere else a version belongs. The README reports
//! the released one, the guide to verifying a release shows real image tags, and every workflow pins
//! what it runs. A check over all of that could not be kept, and its first exception would let the
//! rest back in.

use crate::{Failure, blobs};
use regex::Regex;
use std::path::Path;

/// A version as a reader recognises one.
///
/// It has three parts, because two are a release line spoken of in general, as in "a 0.2 install",
/// and these documents are supposed to say such things. The last part may be an `x`, which is how a
/// table names a line, and there may be a `v` in front, which is how a tag is spelled.
const VERSION: &str = r"(?-u:\bv?\d+\.\d+\.(?:\d+|x)\b)";

/// A place GitHub serves documents from.
struct Served {
    /// The path of one, or of a folder with a slash at the end for every one directly in it.
    place: &'static str,
    /// Why it is here. A path without a reason is the first thing somebody deletes to get a check to
    /// pass, so this is printed with every finding.
    why: &'static str,
}

const SCOPE: [Served; 3] = [
    Served {
        place: "SECURITY.md",
        why: "the Security tab serves it from the default branch, to vulnerability reporters",
    },
    Served {
        place: ".github/ISSUE_TEMPLATE/",
        why: "issue forms are served from the default branch",
    },
    Served {
        place: ".github/PULL_REQUEST_TEMPLATE.md",
        why: "the pull-request template is served from the default branch",
    },
];

impl Served {
    fn covers(&self, path: &str) -> bool {
        path.strip_prefix(self.place).is_some_and(|rest| {
            if self.place.ends_with('/') {
                !rest.contains('/')
            } else {
                rest.is_empty()
            }
        })
    }
}

/// Looks at the documents as they are staged.
///
/// Exit code 1 is also for a document that is no longer where it was, and for one that is not text.
/// Either way nobody read what this check answers for.
pub fn run(root: &Path, _arguments: &[String]) -> Result<(), Failure> {
    let version = recognises_versions(VERSION)?;
    let tracked = blobs::tracked(root)?;

    // A document that was renamed is no longer looked at, and everything else goes on looking right.
    let mut gone = String::new();
    for served in &SCOPE {
        if !tracked.iter().any(|file| served.covers(&file.path)) {
            let Served { place, why } = served;
            gone += &format!("  scope entry {place} matched no tracked file ({why})\n");
        }
    }
    if !gone.is_empty() {
        return Err(not_covered(&format!(
            "{gone}Repoint SCOPE at where the document lives now, or delete the entry."
        )));
    }

    let (files, reasons): (Vec<_>, Vec<_>) = tracked
        .into_iter()
        .filter_map(|file| {
            let served = SCOPE.iter().find(|served| served.covers(&file.path))?;
            Some((file, served.why))
        })
        .unzip();
    let texts = blobs::texts(root, &files)?;

    let mut claims = String::new();
    for ((file, why), text) in files.iter().zip(reasons).zip(texts) {
        let path = &file.path;
        let Some(text) = text else {
            return Err(not_covered(&format!(
                "  {path} is a binary blob, so nothing scanned it ({why})"
            )));
        };
        for (line, words) in (1..).zip(text.lines()) {
            // Every one on the line. Somebody told only of the first corrects it and is refused again.
            for claim in version.find_iter(words) {
                claims += &format!("  {path}:{line}  {}\n    {why}\n\n", claim.as_str());
            }
        }
    }
    if claims.is_empty() {
        let read = files.len();
        println!("version-claims: {read} default-branch document(s) name no version.");
        return Ok(());
    }
    Err(Failure::Found(format!(
        "version-claims: these name a concrete version:\n\n{claims}\
         Nothing bumps these files at release time, so the number is right for one release\n\
         and wrong for every one after it. State the rule and link the Releases page\n\
         instead of naming the version."
    )))
}

fn not_covered(what: &str) -> Failure {
    Failure::Found(format!(
        "version-claims: this guard did not run over what it claims to cover:\n{what}"
    ))
}

/// The pattern, once it has shown that it still tells a version from talk about versions.
///
/// It is the whole check. One that no longer recognises anything would call every document clean, so
/// it is tried on something known before it is believed.
pub fn recognises_versions(pattern: &str) -> Result<Regex, Failure> {
    let version = Regex::new(pattern)?;
    let is_claim = |words| version.is_match(words);
    if is_claim("0.1.x") && is_claim("api-v0.2.0") && !is_claim("0.x major") {
        return Ok(version);
    }
    Err(Failure::Found(
        "version-claims: VERSION no longer recognises a version claim".to_owned(),
    ))
}
