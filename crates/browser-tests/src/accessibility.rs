//! Whether everybody can use a page, as far as rules can tell.

use crate::Failure;
use crate::find::tidy;
use crate::finding::beginning;
use crate::page::Page;
use crate::told::{list, word};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};
use sha2::{Digest, Sha512};
use std::fs;
use std::path::Path;
use std::process::Command;

/// Which release of axe-core has the rules, and what its package has to be, to the byte.
const VERSION: &str = "4.13.0";
const CHECKSUM: &str =
    "UzGt8zg7Ny8djbYMhxl2zuEevVa7r2gJjYY5Lwr1xM7+XU2nd6CkIWFTVcCIbAP63vSz71NaVyyuSk9lHKcy0A==";

/// How many of the elements with the same problem are shown.
const SHOWN: usize = 3;

/// The rules, as the script that checks a page.
///
/// The script is not kept in the repository. It is fetched when it is first needed, and it is never
/// used unless it is the one the checksum was made of.
pub struct Rules {
    script: String,
}

/// Which rules count on a page, and which of them are known not to hold and why.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    /// The sets of rules, by the names axe has for them, such as `wcag21aa`. All of them if this is
    /// empty.
    pub sets: Vec<String>,
    /// A rule that only looks at what a selector picks: the name of the rule, and the selector.
    pub narrowed: Vec<(String, String)>,
    /// The name of a rule, and why breaking it does not fail a test. What breaks it is in the report all
    /// the same, with this reason.
    pub tolerated: Vec<(String, String)>,
}

impl Rules {
    /// Takes the rules from this folder, and fetches them into it if they are not there.
    pub fn fetch(folder: &Path) -> Result<Self, Failure> {
        let package = folder.join(format!("axe-core-{VERSION}.tgz"));
        if !fs::read(&package).is_ok_and(|bytes| is_genuine(&bytes)) {
            let from = format!("https://registry.npmjs.org/axe-core/-/axe-core-{VERSION}.tgz");
            Self::fetch_from(&from, &package)?;
        }
        let script = output(
            Command::new("tar")
                .args(["-xzOf"])
                .arg(&package)
                .arg("package/axe.min.js"),
        )?;
        Ok(Self {
            script: String::from_utf8_lossy(&script).into_owned(),
        })
    }

    fn fetch_from(address: &str, package: &Path) -> Result<(), Failure> {
        // Without `--disable`, which has to come first, what somebody has in their own configuration
        // file would change what is fetched.
        let options = "--disable --silent --show-error --fail --location --proto =https \
                       --connect-timeout 15 --max-time 120 --retry 3";
        let bytes = output(Command::new("curl").args(options.split(' ')).arg(address))?;
        if !is_genuine(&bytes) {
            return Err(Failure::CouldNotRun(format!(
                "{address} is not what the checksum of the accessibility rules was made of"
            )));
        }
        // Written beside its place and then moved there, so that nobody reads half of it.
        let part = package.with_extension(format!("part-{}", std::process::id()));
        fs::create_dir_all(package.parent().unwrap_or(Path::new(".")))
            .and_then(|()| fs::write(&part, bytes))
            .and_then(|()| fs::rename(&part, package))
            .map_err(|error| {
                Failure::CouldNotRun(format!("{} cannot be written: {error}", package.display()))
            })
    }
}

fn is_genuine(package: &[u8]) -> bool {
    BASE64_STANDARD.encode(Sha512::digest(package)) == CHECKSUM
}

/// What a program prints, or why there are no rules.
fn output(program: &mut Command) -> Result<Vec<u8>, Failure> {
    let could_not =
        |why: String| Failure::CouldNotRun(format!("the accessibility rules cannot be had: {why}"));
    let ended = program
        .output()
        .map_err(|error| could_not(error.to_string()))?;
    match ended.status.success() {
        true => Ok(ended.stdout),
        false => Err(could_not(
            String::from_utf8_lossy(&ended.stderr).trim().to_owned(),
        )),
    }
}

/// Waits for what moves and comes to an end. A dialog that is still fading in is paler than anybody will
/// see it a moment later. What moves for ever, such as the sign that something is loading, is left alone.
const ARRIVED: &str = "Promise.all(document.getAnimations().filter(one=>one.playState==='running'&&\
     one.effect.getComputedTiming().endTime<Infinity).map(one=>one.finished.catch(()=>null)))\
     .then(all=>all.length)";

impl Page<'_> {
    /// Checks the page as it is once everything on it has arrived, and calls it by this name.
    ///
    /// A broken rule does not end the test. It fails at the end, so that a test says everything that is
    /// wrong and not only the first thing: a colour that is too pale on the first screen would
    /// otherwise look like a working day that cannot be finished.
    pub fn check_accessibility(
        &mut self,
        screen: &str,
        rules: &Rules,
        wanted: &Wanted,
    ) -> Result<(), Failure> {
        self.note(&format!("check whether everybody can use {screen}"));
        let narrowed: Vec<Value> = wanted
            .narrowed
            .iter()
            .map(|(rule, selector)| json!({ "id": rule, "selector": selector }))
            .collect();
        let settings = json!({ "rules": narrowed });
        let options = match wanted.sets.is_empty() {
            true => json!({ "resultTypes": ["violations"] }),
            false => json!({
                "resultTypes": ["violations"],
                "runOnly": { "type": "tag", "values": wanted.sets },
            }),
        };
        self.apart(&rules.script)?;
        self.apart(ARRIVED)?;
        let check = format!(
            "axe.reset(),axe.configure({settings}),\
             axe.run(document,{options}).then(found=>found.violations)"
        );
        let broken = self.apart(&check)?;
        let mut known = Vec::new();
        let mut failing = Vec::new();
        for rule in list(&broken, "") {
            let mut tolerated = wanted.tolerated.iter();
            match tolerated.find(|(name, _)| word(rule, "/id") == name) {
                Some((name, why)) => known.push(json!({ "rule": name, "why": why })),
                None => failing.push(rule),
            }
        }
        self.notes
            .push(json!({ "screen": screen, "broken": broken, "tolerated": known }));
        if !failing.is_empty() {
            let failing: Vec<String> = failing.into_iter().map(description).collect();
            self.hearing.object(format!(
                "not everybody can use \"{screen}\":\n\n{}\n\nEach one is a person who cannot use \
                 this screen.",
                failing.join("\n\n")
            ));
        }
        Ok(())
    }
}

/// What is wrong, how bad it is, where, and what to do. The name of a rule alone sends whoever reads it
/// to a search engine.
fn description(rule: &Value) -> String {
    let elements = list(rule, "/nodes");
    let mut lines = vec![
        format!("  {}: {}", word(rule, "/impact"), word(rule, "/help")),
        format!(
            "    rule {} ({} elements)",
            word(rule, "/id"),
            elements.len()
        ),
    ];
    for element in elements.iter().take(SHOWN) {
        let markup = beginning(word(element, "/html"), 160);
        lines.push(format!("      {markup}"));
        let why = tidy(word(element, "/failureSummary"));
        lines.push(format!("        {why}"));
    }
    lines.join("\n")
}
