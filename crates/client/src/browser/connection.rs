//! The banner that says that the server cannot be reached, or cannot work.

use std::cell::{Cell, RefCell};

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortSignal, Headers, HtmlElement, HtmlTemplateElement, RequestCache, RequestInit,
    RequestRedirect, Response,
};

use super::asking::UNASKED;
use super::dialogs::{self, Place};
use super::page::{
    Timer, all, attempt, begin, bring_into_view, children, document, first, focused, is, remove,
    says, set, window,
};
use super::{Arrival, live, visit};
use crate::connection::Connection;

/// How often the server is asked, in milliseconds.
const EVERY: f64 = 10_000.0;
/// How long an answer may take. Without a limit the banner would go on saying that all is well
/// for as long as the network takes to give up, which can be minutes.
const LIMIT: u32 = 5_000;

/// The state of a page on which somebody sent something and never heard what became of it.
const UNANSWERED: &str = "unanswered";
/// The state of a page after somebody has sent something and gone on, and it was refused, or there was a question about
/// it that they have not seen.
const UNFINISHED: &str = "unfinished";
/// The state of a page that stays although another one has come.
const HELD_BACK: &str = "held-back";

thread_local! {
    static NEXT: RefCell<Option<Timer>> = const { RefCell::new(None) };
    /// How often the server was asked, and the last question whose answer is shown.
    static ASKED: Cell<u32> = const { Cell::new(0) };
    static SHOWN: Cell<u32> = const { Cell::new(0) };
    /// What somebody has to know about a change of theirs that is not done or may not be, and the last page that they had
    /// asked for by then.
    static OPEN: Cell<Option<(&'static str, u32)>> = const { Cell::new(None) };
}

fn banner() -> Option<HtmlElement> {
    first(&document(), "[data-connection]")
}

/// Starts asking when a page has a banner.
pub fn settle() {
    if banner().is_none() {
        NEXT.take();
    } else if NEXT.with_borrow(Option::is_none) {
        check_now();
    }
}

pub fn check_now() {
    begin(async {
        check().await;
    });
}

/// Asks the server how it is, and says so on the page.
pub async fn check() -> Option<Connection> {
    let banner = banner()?;
    let address = says(&banner, "data-connection");
    NEXT.set(Timer::after(EVERY, check_now));
    let number = ASKED.get().wrapping_add(1);
    ASKED.set(number);
    let status = ask(&address).await;
    let connection = Connection::read(window().navigator().on_line(), status);
    // An answer that took long says how the server was before the last one.
    if number > SHOWN.replace(SHOWN.get().max(number)) {
        let was_interrupted = banner.has_attribute("data-status");
        show(match connection {
            Connection::Online => OPEN.get().map_or("", |(state, _)| state),
            other => other.name(),
        });
        if was_interrupted && connection == Connection::Online {
            live::catch_up(false);
        }
    }
    Some(connection)
}

/// Somebody waits for an answer that did not come. Has the page say so and tells whether the
/// server is there after all, or `None` when the page has no place where it could be said.
pub async fn lost(is_change: bool) -> Option<bool> {
    if is_change {
        // Said at once. How the server is may take a while to find out.
        say(UNANSWERED);
    }
    let is_there = check().await? == Connection::Online;
    if is_there && !is_change {
        show(Connection::Degraded.name());
    }
    Some(is_there)
}

/// A page has come that is not shown, because something that is only on this one would be lost with it. Has the page say
/// so until the server is asked the next time.
pub async fn held_back() {
    if check().await == Some(Connection::Online) {
        show(HELD_BACK);
    }
}

/// Brings the banner into the window. It stands above the page, and to whoever has pressed something at the end of a long
/// one it would seem that nothing has happened.
pub fn come_into_view() {
    if let Some(banner) = banner() {
        bring_into_view(&banner);
    }
}

/// The answer to a change has come, and it is not done: something in it was refused, or there is a question about it.
/// Whoever sent it has gone on and does not see that.
pub fn left_open() {
    say(UNFINISHED);
}

fn say(state: &'static str) {
    OPEN.set(Some((state, visit::last())));
    show(state);
}

/// A page came that somebody waited for. If they asked for it after they could read what is said about a change of
/// theirs, that goes.
pub fn answered(number: u32) {
    if let Some((state, since)) = OPEN.get()
        && number > since
    {
        OPEN.set(None);
        if banner().is_some_and(|banner| says(&banner, "data-status") == state) {
            show("");
        }
    }
}

async fn ask(address: &str) -> Option<u16> {
    let request = RequestInit::new();
    let headers = attempt(Headers::new())?;
    attempt(headers.set(UNASKED, "1"));
    request.set_headers(&headers);
    request.set_cache(RequestCache::NoStore);
    // Following one would ask how the page is that it leads to, and not how the server is.
    request.set_redirect(RequestRedirect::Manual);
    request.set_signal(Some(&AbortSignal::timeout_with_u32(LIMIT)));
    let answer = JsFuture::from(window().fetch_with_str_and_init(address, &request)).await;
    let answer: Response = answer.ok()?.unchecked_into();
    Some(answer.status())
}

/// Shows the words for a state. The button that asks again goes with the words it belongs to, so whoever
/// has just pressed it gets the next one, or the place that is left when all is well again.
fn show(state: &str) {
    let Some(banner) = banner().filter(|banner| says(banner, "data-status") != state) else {
        return;
    };
    let place = Place::note();
    let is_inside = focused().is_some_and(|focused| banner.contains(Some(&focused)));
    put(&banner, state);
    match first(&banner, "[data-check]").filter(|_| is_inside) {
        Some(button) => {
            attempt(button.focus());
        }
        None => dialogs::settle(&Arrival::default(), place),
    }
}

/// Puts the words for a state behind the templates that hold them, and nothing for an empty one.
fn put(banner: &HtmlElement, state: &str) {
    for words in children(banner) {
        if !is(&words, "template") {
            words.remove();
        }
    }
    if state.is_empty() {
        remove(banner, "data-status");
        return;
    }
    set(banner, "data-status", state);
    let templates = all(banner, "template");
    let of = |state: &str| {
        let mut templates = templates.iter();
        templates.find(|template| says(template, "data-state") == state)
    };
    // A page without words for an answer that never came still says that something is wrong.
    let Some(template) = of(state).or_else(|| of(Connection::Degraded.name())) else {
        return;
    };
    let words = template.unchecked_ref::<HtmlTemplateElement>().content();
    if let Some(words) = attempt(document().import_node_with_deep(&words, true)) {
        attempt(banner.append_child(&words));
    }
}
