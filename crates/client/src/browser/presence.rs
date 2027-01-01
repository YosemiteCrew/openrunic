//! Whether somebody is still there, and what happens to the screen when nobody is or when they sign
//! out.
//!
//! This hears the browser by itself. When the rest of the program has given up, the screen of a
//! chart that somebody left open still goes dark.

use std::cell::{Cell, RefCell};

use js_sys::Function;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AddEventListenerOptions, BroadcastChannel, Event, Headers, HtmlFormElement, MessageEvent,
    RequestInit, RequestRedirect, Response, UrlSearchParams,
};

use super::asking::UNASKED;
use super::connection;
use super::live::saving;
use super::page::{
    Listener, Timer, attempt, begin, document, first, load_again, now, part, remove, says, window,
};
use crate::idle::{ASK_AFTER, Presence, Sign};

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

/// What the server answers when somebody is signed in, and it is not whoever the page is for.
const SOMEBODY_ELSE: u16 = 409;

struct Watch {
    form: HtmlFormElement,
    presence: Presence,
    timer: Option<Timer>,
    /// For somebody who has come back when the server had only just been asked.
    again: Option<Timer>,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
    static IS_OVER: Cell<bool> = const { Cell::new(false) };
    /// Whether the page was to be loaded again because the session is over. It is still there when somebody has stayed
    /// for a text that is not saved, and then the server is only asked again when they go on working.
    static IS_LEAVING: Cell<bool> = const { Cell::new(false) };
    /// Whether the server has said that the session is over while a form was on its way that brings its text back.
    static IS_WAITING: Cell<bool> = const { Cell::new(false) };
    /// Whether the browser has asked somebody if they give a text up to sign out. It tells nobody what they answer, but
    /// whoever does something on the page after that has stayed.
    static IS_SIGNING_OUT: Cell<bool> = const { Cell::new(false) };
    /// The form of a page whose time is over while somebody else is signed in. It is sent when somebody looks at this
    /// tab, which is dark until then.
    static LEFT: RefCell<Option<HtmlFormElement>> = const { RefCell::new(None) };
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
    let come_back = Closure::<dyn Fn()>::new(come_back);
    let comes = come_back.as_ref().unchecked_ref();
    // This way the window hears of its own focus, and not of that of its fields.
    window().add_event_listener_with_callback("focus", comes)?;
    document().add_event_listener_with_callback("visibilitychange", comes)?;
    come_back.forget();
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

/// Whether the time is over, or somebody has signed out. Nothing is put on the screen any more.
pub fn is_over() -> bool {
    IS_OVER.get()
}

/// Looks for the form that is sent when the time is over. A page without one waits for ever.
pub fn settle() {
    // Whoever has stayed on a page is asked for again on the next one.
    IS_LEAVING.set(false);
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
                again: None,
            }
        });
        if let Ok(seconds) = says(&form, "data-ends").parse() {
            watch.presence.ends_in(seconds, now);
            // It counts from when a page was made, so it holds until the next page says it anew.
            remove(&form, "data-ends");
        }
        watch.form = form;
    });
    look(false);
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
fn look(is_seen: bool) {
    let is_over = WATCH.with_borrow_mut(|watch| {
        let watch = watch.as_mut()?;
        let remaining = watch.presence.remaining(now());
        watch.timer = Timer::after(remaining.min(LOOK), || look(false));
        Some(remaining <= 0.0)
    });
    if is_over == Some(true) {
        end(is_seen);
    }
}

/// Somebody looks at the page again. In the meantime they may have signed out in another tab.
fn come_back() {
    if document().hidden() {
        return;
    }
    if goes_on() {
        return;
    }
    look(true);
    let form = WATCH.with_borrow_mut(|watch| {
        let watch = watch.as_mut().filter(|_| !IS_LEAVING.get())?;
        let has_to_ask = watch.presence.has_to_ask(now());
        // They may have signed out after the last answer, and nobody may come back to this page for a long time.
        let again = || Timer::after(ASK_AFTER, come_back);
        watch.again = (!has_to_ask).then(again).flatten();
        has_to_ask.then(|| watch.form.clone())
    });
    if let Some(form) = form {
        ask(&form, false);
    }
}

/// Whether this tab was left dark. Then the server is asked for what whoever has come to it is to see.
fn goes_on() -> bool {
    let left = LEFT.take();
    left.as_ref().map(send).is_some()
}

/// Somebody did something.
fn see(event: Event) {
    if goes_on() {
        return;
    }
    IS_SIGNING_OUT.set(false);
    let (sign, form) = WATCH.with_borrow_mut(|watch| match watch {
        Some(watch) => (watch.presence.sign(now()), Some(watch.form.clone())),
        None => (Sign::Known, None),
    });
    let Some(form) = form else { return };
    match sign {
        Sign::Known => {}
        Sign::Tell => {
            IS_LEAVING.set(false);
            pass_on(&form);
            ask(&form, true);
        }
        Sign::TooLate => {
            if event.cancelable() && event.type_() == "keydown" {
                event.prevent_default();
            }
            event.stop_immediate_propagation();
            end(true);
        }
    }
}

/// Asks the server whether the session is still there, and still that of whoever the page is for. A
/// sign of somebody also tells it that they are there.
fn ask(form: &HtmlFormElement, is_sign: bool) {
    let form = form.clone();
    begin(async move {
        match answer(&form, is_sign).await {
            Ok(None | Some(200..=299)) => {}
            // Zero is a way to somewhere else, which leads to the page for signing in.
            Ok(Some(0 | 401 | SOMEBODY_ELSE)) => leave(),
            _ => connection::check_now(),
        }
    });
}

/// What the server says about the page, or nothing when the page has no address for that.
async fn answer(form: &HtmlFormElement, is_sign: bool) -> Result<Option<u16>, JsValue> {
    let [address, who] = ["data-present", "data-who"].map(|name| says(form, name));
    if address.is_empty() {
        return Ok(None);
    }
    let headers = Headers::new()?;
    if !is_sign {
        headers.set(UNASKED, "1")?;
    }
    let body = UrlSearchParams::new()?;
    body.append("who", &who);
    let request = RequestInit::new();
    request.set_method("POST");
    request.set_headers(&headers);
    request.set_body(&body);
    // Being sent to the page for signing in is an answer, and not one to follow from here.
    request.set_redirect(RequestRedirect::Manual);
    let answer = JsFuture::from(window().fetch_with_str_and_init(&address, &request)).await?;
    Ok(Some(answer.unchecked_into::<Response>().status()))
}

/// The session is over, or somebody else has one now. The server knows what to show them.
fn leave() {
    // Somebody who signs out is on their way already, and that must not be called off.
    if is_over() || IS_SIGNING_OUT.get() || WATCH.with_borrow(Option::is_none) {
        return;
    }
    // The answer to a form that keeps its text says the same, and shows nothing of a record either.
    IS_WAITING.set(saving::is_coming_back());
    if !IS_WAITING.get() && !IS_LEAVING.replace(true) {
        load_again();
    }
}

/// A form is no longer on its way. If the session was over by then and the answer has nothing to say about it, or there is
/// none, the record goes now. It only stays for somebody who has signed in again since.
pub fn catch_up() {
    let form = WATCH.with_borrow(|watch| watch.as_ref().map(|watch| watch.form.clone()));
    let Some(form) = form.filter(|_| IS_WAITING.take()) else {
        return;
    };
    begin(async move {
        if !matches!(answer(&form, false).await, Ok(Some(200..=299))) {
            leave();
        }
    });
}

/// The browser is about to send this form. If it is the one that signs out, the microphone, the
/// voice and what is on the screen go with the press, however long the server takes.
///
/// Whoever has a text that could not be saved, or that the browser does not take along, is asked by the
/// browser first. No browser tells a page what they answer, so theirs stays until the next one comes.
pub fn sign_out(form: &HtmlFormElement) {
    let is_it = |watch: &Watch| says(&watch.form, "action") == says(form, "action");
    if !WATCH.with_borrow(|watch| watch.as_ref().is_some_and(is_it)) {
        return;
    }
    super::be_silent();
    if saving::is_in_trouble() || !saving::hand_over() {
        IS_SIGNING_OUT.set(true);
        return;
    }
    WATCH.take();
    go_dark(form);
}

/// Takes everything off the screen but this form.
fn go_dark(form: &HtmlFormElement) {
    IS_OVER.set(true);
    // A tab says whose record it was for as long as the title stays.
    document().set_title("");
    if let Some(body) = document().body() {
        remove(form, "hidden");
        body.replace_children_with_node_1(form);
        // It is there for as long as the network takes, and can be pressed as well.
        if let Some(button) = first(form, "button") {
            attempt(button.focus());
        }
    }
}

/// The time is over. What is on the screen goes at once, whatever the network does, and then the
/// browser itself sends the form, or asks for the page again if the server has ended the session by
/// its own clock: it knows what to say to that.
///
/// Somebody else may have signed in since, in another tab. A page that is loaded in this one would tell the server that
/// they are there, and they may have gone as well. So unless somebody sees this, it stays dark until somebody does.
fn end(is_seen: bool) {
    let Some(watch) = WATCH.take() else { return };
    let form = watch.form;
    super::be_silent();
    go_dark(&form);
    let has_ended = watch.presence.has_ended(now());
    let go_on = move |form: &HtmlFormElement| if has_ended { load_again() } else { send(form) };
    if is_seen {
        return go_on(&form);
    }
    begin(async move {
        if matches!(answer(&form, false).await, Ok(Some(SOMEBODY_ELSE))) {
            LEFT.set(Some(form));
        } else {
            go_on(&form);
        }
    });
}

/// Has the browser send the form, as if somebody had pressed its button.
fn send(form: &HtmlFormElement) {
    // A button that is called `submit` hides the form's own way of sending itself.
    let form_kind = part(&window(), "HTMLFormElement");
    let sending = form_kind.and_then(|kind| part(&part(&kind, "prototype")?, "submit"));
    if let Some(sending) = sending {
        attempt(sending.unchecked_into::<Function>().call0(form));
    }
}
