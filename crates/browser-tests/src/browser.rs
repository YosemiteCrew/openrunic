//! A browser that belongs to a test run.

use crate::connection::{ANSWERS_WITHIN, Connection, STARTS_WITHIN, answer, silent};
use crate::kept::Kept;
use crate::page::Page;
use crate::told::{at, word};
use crate::{Failure, Situation};
use serde_json::{Value, json};
use std::env;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Where an installed browser usually is.
const PLACES: &[&str] = &[
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
];

/// How it is started.
const SWITCHES: &[&str] = &[
    "--headless=new",
    "--remote-debugging-pipe",
    "--no-first-run",
    // It keeps to itself: it neither asks for the keychain of whoever sits here nor looks for updates.
    "--use-mock-keychain",
    "--password-store=basic",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-default-apps",
    "--disable-extensions",
    "--disable-sync",
    "--disable-breakpad",
    // A page gets the same width and the same colours on every computer.
    "--hide-scrollbars",
    "--force-color-profile=srgb",
    "--mute-audio",
    // Without a screen a browser says that nobody has a mouse, and a page then hides what appears
    // under a pointer.
    "--blink-settings=primaryHoverType=2,availableHoverTypes=2,primaryPointerType=4,availablePointerTypes=4",
    // It is as quick in the background as in front.
    "--disable-background-timer-throttling",
    "--disable-backgrounding-occluded-windows",
    "--disable-renderer-backgrounding",
];

/// A browser of its own for a test run: it starts empty, and nothing of it is left afterwards.
pub struct Browser {
    pub(crate) connection: Connection,
    pub(crate) name: String,
}

impl Browser {
    /// The browser of this computer, or the one `OPENRUNIC_E2E_BROWSER` names.
    pub fn installed() -> Result<PathBuf, Failure> {
        let named = env::var("OPENRUNIC_E2E_BROWSER");
        let places = match &named {
            Ok(named) => &[named.as_str()],
            Err(_) => PLACES,
        };
        let found = places
            .iter()
            .map(PathBuf::from)
            .find(|place| place.is_file());
        found.ok_or_else(|| {
            Failure::CouldNotRun(format!(
                "there is no browser. Install Chrome, or set OPENRUNIC_E2E_BROWSER to where one is. \
                 Looked for {}",
                places.join(", ")
            ))
        })
    }

    /// Starts one, with these switches besides the usual ones.
    pub fn start(program: &Path, switches: &[&str]) -> Result<Self, Failure> {
        let profile = env::temp_dir().join(format!("openrunic-browser-{}", unique()));
        let mut arguments = vec![format!("--user-data-dir={}", profile.display())];
        arguments.extend(SWITCHES.iter().chain(switches).map(|&switch| switch.into()));
        arguments.push("about:blank".to_owned());
        let browser = Kept::start(&profile, program.as_os_str(), &arguments)
            .map_err(|error| Failure::CouldNotRun(format!("the browser did not start: {error}")))?;
        let mut browser = Self {
            connection: Connection::new(browser),
            name: String::new(),
        };
        let version = browser.ask_within(STARTS_WITHIN, "Browser.getVersion", json!({}))?;
        // A page is not told that nobody is looking.
        browser.name = word(&version, "/userAgent").replace("Headless", "");
        Ok(browser)
    }

    /// What it calls itself towards a server.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Opens an empty page that shares nothing with any other.
    pub fn open(&mut self, situation: &Situation) -> Result<Page<'_>, Failure> {
        Page::new(self, situation)
    }

    /// Tells the browser itself to do something, and waits for its answer.
    pub(crate) fn ask(&mut self, method: &str, parameters: Value) -> Result<Value, Failure> {
        self.ask_within(ANSWERS_WITHIN, method, parameters)
    }

    pub(crate) fn ask_within(
        &mut self,
        patience: Duration,
        method: &str,
        parameters: Value,
    ) -> Result<Value, Failure> {
        let number = self.connection.send(None, method, parameters)?;
        let until = Instant::now() + patience;
        while let Some(message) = self.connection.next(until)? {
            if *at(&message, "/id") == number {
                return answer(method, &message).map_err(Failure::CouldNotRun);
            }
        }
        Err(silent(method, patience))
    }
}

/// A name no other run on this computer uses at the moment.
pub(crate) fn unique() -> String {
    // Two that start at once can read the same time from the clock.
    static BEFORE: AtomicUsize = AtomicUsize::new(0);
    let before = BEFORE.fetch_add(1, Ordering::Relaxed);
    let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
    format!("{}-{}-{before}", std::process::id(), now.as_nanos())
}
