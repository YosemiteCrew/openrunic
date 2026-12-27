//! Whether somebody is still there, and what happens to the screen when nobody is.
//!
//! This hears the browser by itself. When the rest of the program has given up, the screen of a
//! chart that somebody left open still goes dark.

use std::cell::{Cell, RefCell};

use js_sys::Function;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AddEventListenerOptions, BroadcastChannel, Event, HtmlFormElement, MessageEvent, RequestInit,
    RequestRedirect, Response,
};

use super::connection;
use super::page::{
    Listener, Timer, attempt, begin, document, first, load_again, now, part, remove, says, window,
};
use crate::idle::{Presence, Sign};

/// What only a person does. A pointer also moves when somebody walks past the desk.
const SIGNS: [&str; 4] = ["keydown", "pointerdown", "touchstart", "wheel"];

/// The time when a page asks for one and does not say how long.
const SECONDS: f64 = 900.0;

/// How often this looks at the clock on the wall at least, in milliseconds. A laptop that has slept
/// goes on with the rest of a timer, and by the clock the time may have been over for an hour.
const LOOK: f64 = 10_000.0;

/// Where the tabs of one browser tell each other that somebody is there. They have one session, so a tab that nobody
/// looks at must not end it for the one in which somebody works.
const TABS: &str = "openrunic-presence";

struct Watch {
    form: HtmlFormElement,
    presence: Presence,
    timer: Option<Timer>,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
    static IS_OVER: Cell<bool> = const { Cell::new(false) };
    static OTHERS: Option<BroadcastChannel> = attempt(BroadcastChannel::new(TABS));
}

pub fn start() -> Result<(), JsValue> {
    let options = AddEventListenerOptions::new();
    options.set_capture(true);
    let see = Listener::new(see);
    for name in SIGNS {
        // The browser does not have to wait for this before it scrolls.
        options.set_passive(name != "keydown");
        window().add_event_listener_with_callback_and_add_event_listener_options(
            name,
            see.as_ref().unchecked_ref(),
            &options,
        )?;
    }
    see.forget();
    let hear = Closure::<dyn Fn(MessageEvent)>::new(|event: MessageEvent| {
        told_elsewhere(&event.data().as_string().unwrap_or_default());
    });
    OTHERS.with(|others| {
        if let Some(others) = others {
            others.set_onmessage(Some(hear.as_ref().unchecked_ref()));
        }
    });
    hear.forget();
    Ok(())
}

/// Whether the time is over. Nothing is put on the screen any more.
pub fn is_over() -> bool {
    IS_OVER.get()
}

/// Looks for the form that is sent when the time is over. A page without one waits for ever.
pub fn settle() {
    let form = first(&document(), "form[data-idle]").map(JsCast::unchecked_into);
    WATCH.with_borrow_mut(|watch| {
        let Some(form) = form else {
            *watch = None;
            return;
        };
        let form: HtmlFormElement = form;
        let now = now();
        let watch = watch.get_or_insert_with(|| {
            pass_on(&form);
            let limit = says(&form, "data-idle").parse().ok();
            let limit = limit.filter(|limit| *limit > 0.0).unwrap_or(SECONDS);
            Watch {
                form: form.clone(),
                presence: Presence::new(limit, now),
                timer: None,
            }
        });
        if let Ok(seconds) = says(&form, "data-ends").parse() {
            watch.presence.ends_in(seconds, now);
            // It counts from when a page was made, so it holds until the next page says it anew.
            remove(&form, "data-ends");
        }
        watch.form = form;
    });
    look();
}

/// The server has just been asked for something somebody wanted.
pub fn told() {
    WATCH.with_borrow_mut(|watch| {
        if let Some(watch) = watch {
            watch.presence.told(now());
            pass_on(&watch.form);
        }
    });
}

/// Tells the other tabs that the server has heard of whoever is signed in here.
fn pass_on(form: &HtmlFormElement) {
    let who = says(form, "data-who");
    OTHERS.with(|others| {
        if let Some(others) = others.as_ref().filter(|_| !who.is_empty()) {
            attempt(others.post_message(&who.into()));
        }
    });
}

/// The server has heard of somebody in another tab. That says nothing about a record that somebody else has left open.
fn told_elsewhere(who: &str) {
    WATCH.with_borrow_mut(|watch| {
        let watch = watch.as_mut();
        if let Some(watch) = watch.filter(|watch| says(&watch.form, "data-who") == who) {
            watch.presence.told(now());
        }
    });
}

/// Ends it if the time is over, and otherwise looks again when it could be.
pub fn look() {
    let is_over = WATCH.with_borrow_mut(|watch| {
        let watch = watch.as_mut()?;
        let remaining = watch.presence.remaining(now());
        watch.timer = Timer::after(remaining.min(LOOK), look);
        Some(remaining <= 0.0)
    });
    if is_over == Some(true) {
        end();
    }
}

/// Somebody did something.
fn see(event: Event) {
    let (sign, form) = WATCH.with_borrow_mut(|watch| match watch {
        Some(watch) => (watch.presence.sign(now()), Some(watch.form.clone())),
        None => (Sign::Known, None),
    });
    let Some(form) = form else { return };
    match sign {
        Sign::Known => {}
        Sign::Tell => {
            pass_on(&form);
            tell(says(&form, "data-present"));
        }
        Sign::TooLate => {
            if event.cancelable() && event.type_() == "keydown" {
                event.prevent_default();
            }
            event.stop_immediate_propagation();
            end();
        }
    }
}

/// Tells the server that somebody is there. It may know better: that the session has ended.
fn tell(address: String) {
    if address.is_empty() {
        return;
    }
    begin(async move {
        let request = RequestInit::new();
        request.set_method("POST");
        // Being sent to the page for signing in is an answer, and not one to follow from here.
        request.set_redirect(RequestRedirect::Manual);
        let asking = window().fetch_with_str_and_init(&address, &request);
        let answer = JsFuture::from(asking).await;
        let status = answer.map(|answer| answer.unchecked_into::<Response>().status());
        match status {
            Ok(200..=299) => {}
            // Zero is a way to somewhere else, which leads to the page for signing in.
            Ok(0 | 401) => load_again(),
            _ => connection::check_now(),
        }
    });
}

/// The time is over. What is on the screen goes at once, whatever the network does, and then the
/// browser itself sends the form, or asks for the page again if the server has ended the session by
/// its own clock: it knows what to say to that.
fn end() {
    if IS_OVER.replace(true) {
        return;
    }
    super::be_silent();
    let Some(watch) = WATCH.take() else { return };
    let form = watch.form;
    // A tab says whose record it was for as long as the title stays.
    document().set_title("");
    if let Some(body) = document().body() {
        remove(&form, "hidden");
        body.replace_children_with_node_1(&form);
        // It is there for as long as the network takes, and can be pressed as well.
        if let Some(button) = first(&form, "button") {
            attempt(button.focus());
        }
    }
    if watch.presence.has_ended(now()) {
        load_again();
        return;
    }
    // A button that is called `submit` hides the form's own way of sending itself.
    let form_kind = part(&window(), "HTMLFormElement");
    let sending = form_kind.and_then(|kind| part(&part(&kind, "prototype")?, "submit"));
    if let Some(sending) = sending {
        attempt(sending.unchecked_into::<Function>().call0(&form));
    }
}
