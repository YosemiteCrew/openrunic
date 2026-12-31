//! The part that touches the page.
//!
//! One function hears everything the browser reports, and hands it to the module it belongs to.
//! [`arrive`] is the only way a page gets onto the screen, and [`settle`] is what the program does
//! with a page afterwards, however it got there.

mod asking;
mod change;
mod connection;
mod controls;
mod dialogs;
mod dictation;
mod fields;
mod lists;
mod live;
mod marks;
mod microphone;
mod page;
mod presence;
mod small;
mod stream;
mod time;
mod visit;
mod voice;

use std::cell::Cell;

use js_sys::{Function, Reflect};
use wasm_bindgen::prelude::*;
use web_sys::{
    AbortController, AddEventListenerOptions, Document, Element, Event, HtmlElement,
    HtmlFormElement, KeyboardEvent, MouseEvent, SubmitEvent,
};

use dialogs::Place;
use fields::{Change, Field, Fields};
use page::{Listener, all, announce, around, document, is, part, remove, set, window};

/// Everything the program hears of.
const EVENTS: [&str; 21] = [
    "beforetoggle",
    "cancel",
    "change",
    "click",
    "close",
    "compositionend",
    "focusin",
    "focusout",
    "input",
    "keydown",
    "mousedown",
    "offline",
    "online",
    "pagehide",
    "pageshow",
    "pointerdown",
    "pointermove",
    "popstate",
    "submit",
    "toggle",
    "visibilitychange",
];

/// What a form needs only as long as nobody sends it by itself: the button beside a filter.
const ALONE: &str = "[data-alone]";

thread_local! {
    /// Whether the page on the screen is half of one and half of another at this moment.
    static IS_CHANGING: Cell<bool> = const { Cell::new(false) };
    /// Whether the page that has come leads somebody to another place on it at this moment.
    static IS_LEADING: Cell<bool> = const { Cell::new(false) };
}

/// Runs once, when the browser has loaded the program.
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let stop = AbortController::new()?;
    give_way(&stop)?;
    presence::start()?;

    let window = window();
    let options = AddEventListenerOptions::new();
    // Some of these are only reported on the way down to the element they are about.
    options.set_capture(true);
    options.set_signal(&stop.signal());
    let hear = Listener::new(hear);
    for name in EVENTS {
        window.add_event_listener_with_callback_and_add_event_listener_options(
            name,
            hear.as_ref().unchecked_ref(),
            &options,
        )?;
    }
    hear.forget();

    announce("");
    prepare(&document());
    visit::start();
    settle(&Arrival::default(), Place::note());
    live::take_over();
    Ok(())
}

/// If something in here goes wrong, the browser takes over: a link is a link again, and a form is
/// a form. `abort` is the browser's own function. It takes every listener off the page and needs
/// nothing of a program that may be broken.
fn give_way(stop: &AbortController) -> Result<(), JsValue> {
    let abort: Function = Reflect::get(stop, &"abort".into())?.unchecked_into();
    let abort = abort.bind0(stop);
    let clear = Closure::<dyn Fn()>::new(clear_up);
    for name in ["error", "unhandledrejection"] {
        window().add_event_listener_with_callback(name, &abort)?;
        window().add_event_listener_with_callback(name, clear.as_ref().unchecked_ref())?;
    }
    clear.forget();
    std::panic::set_hook(Box::new(|reason| {
        web_sys::console::error_1(&reason.to_string().into());
    }));
    Ok(())
}

/// Takes away what would keep somebody from going on without the program. It only asks the page,
/// because nothing the program remembers can be relied on any more.
fn clear_up() {
    if IS_CHANGING.get() {
        // Half a page of one record and half of another must not be read by anybody.
        page::load_again();
    }
    let marked = "[inert], form[aria-busy], button[aria-disabled], [data-close], [data-loading]";
    for element in all(&document(), marked) {
        for mark in ["inert", "aria-busy", "aria-disabled", "data-loading"] {
            remove(&element, mark);
        }
    }
    for control in all(&document(), ALONE) {
        remove(&control, "hidden");
    }
}

/// A page has come, or a part of one.
#[derive(Default)]
pub struct Arrival {
    /// Whether it says itself where the focus goes.
    pub takes_focus: bool,
    /// Whether it is another page and not the same one in another state.
    pub is_another_page: bool,
    /// What somebody used to ask for it. A dialog gives the focus back to it when it closes.
    pub opener: Option<HtmlElement>,
}

/// Puts a page on the screen.
pub fn arrive(arrival: &Arrival, page: &Document, why: &Change<'_>) {
    let place = as_a_whole(|| {
        let document = document();
        prepare(page);
        if why.is_awaited {
            dialogs::close_what_the_browser_opened();
        }
        let place = Place::note();
        let fields = Fields::note(&document, why);
        if why.is_awaited {
            small::clear_messages();
            time::start_again();
        }
        dialogs::open_up();
        if let (Some(old), Some(new)) = (document.document_element(), page.document_element()) {
            change::change_attributes(&old, &new);
        }
        if let (Some(old), Some(new)) = (document.body(), page.body()) {
            change::change(&old, &new, why);
        }
        live::fall_behind(fields.settle(why));
        lists::forget_order(&document);
        place
    });
    stream::look_for_form();
    settle(arrival, place);
}

/// Changes the page in a way that must not be left half done. If something goes wrong in the
/// middle, nothing after it runs, and [`clear_up`] knows.
fn as_a_whole<T>(change: impl FnOnce() -> T) -> T {
    IS_CHANGING.set(true);
    let result = marks::without(change);
    IS_CHANGING.set(false);
    result
}

/// What the program does with a page before it is compared with the one on the screen: what the
/// server left for it to do, so that nothing changes that does not have to.
fn prepare(page: &Document) {
    let only_with_us = "[data-print], [data-copy], [data-slash-open], [data-dismiss]";
    for control in all(page, only_with_us) {
        remove(&control, "hidden");
    }
    for control in all(page, ALONE) {
        set(&control, "hidden", "");
    }
    stream::prepare(page);
    lists::prepare(page);
}

/// What the program does with the page on the screen after it has changed. `place` is where the
/// focus was before.
pub fn settle(arrival: &Arrival, place: Place) {
    fields::remember_sections();
    small::settle();
    lists::settle();
    connection::settle();
    dictation::settle();
    voice::settle();
    live::saving::settle();
    presence::settle();
    time::settle();
    lead(|| dialogs::settle(arrival, place));
}

/// Moves the focus for a page that has come.
fn lead(there: impl FnOnce()) {
    IS_LEADING.set(true);
    there();
    IS_LEADING.set(false);
}

/// Something happened.
fn hear(event: Event) {
    let target: Option<Element> = event.target().and_then(|target| target.dyn_into().ok());
    let kind = event.type_();
    match (kind.as_str(), &target) {
        ("click", Some(target)) => click(event.unchecked_ref(), target),
        ("keydown", Some(target)) => press(event.unchecked_ref(), target),
        ("submit", Some(form)) => {
            let event: &SubmitEvent = event.unchecked_ref();
            let form: &HtmlFormElement = form.unchecked_ref();
            let button = event.submitter().map(JsCast::unchecked_into);
            if visit::send(form, button) {
                event.prevent_default();
            } else {
                presence::sign_out(form);
            }
        }
        ("input" | "compositionend", Some(field)) => type_into(&event, field.unchecked_ref()),
        ("change", Some(control)) => voice::switch(control),
        ("focusin", Some(field)) => lists::enter(field),
        ("focusout", Some(field)) => {
            small::look_at_tooltips();
            let field: &Field = field.unchecked_ref();
            // Nobody has left a field that goes away with its page, or from which the page leads away.
            let is_ours = IS_CHANGING.get() || IS_LEADING.get();
            let is_left = fields::is_field(field) && !is_ours;
            let form = live::form_of(field).filter(|_| is_left);
            if let Some(form) = form.filter(live::is_looked_over) {
                live::leave_field(&form, field);
            }
        }
        ("mousedown", Some(target)) => {
            // The focus stays in the field while somebody picks from its list.
            if around(target, "[role=option]").is_some() {
                event.prevent_default();
            }
        }
        ("pointerdown", Some(target)) => dialogs::note_press(event.unchecked_ref(), target),
        ("pointermove", Some(target)) => {
            lists::point_at(target);
            small::look_at_tooltips();
        }
        ("toggle", Some(element)) => dialogs::opened(element),
        ("beforetoggle", Some(element)) => dialogs::closing(element, &event),
        ("cancel", Some(dialog)) => {
            if marks::keeps(dialog.unchecked_ref()) {
                event.prevent_default();
            }
        }
        ("close", Some(dialog)) => dialogs::closed(dialog.unchecked_ref()),
        ("popstate", _) => visit::go_through_history(),
        ("online" | "offline", _) => connection::check_now(),
        ("visibilitychange", _) => look_away(),
        ("pagehide", _) => {
            be_silent();
            visit::leave(&event);
        }
        ("pageshow", _) => visit::come_back(&event),
        _ => {}
    }
}

fn click(event: &MouseEvent, target: &Element) {
    if around(target, "[aria-disabled=true]").is_some() {
        event.prevent_default();
        return;
    }
    let is_done = lists::choose(target)
        || small::click(target)
        || dictation::click(target)
        || voice::click(target)
        || stream::click(target)
        || lists::open_commands(target)
        || dialogs::click(event, target)
        || around(target, "a[href]").is_some_and(|link| visit::follow(event, &link));
    if is_done {
        event.prevent_default();
    }
}

fn press(event: &KeyboardEvent, target: &Element) {
    if event.is_composing() {
        return;
    }
    if event.key() == "Escape" {
        small::hide_tooltips();
    }
    let is_done =
        lists::press(event, target) || dialogs::press(event, target) || small::press(event, target);
    if is_done {
        event.prevent_default();
    }
}

fn type_into(event: &Event, field: &Field) {
    // Letters that are still being put together are not what somebody wants to say.
    if part(event, "isComposing").is_some_and(|composing| composing.is_truthy()) {
        return;
    }
    small::settle();
    lists::type_into(field);
    if let Some(form) = live::form_of(field) {
        live::answer_while_typing(&form, is(field, "select, [type=checkbox], [type=radio]"));
    }
}

/// Nobody looks at the page, nobody is there, or somebody signs out: no microphone stays open, and
/// no record is read into a room that somebody has left.
fn be_silent() {
    dictation::stop_everything();
    voice::stop_everything();
}

/// The page came into view or went out of it.
fn look_away() {
    if document().hidden() {
        be_silent();
    } else {
        connection::check_now();
        time::tick();
    }
}
