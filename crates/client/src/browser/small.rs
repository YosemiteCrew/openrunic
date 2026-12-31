//! Printing, copying, counting letters, and other things one attribute asks for.

use std::cell::RefCell;

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{Clipboard, Element, HtmlElement, KeyboardEvent};

use super::dialogs::{self, Place};
use super::fields::Field;
use super::page::{
    Label, Timer, all, announce, around, attempt, begin, document, first, is, mark, named, part,
    says, window, write,
};
use super::{Arrival, connection};
use crate::text::{length, trimmed};

/// How long a button says that something is copied, in milliseconds.
const COPIED_FOR: f64 = 2000.0;

thread_local! {
    static COPIED: RefCell<Option<(Label, Option<Timer>)>> = const { RefCell::new(None) };
}

/// Counts what is in the fields, makes room for it, and looks which buttons need some of it.
pub fn settle() {
    let document = document();
    for counter in all(&document, "[data-counter]") {
        if let Some(field) = named(&document, &says(&counter, "data-counter")) {
            count(&counter, field.unchecked_ref());
        }
    }
    for button in all(&document, "[data-needs]") {
        let field = named(&document, &says(&button, "data-needs"));
        let text = |field: &HtmlElement| field.unchecked_ref::<Field>().value().unwrap_or_default();
        let blank = field.filter(|field| trimmed(&text(field)).is_empty());
        if let Some(field) = &blank
            && is(&button, ":focus")
        {
            // A button that cannot be pressed loses the focus, and this is where it goes on.
            attempt(field.focus());
        }
        mark(&button, "disabled", blank.is_some());
    }
    let growing = all(&document, "textarea[data-grow]");
    // Where the stylesheet can do it, it does.
    if !growing.is_empty()
        && !web_sys::css::supports_with_value("field-sizing", "content").unwrap_or(false)
    {
        for field in growing {
            let style = field.style();
            attempt(style.set_property("height", "auto"));
            let borders = field.offset_height() - field.client_height();
            let height = field.scroll_height() + borders;
            attempt(style.set_property("height", &format!("{height}px")));
        }
    }
}

fn count(counter: &HtmlElement, field: &Field) {
    let used = length(&field.value().unwrap_or_default());
    let most: Option<usize> = says(field, "maxlength").parse().ok();
    match most {
        Some(most) => write(counter, &format!("{used} / {most}")),
        None => write(counter, &used.to_string()),
    }
    mark(counter, "data-full", most.is_some_and(|most| used >= most));
}

/// Says whether what somebody pressed was one of these.
pub fn click(target: &Element) -> bool {
    if around(target, "[data-print]").is_some() {
        attempt(window().print());
    } else if around(target, "[data-check]").is_some() {
        connection::check_now();
    } else if let Some(button) = around(target, "[data-copy]") {
        copy(button);
    } else if let Some(button) = around(target, "[data-dismiss]") {
        if let Some(message) = message_of(&button) {
            dismiss(&message);
        }
    } else {
        return false;
    }
    true
}

/// The message that a button takes away.
fn message_of(button: &HtmlElement) -> Option<HtmlElement> {
    match says(button, "data-dismiss").as_str() {
        "" => around(button, "[data-dismiss-after], [role=status], [role=alert]"),
        other => named(&document(), other),
    }
}

/// Takes a message off the page, and leaves the focus in the page if it was in the message.
pub fn dismiss(message: &HtmlElement) {
    let place = Place::note();
    message.remove();
    dialogs::settle(&Arrival::default(), place);
}

/// Takes every message off the page that somebody could take away. The next page brings its own,
/// and if it says the same in the same place, nobody would hear it a second time.
pub fn clear_messages() {
    let document = document();
    let buttons = all(&document, "[data-dismiss]");
    let messages = buttons.iter().filter_map(message_of);
    for message in messages.chain(all(&document, "[data-dismiss-after]")) {
        message.remove();
    }
}

fn copy(button: HtmlElement) {
    let Some(source) = named(&document(), &says(&button, "data-copy")) else {
        return;
    };
    let value = source.unchecked_ref::<Field>().value();
    let text = value.or_else(|| source.text_content()).unwrap_or_default();
    begin(async move {
        // It is missing where a page came over a connection that anybody can read.
        let is_copied = match part(&window().navigator(), "clipboard") {
            Some(clipboard) => {
                let clipboard: Clipboard = clipboard.unchecked_into();
                let copying = JsFuture::from(clipboard.write_text(trimmed(&text)));
                copying.await.is_ok()
            }
            None => false,
        };
        if is_copied {
            let words = says(&button, "data-copied");
            announce(&words);
            drop(COPIED.take());
            let label = Label::set(&button, words);
            let over = Timer::after(COPIED_FOR, || drop(COPIED.take()));
            COPIED.set(Some((label, over)));
        } else if let Some(selection) = attempt(window().get_selection()).flatten() {
            // Marked, so that the keys for copying do the rest.
            attempt(selection.select_all_children(&source));
        }
    });
}

/// Enter in a field where it sends what is written, with the button that would send it.
pub fn press(event: &KeyboardEvent, target: &Element) -> bool {
    if event.key() != "Enter" || event.shift_key() || !is(target, "textarea[data-enter]") {
        return false;
    }
    if let Some(form) = target.unchecked_ref::<Field>().form() {
        let button = first(&form, "button:not([type=button], [type=reset])");
        if button
            .as_ref()
            .is_none_or(|button| !is(button, ":disabled"))
        {
            attempt(form.request_submit_with_submitter(button.as_ref()));
        }
    }
    true
}

/// Hides the explanation that is open, for somebody who wants to see what is under it.
pub fn hide_tooltips() {
    for tooltip in all(&document(), "[role=tooltip]") {
        if is_open(&tooltip) {
            mark(&tooltip, "data-closed", true);
        }
    }
}

/// An explanation that was hidden can open again once pointer and focus have left it.
pub fn look_at_tooltips() {
    for tooltip in all(&document(), "[role=tooltip][data-closed]") {
        if !is_open(&tooltip) {
            mark(&tooltip, "data-closed", false);
        }
    }
}

fn is_open(tooltip: &HtmlElement) -> bool {
    let parent = tooltip.parent_element();
    parent.is_some_and(|parent| is(&parent, ":hover, :focus-within"))
}
