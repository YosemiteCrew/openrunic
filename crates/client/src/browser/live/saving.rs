//! Forms that save themselves. What somebody types into one is sent until the server has it, and
//! nobody gets away from the page before that without saying that they want to.

use std::cell::RefCell;

use js_sys::Reflect;
use wasm_bindgen::prelude::*;
use web_sys::{Document, Event, HtmlElement, HtmlFormElement};

use super::{Live, forms, is_kept, look, question, save, send, with};
use crate::browser::fields::reset;
use crate::browser::marks::{Slow, is_busy};
use crate::browser::page::{Listener, all, around, attempt, document, first, remove, window};
use crate::browser::visit::{self, Answer, Visit};
use crate::browser::{dialogs, presence};

/// The words for a text that the server may not have.
const UNSAVED: &str = "[data-unsaved]";

/// What a page has in it that keeps a text.
const KEEPS: &str = "[data-keeps]";

thread_local! {
    /// Where somebody goes as soon as everything is saved.
    static WANTED: RefCell<Option<(Visit, Slow)>> = const { RefCell::new(None) };
    static QUESTION: Listener = Listener::new(|event| ask_before_leaving(&event));
}

pub fn saves(form: &HtmlFormElement) -> bool {
    form.has_attribute("data-saves")
}

/// The forms with something in them that the server may not have, apart from the one that is being
/// sent.
fn unsaved(sent: Option<&HtmlFormElement>) -> Vec<HtmlFormElement> {
    forms(|live| {
        let is_open = live.is_behind || live.is_in_trouble || is_busy(&live.form);
        is_open && saves(&live.form) && live.form.is_connected() && sent != Some(&live.form)
    })
}

/// Whether nothing would get lost if this page came now.
pub fn is_ready_for(visit: &Visit) -> bool {
    let sent = visit.form.as_ref();
    !keeps_a_text(sent) && unsaved(sent).is_empty()
}

/// Goes where somebody wants to go as soon as everything is saved. Only the last place counts.
pub fn leave_for(visit: Visit) {
    // The form that is being sent has everything in it.
    save(|live| visit.form.as_ref() != Some(&live.form));
    WANTED.set(Some((visit, Slow::start())));
    go_on();
}

/// Goes there now if everything is saved. When it cannot be saved the page stays, and whoever wanted
/// to go hears why.
pub fn go_on() {
    let Some((visit, slow)) = WANTED.take() else {
        return;
    };
    if keeps_a_text(visit.form.as_ref()) {
        visit::stay();
        return;
    }
    let unsaved = unsaved(visit.form.as_ref());
    let Some(form) = unsaved.first() else {
        visit::go_now(visit);
        return;
    };
    if !forms(|live| unsaved.contains(&live.form) && live.is_on_its_way()).is_empty() {
        WANTED.set(Some((visit, slow)));
        return;
    }
    visit::stay();
    say_why(form);
}

/// The page stays because of this form. Whoever wanted something else hears why.
fn say_why(form: &HtmlFormElement) {
    if let Some(words) = first(form, UNSAVED) {
        remove(&words, "hidden");
        dialogs::go_to(&words);
    }
}

/// Says what would get lost if this page came now, and whether there is anything.
pub fn is_in_the_way_of(visit: &Visit) -> bool {
    let unsaved = unsaved(visit.form.as_ref());
    unsaved.first().inspect(|form| say_why(form)).is_some()
}

/// Writes down whether the server has what was in a form that saves itself, and has the page say so
/// when nobody has answered.
pub fn hear(visit: &Visit, answer: &Answer) {
    let Some(form) = visit.form.as_ref().filter(|form| saves(form)) else {
        return;
    };
    let status = answer.status();
    let is_in_trouble = status.is_none_or(|status| status >= 400);
    with(form, |live| {
        live.is_in_trouble = is_in_trouble;
        live.is_behind |= status.is_none();
    });
    if status.is_none() {
        for words in all(form, UNSAVED) {
            remove(&words, "hidden");
        }
    }
    if is_in_trouble {
        watch(form);
    }
}

/// There may be something in this form from now on that has to be saved before the browser leaves.
pub fn watch(form: &HtmlFormElement) {
    if saves(form) {
        ask_first();
    }
}

/// Looks whether the page that has come is the only place where a text is.
pub fn settle() {
    if keeps_a_text(None) {
        ask_first();
    }
}

/// Whether the page has a text in it that nobody else has, because it could not be saved when it was sent. The form that
/// is being sent may be the one with the text.
fn keeps_a_text(sent: Option<&HtmlFormElement>) -> bool {
    first(&document(), KEEPS).is_some() && !sent.is_some_and(has_kept)
}

/// Whether this is the form of a page that keeps a text.
pub fn has_kept(form: &HtmlFormElement) -> bool {
    first(form, KEEPS).is_some()
}

/// Whether this page and the one on the screen both keep a text. The one that comes later has all of it.
pub fn is_kept_anew(page: &Document) -> bool {
    keeps_a_text(None) && first(page, KEEPS).is_some()
}

/// A text that a page has kept was refused, and stands in its own form again. Nobody else has it.
pub fn hold() {
    for form in all(&document(), "form[data-saves]") {
        let form = form.unchecked_into();
        with(&form, |live| live.is_in_trouble = true);
        watch(&form);
    }
}

/// Whether a form is on its way whose text comes back when nobody is signed in any more.
pub fn is_coming_back() -> bool {
    let kept = all(&document(), "form [name=kept]").into_iter();
    let mut forms = kept.filter_map(|field| around(&field, "form"));
    forms.any(|form| is_busy(form.unchecked_ref()))
}

/// Has the browser ask from now on when there is something to lose. It hears the same listener once, however often it is
/// told of it.
fn ask_first() {
    QUESTION.with(|question| {
        let question = question.as_ref().unchecked_ref();
        attempt(window().add_event_listener_with_callback("beforeunload", question))
    });
}

/// Somebody has pressed a link. If it says that what is not saved is to be given up, the fields are as
/// the page had made them.
pub fn give_up(link: &HtmlElement) {
    if around(link, "[data-discard]").is_some() {
        for form in unsaved(None) {
            reset(&form);
            look(|every| every.retain(|live| live.form != form));
        }
    }
}

/// Whether there is something on the page that could not be saved.
pub fn is_in_trouble() -> bool {
    !forms(|live| live.is_in_trouble && live.form.is_connected()).is_empty()
}

/// The browser is about to leave a page with something that the server has not said it has. It asks in
/// its own words. When the time is over nobody is asked, because nobody is there and the screen has to
/// go dark.
fn ask_before_leaving(event: &Event) {
    if !presence::is_over() && (keeps_a_text(None) || !unsaved(None).is_empty()) {
        // The server may have it before somebody has read the question.
        save(|live| live.is_behind);
        event.prevent_default();
        // An older browser asks only when this says something.
        attempt(Reflect::set(
            event,
            &"returnValue".into(),
            &"unsaved".into(),
        ));
    }
}

/// The browser leaves, and nothing waits for an answer any more. It takes with it what was not sent
/// yet, or may not be saved, and delivers that by itself. Says whether it has taken all of it, which is
/// no word from the server: a text still counts as one that may not be saved.
pub fn hand_over() -> bool {
    if presence::is_over() {
        return true;
    }
    let mut left = unsaved(None);
    left.extend(forms(|live: &Live| {
        live.waiting.is_some() && is_kept(&live.form) && !saves(&live.form)
    }));
    let mut has_all = true;
    for form in left {
        let Some(visit) = question(&form, Vec::new()) else {
            continue;
        };
        let body = visit.body.as_ref().map(JsCast::unchecked_ref);
        let navigator = window().navigator();
        let sent = navigator.send_beacon_with_opt_url_search_params(&visit.address, body);
        if attempt(sent) == Some(true) {
            // The page may be there for a while yet, and nothing goes out a second time.
            with(&form, |live| {
                live.waiting = None;
                live.next = None;
            });
        } else {
            // It takes 64 KiB at most, and some take nothing. The page sends it as long as it is there. Nobody is asked
            // about anything but a text, so for a setting the screen does not have to wait either.
            has_all &= !saves(&form);
            send(&form, true);
        }
    }
    has_all
}
