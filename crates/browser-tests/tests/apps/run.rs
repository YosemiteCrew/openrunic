//! The two apps and the design system in a real browser.
//!
//! ```text
//! cargo run -p openrunic-browser-tests                 everything
//! cargo run -p openrunic-browser-tests -- phone        what has this word in its name
//! ```
//!
//! It serves the apps itself, and every scene of the day has a practice of its own. The README says what it
//! needs.

mod apps;
mod clinical_day;
mod components;
#[cfg(test)]
mod of_the_api;
mod patient_record;
mod portal;
mod portal_layout;
mod practice;
mod staff;
mod staff_layout;
mod support;

use apps::Practice;
use openrunic_browser_tests::{
    Answer, Browser, Failure, Page, Rules, Run, Situation, StandIn, Suite, Test,
};
use serde_json::Value;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use tokio::runtime::Runtime;

/// The top of the repository.
const HERE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// The setting that names the database every practice is made in.
const DATABASE: &str = "DATABASE_URL";

/// What a page is looked at on: its name in the report, and the size of its window.
type Device = (&'static str, (u32, u32));

const DESK: Device = ("desktop-1440", (1440, 900));
const TABLET: Device = ("tablet-768", (768, 1024));
const PHONE: Device = ("phone-375", (375, 812));
/// A small phone, and what is left of the window of somebody who has everything shown four times as large.
const SMALL: Device = ("small-320", (320, 640));
/// The window of the desk for somebody who has everything shown twice as large.
const TWICE: Device = ("twice-720", (720, 450));

/// What a test of the staff app needs besides a page.
pub struct Stage<'a> {
    /// The accessibility rules every screen is held against.
    pub rules: &'a Rules,
}

impl Stage<'_> {
    /// Opens a practice for a test, in which somebody with this role sits down at the page.
    pub fn practice(&self, page: &mut Page<'_>, role: &str) -> Result<Practice, Failure> {
        let practice = self.practice_with(&[])?;
        practice.sits_down(page, role)?;
        Ok(practice)
    }

    /// Opens a practice with these settings.
    pub fn practice_with(&self, settings: &[(&str, &str)]) -> Result<Practice, Failure> {
        Practice::new(settings)
    }
}

fn main() -> ExitCode {
    let words: Vec<String> = env::args().skip(1).collect();
    let Err(failure) = run(&words) else {
        return ExitCode::SUCCESS;
    };
    eprintln!("\n{failure}");
    ExitCode::from(match failure {
        Failure::Found(_) => 1,
        _ => 2,
    })
}

fn run(words: &[String]) -> Result<(), Failure> {
    let target = env::var_os("CARGO_TARGET_DIR");
    let target = target.map_or(PathBuf::from(HERE).join("target"), PathBuf::from);
    let is_in_the_pipeline = env::var("CI").as_deref() == Ok("true");

    let browser = Browser::installed()?;
    let rules = Rules::fetch(&target.join("accessibility-rules"))?;
    let stage = Stage { rules: &rules };
    let api = StandIn::start(|_| Answer::json(404, &Value::Null))?;
    let switches = [
        // Without this, a browser on Linux does not ask the computer for voices.
        "--enable-speech-dispatcher",
        // A gallery may be a folder. The accessibility rules read the stylesheet of a page, and a page
        // that is a file may not read another one without this.
        "--allow-file-access-from-files",
    ];
    let mut browser = Browser::start(&browser, &switches)?;
    let gallery = env::var("OPENRUNIC_E2E_GALLERY_URL");
    let examples = match &gallery {
        Ok(gallery) => components::examples(&mut browser, gallery)?,
        Err(_) => Vec::new(),
    };

    let mut of_staff = Vec::new();
    for device in [DESK, TABLET, PHONE] {
        of_staff.push(suite("clinical-day", device, clinical_day::tests(&stage)));
        of_staff.push(suite("layout", device, staff_layout::tests(&stage)));
        of_staff.push(suite("staff", device, staff::tests(&stage)));
    }
    of_staff.push(in_spanish(suite(
        "layout",
        SMALL,
        staff_layout::tests_in_spanish(&stage),
    )));
    let at_home = ("portal", (1280, 720));
    let mut of_patients = vec![
        suite("portal", at_home, portal::tests(&api)),
        suite("portal-answer", PHONE, portal::answers(&api)),
        suite("portal-answer", TWICE, portal::answers(&api)),
        suite("portal-layout", DESK, portal_layout::tests(&api)),
        suite("portal-screens", DESK, portal_layout::screens(&api)),
        suite("portal-screens", PHONE, portal_layout::screens(&api)),
        in_spanish(suite("portal-screens", SMALL, portal_layout::screens(&api))),
    ];
    let look_at = |device| suite("components", device, components::tests(&rules, &examples));
    let mut of_components: Vec<_> = [DESK, PHONE].map(look_at).into();
    if gallery.is_err() {
        println!("No component is looked at, because OPENRUNIC_E2E_GALLERY_URL names no gallery.");
    }
    for suites in [&mut of_staff, &mut of_patients, &mut of_components] {
        select(suites, words);
    }
    let runtime = Runtime::new().map_err(|why| Failure::CouldNotRun(why.to_string()))?;
    if !of_patients.is_empty() {
        let (address, cookies) = apps::portal(&runtime, &api.address())?;
        for suite in &mut of_patients {
            suite.situation.address.clone_from(&address);
            suite.situation.cookies.clone_from(&cookies);
        }
    }
    let run = Run {
        results: target.join("browser-tests"),
        attempts: if is_in_the_pipeline { 2 } else { 1 },
        annotates: is_in_the_pipeline,
        // The address of a database can have a password in it.
        private: Vec::from_iter(env::var(DATABASE).map(|address| (DATABASE.to_owned(), address))),
    };
    let suites = [of_staff, of_patients, of_components];
    let suites: Vec<_> = suites.into_iter().flatten().collect();
    let went = run.all(&mut browser, &suites);
    run.keeps_what_is_private()?;
    went
}

fn suite<'a>(name: &str, (device, size): Device, tests: Vec<Test<'a>>) -> Suite<'a> {
    Suite {
        name: name.to_owned(),
        project: device.to_owned(),
        situation: Situation {
            size,
            // With this the design system shows every change at once, so nothing is looked at while it is
            // still moving.
            reduced_motion: true,
            ..Situation::default()
        },
        tests,
    }
}

/// The same for somebody who reads Spanish, which has the longer words.
fn in_spanish(mut suite: Suite<'_>) -> Suite<'_> {
    suite.situation.language = "es".to_owned();
    suite
}

/// Leaves the tests that have one of these words in their name, or all of them if there are none.
fn select(suites: &mut Vec<Suite<'_>>, words: &[String]) {
    for Suite {
        name,
        project,
        tests,
        ..
    } in suites.iter_mut()
    {
        tests.retain(|test| {
            let name = format!("{project} {name}: {}", test.name());
            words.is_empty() || words.iter().any(|word| name.contains(word.as_str()))
        });
    }
    suites.retain(|suite| !suite.tests.is_empty());
}
