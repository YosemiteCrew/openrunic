//! Whether every screen a day is walked on is there.
//!
//! A day that breaks off because a screen is missing says so late and once for each act. This says it
//! first, and names all that are missing. No screen can be left out of it: a day that skips a screen has
//! not been walked.

use crate::practice;
use crate::support::{go, has_title};
use openrunic_browser_tests::{Failure, Page, Test, exactly};

/// Where each screen is, and its title.
const SCREENS: [(&str, &str); 11] = [
    ("/schedule", "Schedule"),
    ("/schedule/flow-board", "Flow Board"),
    (practice::CHART, practice::PATIENT),
    (practice::UNSIGNED_VISIT, "Visit note"),
    ("/orders/new", "New order"),
    ("/results", "Results"),
    ("/billing/charges", "Fee sheet"),
    ("/billing/claims", "Claim workbench"),
    ("/billing/remittance", "Remittance"),
    ("/billing/payments", "Payments"),
    ("/admin/audit", "Audit trail"),
];

/// A test for each screen.
pub fn tests<'a>() -> Vec<Test<'a>> {
    let tests = SCREENS.iter().map(|&(path, title)| {
        Test::new(format!("{title} is at {path}"), move |page| {
            a_screen_of_the_day_is_there(page, path, title)
        })
    });
    tests.collect()
}

/// Whether a screen is where it is asked for and is the one that was meant. The answer alone does not
/// say so: a page about an error can come with the same one.
fn a_screen_of_the_day_is_there(
    page: &mut Page<'_>,
    path: &str,
    title: &str,
) -> Result<(), Failure> {
    go(page, path)?;
    let address = page.address()?;
    if !address.ends_with(path) {
        return Err(Failure::Found(format!("it leads to {address}")));
    }
    match page.receives(exactly(address))?.status {
        200 => has_title(page, title),
        status => Err(Failure::Found(format!("it answers {status}"))),
    }
}
