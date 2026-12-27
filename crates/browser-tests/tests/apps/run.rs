//! The two apps and the design system in a real browser.
//!
//! ```text
//! cargo run -p openrunic-browser-tests                 everything
//! cargo run -p openrunic-browser-tests -- phone        what has this word in its name
//! ```
//!
//! It starts what it needs and stops it again. The README says which settings point it at an app that
//! runs already.

mod apps;
mod clinical_day;
mod components;
#[cfg(test)]
mod of_the_api;
mod patient_record;
mod portal;
mod portal_layout;
mod practice;
mod required_routes;
mod staff_layout;
mod support;

use openrunic_browser_tests::{
    Answer, Browser, Failure, Rules, Run, Situation, StandIn, Suite, Test,
};
use serde_json::Value;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

/// The top of the repository.
const HERE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// What a page is looked at on: its name in the report, and the size of its window.
type Device = (&'static str, (u32, u32));

const DESK: Device = ("desktop-1440", (1440, 900));
const TABLET: Device = ("tablet-768", (768, 1024));
const PHONE: Device = ("phone-375", (375, 812));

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
    let here = PathBuf::from(HERE);
    let from = env::var_os("OPENRUNIC_E2E_FOLDER").map_or(here.clone(), PathBuf::from);
    let target = env::var_os("CARGO_TARGET_DIR").map_or(here.join("target"), PathBuf::from);
    let is_in_the_pipeline = env::var("CI").as_deref() == Ok("true");

    let browser = Browser::installed()?;
    let rules = Rules::fetch(&target.join("accessibility-rules"))?;
    let api = apps::port_named("OPENRUNIC_PORTAL_E2E_API_PORT", 0)?;
    let api = StandIn::start_at(api, |_| Answer::json(404, &Value::Null))?;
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

    let mut of_staff = vec![suite("required-routes", DESK, required_routes::tests())];
    for device in [DESK, TABLET, PHONE] {
        of_staff.push(suite("clinical-day", device, clinical_day::tests(&rules)));
        of_staff.push(suite("layout", device, staff_layout::tests()));
    }
    let at_home = ("portal", (1280, 720));
    let mut of_patients = vec![
        suite("portal", at_home, portal::tests(&api)),
        suite("portal-layout", DESK, portal_layout::tests(&api)),
        suite("portal-screens", DESK, portal_layout::screens(&api)),
        suite("portal-screens", PHONE, portal_layout::screens(&api)),
    ];
    let look_at = |device| suite("components", device, components::tests(&rules, &examples));
    let mut of_components: Vec<_> = [DESK, PHONE].map(look_at).into();
    if gallery.is_err() {
        println!("No component is looked at, because OPENRUNIC_E2E_GALLERY_URL names no gallery.");
    }
    for suites in [&mut of_staff, &mut of_patients, &mut of_components] {
        select(suites, words);
    }

    let mut started = Vec::new();
    if !of_staff.is_empty() {
        let app = apps::staff_app(&from)?;
        for suite in &mut of_staff {
            suite.situation = apps::clinician(&mut browser, &app, suite.situation.size)?;
        }
        started.push(("staff-app.log", app));
    }
    if !of_patients.is_empty() {
        let app = apps::portal(&from, &api.address())?;
        let record = patient_record::record();
        api.answers(move |request| patient_record::answer(&record, request));
        for suite in &mut of_patients {
            suite.situation = apps::patient(&mut browser, &app, suite.situation.size)?;
        }
        started.push(("portal.log", app));
    }
    let run = Run {
        results: target.join("browser-tests"),
        attempts: if is_in_the_pipeline { 2 } else { 1 },
        annotates: is_in_the_pipeline,
        private: apps::private(),
    };
    let suites = [of_staff, of_patients, of_components];
    let suites: Vec<_> = suites.into_iter().flatten().collect();
    let went = run.all(&mut browser, &suites);
    for (name, app) in &started {
        run.write(name, app.said().unwrap_or_default())?;
    }
    run.keeps_what_is_private()?;
    went
}

fn suite<'a>(name: &str, (device, size): Device, tests: Vec<Test<'a>>) -> Suite<'a> {
    Suite {
        name: name.to_owned(),
        project: device.to_owned(),
        situation: Situation {
            size,
            ..Situation::default()
        },
        tests,
    }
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
