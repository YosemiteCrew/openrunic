//! What several suites do.

use openrunic_browser_tests::{
    Failure, Page, Rules, Wanted, Words, any, exactly, heading, selector,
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

/// A function for a page. It says whether a text goes on in the next line within a word or a number: between two letters or
/// digits, and without a hyphen that is seen there.
pub const IS_BROKEN: &str = "text=>{\
     const range=document.createRange(), is_part=/[\\p{L}\\p{N}]/u; let above=null, last='';\
     return [...text.data].some((letter,at)=>{\
       range.setStart(text,at); range.setEnd(text,at+1);\
       const box=[...range.getClientRects()].filter(box=>box.width>0).pop();\
       const is_within=is_part.test(last)&&is_part.test(letter); last=letter;\
       if(!box||letter==='\\u00ad') return false;\
       const is_below=above!==null&&box.top-above>2; above=box.top;\
       return is_below&&is_within;\
     });\
   }";

/// Opens a page of an app and waits until it shows what it is, and until the program in the browser has begun.
pub fn open(page: &mut Page<'_>, path: &str) -> Result<(), Failure> {
    // Neither app has a picture for the tab, and a browser asks for one unprompted.
    page.tolerates("/favicon.ico answered 404")?;
    page.open(path)?;
    // Every screen has a title. A page without one is not finished or not there, and nobody finds
    // fault with a page that is empty.
    page.sees(&selector("h1"))?;
    // Before that a button leads to a page of its own, and a choice that needs no button has to wait.
    page.wait_until("have the program in the browser", |page| {
        Ok(page.evaluate("document.querySelector('[data-client]') !== null")? == true)
    })
}

/// Waits until a screen has this title, for whoever sees it and for whoever has it read out.
pub fn has_title(page: &mut Page<'_>, title: &str) -> Result<(), Failure> {
    page.says(&selector("h1"), exactly(title))?;
    page.sees(&heading(exactly(title)).first())
}

/// Checks that everybody can use the screen that is open, before anything is done on it, so that what is wrong
/// is said of the screen that has it, and not of the one a test had reached when it gave up.
pub fn check(page: &mut Page<'_>, screen: &str, rules: &Rules) -> Result<(), Failure> {
    let sets = ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"];
    let wanted = Wanted {
        sets: sets.map(str::to_owned).into(),
        ..Wanted::default()
    };
    page.check_accessibility(screen, rules, &wanted)
}

/// Opens a page and [checks](check) it.
pub fn visit(page: &mut Page<'_>, path: &str, screen: &str, rules: &Rules) -> Result<(), Failure> {
    open(page, path)?;
    check(page, screen, rules)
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

/// Fails with these words when it does not hold.
pub fn expect(holds: bool, otherwise: &str) -> Result<(), Failure> {
    match holds {
        true => Ok(()),
        false => Err(Failure::Found(otherwise.to_owned())),
    }
}

#[cfg(test)]
mod of_a_test {
    use super::{act, visit};
    use openrunic_browser_tests::{Answer, Browser, Failure, Rules, Situation, StandIn};
    use serde_json::json;
    use std::env;
    use std::path::PathBuf;

    /// Nobody finds fault with a page that is still empty.
    #[test]
    fn a_screen_is_checked_once_it_is_there() {
        let late = StandIn::start(|_| {
            Answer::html(
                "<!doctype html><html lang=en data-client><title>A page</title><main></main><script>
                 setTimeout(()=>document.querySelector('main').innerHTML=
                 '<h1>Late</h1><img src=data:,>',1000)</script>",
            )
        })
        .unwrap();
        let situation = Situation {
            address: late.address(),
            ..Situation::default()
        };
        let target = env::var_os("CARGO_TARGET_DIR");
        let target = target.map_or(PathBuf::from(crate::HERE).join("target"), PathBuf::from);
        let rules = Rules::fetch(&target.join("accessibility-rules")).unwrap();
        let browser = Browser::installed().unwrap();
        let mut browser = Browser::start(&browser, &[]).unwrap();
        let mut page = browser.open(&situation).unwrap();
        visit(&mut page, "/", "Late", &rules).unwrap();
        let Err(Failure::Found(why)) = page.is_well() else {
            panic!("a picture without a text went unnoticed");
        };
        assert!(why.contains("rule image-alt (1 elements)"), "{why}");
    }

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
