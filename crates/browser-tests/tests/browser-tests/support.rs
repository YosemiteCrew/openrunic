//! One browser for all tests, and pages made up for one of them.

use openrunic_browser_tests::{Answer, Browser, Failure, Page, Request, Rules, Situation, StandIn};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use std::{env, fs};

static BROWSER: Mutex<Option<Browser>> = Mutex::new(None);

/// Lends the browser. There is one, because starting it takes longer than most tests, and it goes when
/// the tests are over, like every program the harness starts.
pub fn with_browser<T>(test: impl FnOnce(&mut Browser) -> T) -> T {
    let mut browser = BROWSER.lock().unwrap_or_else(PoisonError::into_inner);
    let browser =
        browser.get_or_insert_with(|| Browser::start(&Browser::installed().unwrap(), &[]).unwrap());
    test(browser)
}

/// Ends the browser of the others for a test that starts one of its own.
pub fn without_browser<T>(test: impl FnOnce() -> T) -> T {
    let mut browser = BROWSER.lock().unwrap_or_else(PoisonError::into_inner);
    *browser = None;
    test()
}

/// Opens a page with this markup in it, for somebody at a desk.
pub fn on<T>(markup: &str, test: impl FnOnce(&mut Page<'_>) -> T) -> T {
    on_with(markup, Situation::default(), test)
}

/// Opens a page with this markup in it.
pub fn on_with<T>(markup: &str, situation: Situation, test: impl FnOnce(&mut Page<'_>) -> T) -> T {
    let page = page(markup);
    let server = StandIn::start(move |_| page.clone()).unwrap();
    on_server(&server, situation, |page| {
        page.open("/").unwrap();
        test(page)
    })
}

/// Lends a page for which this server has the answers, before it has opened anything.
pub fn on_server<T>(
    server: &StandIn,
    situation: Situation,
    test: impl FnOnce(&mut Page<'_>) -> T,
) -> T {
    let situation = Situation {
        address: server.address(),
        ..situation
    };
    with_browser(|browser| test(&mut browser.open(&situation).unwrap()))
}

/// A server that has these pages, by their paths, and says of all others that there are none.
pub fn site(pages: &'static [(&str, &str)]) -> StandIn {
    let answer = |request: &Request| {
        let mut pages = pages.iter();
        match pages.find(|(path, _)| *path == request.address) {
            Some((_, markup)) => page(markup),
            None => Answer::json(404, &"nothing here".into()),
        }
    };
    StandIn::start(answer).unwrap()
}

pub fn page(markup: &str) -> Answer {
    // A browser asks for a picture for the tab unless a page says that it has none.
    let head = "<title>A page</title><link rel=icon href=data:,>";
    Answer::html(format!("<!doctype html><html lang=en>{head}{markup}"))
}

/// Somebody who does not wait long for what will never come.
pub fn hasty() -> Situation {
    Situation {
        patience: Duration::from_millis(300),
        ..Situation::default()
    }
}

/// What a step failed with, which has to be about the page.
pub fn why<T: std::fmt::Debug>(result: Result<T, Failure>) -> String {
    match result.unwrap_err() {
        Failure::Found(what) => what,
        other => panic!("this is not about the page: {other}"),
    }
}

/// The accessibility rules, from the folder the test runs use as well, and that folder.
pub fn rules() -> (Rules, PathBuf) {
    let target = env::var_os("CARGO_TARGET_DIR").map_or(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../target").into(),
        PathBuf::from,
    );
    let folder = target.join("accessibility-rules");
    (Rules::fetch(&folder).unwrap(), folder)
}

/// An empty folder that only this test has. It stays where Cargo keeps such things until the next run
/// empties it, so that somebody can look at what a test left behind.
pub fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}
