//! Looking at the two apps through a real browser.
//!
//! What a page says and what a server answers is tested where it is written. This is for what only a
//! browser can show: that the working day of a practice can be walked from the first booking to the last
//! payment, that nothing runs out of a page on a telephone, that every component keeps the accessibility
//! rules, and that what a page says about speech is what the browser can do.
//!
//! A test reads like somebody telling what they do:
//!
//! ```no_run
//! # use openrunic_browser_tests::*;
//! # fn test(page: &mut Page) -> Result<(), Failure> {
//! page.open("/schedule")?;
//! page.press(&button("Find available"))?;
//! page.press(&button(matching(r"^Book \d\d:\d\d with")).first())?;
//! page.sees(&dialog("Book appointment"))
//! # }
//! ```
//!
//! The README says how the tests are run, and why the browser is driven the way it is.

mod accessibility;
mod acting;
mod answers;
mod browser;
mod connection;
mod failure;
mod find;
mod finding;
mod hearing;
/// It is what the build script does, so only its tests are left in here.
#[cfg(test)]
mod keeper;
mod kept;
mod page;
mod run;
mod snapshot;
#[cfg(test)]
mod tests;
mod told;

pub use accessibility::{Rules, Wanted};
pub use answers::{Answer, Request, StandIn};
pub use browser::Browser;
pub use failure::Failure;
pub use find::{
    Find, Words, any, button, dialog, exactly, field, heading, link, matching, role, selector, text,
};
pub use page::{Page, Received};
pub use run::{Run, Suite, Test, summary};
pub use snapshot::Area;

use std::time::Duration;

/// Who looks at a page, and on what.
#[derive(Clone, Debug)]
pub struct Situation {
    /// Where the pages are, such as `http://127.0.0.1:3100`.
    pub address: String,
    /// The width and the height of the window.
    pub size: (u32, u32),
    /// Whether they have asked their device for less movement.
    pub reduced_motion: bool,
    /// What they read, the language they know best first, such as `es-ES,es`.
    pub language: String,
    /// What the browser holds already, such as a session: names and values.
    pub cookies: Vec<(String, String)>,
    /// How long something may take to appear.
    pub patience: Duration,
    /// How long everything they do may take together, the loading of the pages included.
    pub limit: Duration,
}

impl Default for Situation {
    fn default() -> Self {
        Self {
            address: String::new(),
            size: (1280, 720),
            reduced_motion: false,
            language: "en-US".to_owned(),
            cookies: Vec::new(),
            patience: Duration::from_secs(10),
            limit: Duration::from_secs(60),
        }
    }
}
