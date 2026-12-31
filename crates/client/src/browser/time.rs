//! What happens by itself: a part of the page is brought up to date, a message goes away.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use web_sys::HtmlElement;

use super::page::{Timer, all, begin, document, is, now, says};
use super::{small, visit};

/// How often this looks whether something is due, in milliseconds.
const LOOK: f64 = 1000.0;

#[derive(Default)]
struct Times {
    /// When each part of the page was last brought up to date, by its `id`.
    renewed: HashMap<String, f64>,
    /// The messages that go away, and when.
    leaving: Vec<(HtmlElement, f64)>,
}

thread_local! {
    static TIMES: RefCell<Times> = RefCell::default();
    static NEXT: RefCell<Option<Timer>> = const { RefCell::new(None) };
    static IS_ASKING: Cell<bool> = const { Cell::new(false) };
}

/// A whole page is about to come, so everything on it is up to date.
pub fn start_again() {
    TIMES.take();
}

fn seconds(element: &HtmlElement, attribute: &str) -> f64 {
    let seconds = says(element, attribute).parse::<f64>();
    seconds.unwrap_or(f64::INFINITY).max(1.0) * 1000.0
}

/// Notes what is new on the page.
pub fn settle() {
    let now = now();
    let document = document();
    let renewing = all(&document, "[data-every][id]");
    let leaving = all(&document, "[data-dismiss-after]");
    let has_something = !(renewing.is_empty() && leaving.is_empty());
    TIMES.with_borrow_mut(|times| {
        for part in renewing {
            times.renewed.entry(part.id()).or_insert(now);
        }
        times.leaving.retain(|(message, _)| message.is_connected());
        for message in leaving {
            if times.leaving.iter().all(|(known, _)| *known != message) {
                let due = now + seconds(&message, "data-dismiss-after");
                times.leaving.push((message, due));
            }
        }
    });
    if !has_something {
        NEXT.take();
    } else if NEXT.with_borrow(Option::is_none) {
        NEXT.set(Timer::after(LOOK, tick));
    }
}

/// Does what is due.
pub fn tick() {
    let now = now();
    NEXT.take();
    let gone: Vec<HtmlElement> = TIMES.with_borrow(|times| {
        let due = times.leaving.iter().filter(|(_, due)| *due <= now);
        // Somebody who points at a message or has the focus in it is still reading it.
        let due = due.filter(|(message, _)| !is(message, ":hover, :focus-within"));
        due.map(|(message, _)| message.clone()).collect()
    });
    for message in gone {
        small::dismiss(&message);
    }
    let is_free = !document().hidden() && !visit::is_under_way() && !IS_ASKING.get();
    let due: Vec<String> = TIMES.with_borrow_mut(|times| {
        let parts = all(&document(), "[data-every][id]").into_iter();
        let due = parts.filter(|part| {
            let renewed = times.renewed.get(&part.id()).copied().unwrap_or(now);
            is_free && now - renewed >= seconds(part, "data-every")
        });
        let due: Vec<String> = due.map(|part| part.id()).collect();
        for part in &due {
            times.renewed.insert(part.clone(), now);
        }
        due
    });
    if !due.is_empty() {
        IS_ASKING.set(true);
        begin(async move {
            visit::renew(&due).await;
            IS_ASKING.set(false);
        });
    }
    settle();
}
