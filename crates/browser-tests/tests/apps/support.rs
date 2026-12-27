//! What several suites do.

use openrunic_browser_tests::{
    Failure, Page, Rules, Wanted, Words, any, exactly, heading, matching, selector,
};

/// The tests of a suite, each under the name of its function. Each gets a page and what is given.
macro_rules! tests {
    ($given:expr; $($test:ident),+ $(,)?) => {
        vec![$(openrunic_browser_tests::Test::new(
            stringify!($test).replace('_', " "),
            |page| $test(page, $given),
        )),+]
    };
}
pub(crate) use tests;

/// Goes to a page of an app, whatever is there.
pub fn go(page: &mut Page<'_>, path: &str) -> Result<(), Failure> {
    // Neither app has a picture for the tab, and a browser asks for one unprompted.
    page.tolerates("/favicon.ico answered 404")?;
    // This is how the API says that a practice has no assistant, and the portal may ask on every page.
    page.tolerates("/bff/v0/agent/tools answered 404")?;
    page.open(path)
}

/// Opens a page of an app and waits until it has fetched what it shows.
pub fn open(page: &mut Page<'_>, path: &str) -> Result<(), Failure> {
    go(page, path)?;
    // Every screen has a title. A page without one is not finished or not there, and nobody finds
    // fault with a page that is empty.
    page.sees(&selector("h1"))?;
    // While there is nothing to see yet, a message says so. A screen may take twice as long as
    // anything else.
    let loading = any("status").saying(matching("^Loading"));
    page.does_not_see(&loading)
        .or_else(|_| page.does_not_see(&loading))
}

/// Waits until a screen has this title, for whoever sees it and for whoever has it read out.
pub fn has_title(page: &mut Page<'_>, title: &str) -> Result<(), Failure> {
    page.says(&selector("h1"), exactly(title))?;
    page.sees(&heading(exactly(title)).first())
}

/// The screens with a text that is known to be too pale, and why that does not fail a test yet.
///
/// Three and not all of them, so that a fourth fails. Once the design system has a darker ground or a
/// darker text there, this list goes.
const TOO_PALE: [&str; 3] = ["Flow board", "New order", "Results"];
const WHY_TOO_PALE: &str = "the quiet colour of a text reaches 4.46 to 1 on a card that is late and \
     4.36 to 1 on a row that is selected, where 4.5 to 1 is asked for. That is for the design system \
     to change, and not for one screen.";

/// Opens a page and checks that everybody can use it before anything is done on it, so that what is
/// wrong is said of the screen that has it, and not of the one a test had reached when it gave up.
pub fn visit(page: &mut Page<'_>, path: &str, screen: &str, rules: &Rules) -> Result<(), Failure> {
    open(page, path)?;
    let sets = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"];
    let tolerated = match TOO_PALE.contains(&screen) {
        true => vec![("color-contrast".to_owned(), WHY_TOO_PALE.to_owned())],
        false => Vec::new(),
    };
    let wanted = Wanted {
        sets: sets.map(str::to_owned).into(),
        tolerated,
        ..Wanted::default()
    };
    page.check_accessibility(screen, rules, &wanted)
}

/// Waits for the message that says a step was done.
pub fn sees_message(page: &mut Page<'_>, words: impl Into<Words>) -> Result<(), Failure> {
    page.sees(&any("status").saying(words).first())
}

/// One act of the day. Whoever reads that it failed has often written neither the test nor the app, so
/// the failure names the act and not only what could not be found.
pub fn act(
    page: &mut Page<'_>,
    name: &str,
    steps: impl FnOnce(&mut Page<'_>) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let why = match steps(page) {
        Err(Failure::Found(why)) => why,
        other => return other,
    };
    // Where it was cannot always be told, as when the page has crashed. Why it failed can.
    let nowhere = |_| "(nobody can tell)".to_owned();
    let address = page.address().unwrap_or_else(nowhere);
    let title = selector("h1").first();
    let heading = match page.count(&title) {
        Ok(0) => "(there is none)".to_owned(),
        _ => page.text_of(&title).unwrap_or_else(nowhere),
    };
    Err(Failure::Found(format!(
        "THE DAY BROKE AT: {name}\n\n  screen   {address}\n  heading  {heading}\n\n{why}"
    )))
}

#[cfg(test)]
mod of_an_act {
    use super::act;
    use openrunic_browser_tests::{Browser, Failure, Situation};
    use serde_json::json;

    #[test]
    fn it_is_named_also_when_nothing_is_left_of_the_page() {
        let browser = Browser::installed().unwrap();
        let mut browser = Browser::start(&browser, &[]).unwrap();
        let mut page = browser.open(&Situation::default()).unwrap();
        let broken = act(&mut page, "1. Look", |page| {
            page.command("Page.crash", json!({})).map(drop)
        });
        let told = "THE DAY BROKE AT: 1. Look\n\n  screen   (nobody can tell)\n  \
             heading  (nobody can tell)\n\nthe page crashed";
        assert_eq!(broken, Err(Failure::Found(told.to_owned())));
    }
}
