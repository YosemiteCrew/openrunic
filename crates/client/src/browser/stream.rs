//! An answer that is shown while it is still being written.

use std::cell::RefCell;

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AbortController, Document, Element, HtmlElement, HtmlFormElement, HtmlTemplateElement,
    ReadableStreamDefaultReader, Response,
};

use super::asking::{IN_PIECES, ask, parse};
use super::dialogs::Place;
use super::fields::{Change, Field, empty, sent};
use super::marks::{Busy, Slow};
use super::page::{
    all, around, attempt, begin, bring_into_view, document, first, focused, mark, named, says,
};
use super::visit::{self, Visit};
use super::{Arrival, as_a_whole, change, connection, presence, settle};
use crate::navigation::Reason;
use crate::pieces::Pieces;

#[wasm_bindgen]
extern "C" {
    /// What a reader gives: the bytes that have arrived, or that there are no more.
    type Chunk;
    #[wasm_bindgen(method, getter)]
    fn done(this: &Chunk) -> bool;
    #[wasm_bindgen(method, getter)]
    fn value(this: &Chunk) -> Option<js_sys::Uint8Array>;
}

/// An answer that is arriving. There is one at a time to a question, and beside it one to what opens or closes the panel
/// with the conversation: what was asked goes on while nobody looks at it.
struct Arriving {
    /// The number of its visit.
    number: u32,
    stop: AbortController,
    form: HtmlFormElement,
    /// Pieces that only count if it ends early, and how it has to end for that.
    if_it_ends: Vec<(String, HtmlTemplateElement)>,
}

impl Drop for Arriving {
    fn drop(&mut self) {
        self.stop.abort();
    }
}

thread_local! {
    static ARRIVING: RefCell<Vec<Arriving>> = const { RefCell::new(Vec::new()) };
}

/// The button that stops an answer is only there while one to a question arrives.
pub fn prepare(page: &Document) {
    let is_arriving = is_arriving(is_question);
    for button in all(page, "[data-stop]") {
        mark(&button, "hidden", !is_arriving);
    }
}

/// Sends a form whose answer can come in pieces. A question ends the answer to the one before, and what opens or closes a
/// panel ends only what did that before it.
pub fn ask_for(
    form: &HtmlFormElement,
    button: Option<HtmlElement>,
    address: String,
    body: JsValue,
) {
    let asks = is_question(form);
    end(Some("stopped"), |before| is_question(&before.form) == asks);
    let Some(stop) = attempt(AbortController::new()) else {
        return;
    };
    let signal = stop.signal();
    let marks = (Busy::set(form, button.as_ref(), false), Slow::start());
    let visit = Visit {
        body: Some(body),
        form: Some(form.clone()),
        sent: sent(form),
        // What opens with the answer gives the focus back to it when it closes.
        pressed: focused().or(button),
        ..Visit::to(address, Reason::Sent)
    };
    let arriving = Arriving {
        number: visit.number,
        stop,
        form: form.clone(),
        if_it_ends: Vec::new(),
    };
    ARRIVING.with_borrow_mut(|every| every.push(arriving));
    prepare(&document());
    visit::somebody_asks(&visit);
    begin(async move {
        let body = visit.body.as_ref();
        let answer = ask(&visit.address, body, Some(IN_PIECES), Some(&signal)).await;
        drop(marks);
        let is_it = |arriving: &Arriving| arriving.number == visit.number;
        match answer {
            _ if signal.aborted() => {}
            Ok(answer) if is_in_pieces(&answer) => {
                empty(&visit.sent);
                let is_whole = show(&visit, &answer).await;
                if !signal.aborted() {
                    end((!is_whole).then_some("lost"), is_it);
                    if !is_whole {
                        connection::check().await;
                    }
                }
            }
            // A page like any other, or no answer at all.
            answer => {
                let answer = visit::read(&visit, answer).await;
                if !signal.aborted() {
                    end(None, is_it);
                    visit::take_in_beside(&visit, answer).await;
                }
            }
        }
    });
}

fn is_in_pieces(answer: &Response) -> bool {
    let header = answer.headers().get(IN_PIECES);
    answer.ok() && header.is_ok_and(|header| header.is_some())
}

/// Puts the pieces on the page as they arrive. Says whether all of them did.
async fn show(visit: &Visit, answer: &Response) -> bool {
    let Some(body) = answer.body() else {
        return true;
    };
    let reader: ReadableStreamDefaultReader = body.get_reader().unchecked_into();
    let mut pieces = Pieces::default();
    while let Ok(chunk) = JsFuture::from(reader.read()).await {
        let chunk: Chunk = chunk.unchecked_into();
        if chunk.done() {
            return true;
        }
        let bytes = chunk.value().map(|bytes| bytes.to_vec());
        for piece in pieces.take(&bytes.unwrap_or_default()) {
            let page = attempt(parse(&piece));
            let template = page.and_then(|page| first(&page, "template"));
            if let Some(template) = template {
                take(visit, template.unchecked_into());
            }
        }
    }
    false
}

fn take(visit: &Visit, template: HtmlTemplateElement) {
    let when = says(&template, "data-when");
    if when.is_empty() {
        apply(&template, Some(visit));
        return;
    }
    ARRIVING.with_borrow_mut(|every| {
        let mut every = every.iter_mut();
        if let Some(arriving) = every.find(|arriving| arriving.number == visit.number) {
            arriving.if_it_ends.push((when, template));
        }
    });
}

/// Puts a piece on the page. `visit` is what it answers, and `None` when that is over.
fn apply(template: &HtmlTemplateElement, visit: Option<&Visit>) {
    let document = document();
    let target = named(&document, &says(template, "data-into"));
    let Some(target) = target.filter(|_| !presence::is_over()) else {
        return;
    };
    let place = Place::note();
    let content = template.content();
    let is_added = says(template, "data-how") != "replace";
    as_a_whole(|| {
        if is_added {
            attempt(target.append_child(&content));
        } else if let Some(new) = attempt(target.clone_node()) {
            attempt(new.append_child(&content));
            change::change_children(&target, new.unchecked_ref(), &Change::default());
        }
    });
    let arrival = Arrival {
        opener: visit.and_then(|visit| visit.pressed.clone()),
        ..Arrival::default()
    };
    settle(&arrival, place);
    // Without the program the browser begins the next page there. What went away for the first question may have
    // been longer than what has come, and whoever asked from the end of the page would find themselves below it.
    let begins_here =
        |form: &HtmlFormElement| says(form, "action").ends_with(&format!("#{}", target.id()));
    let form = visit.and_then(|visit| visit.form.as_ref());
    if is_added
        && form.is_some_and(begins_here)
        && let Some(new) = target.last_element_child()
    {
        bring_into_view(&new);
    }
}

/// These answers are over. `early` says why, if they are not complete.
fn end(early: Option<&str>, which: impl Fn(&Arriving) -> bool) {
    let over: Vec<Arriving> = ARRIVING.with_borrow_mut(|every| {
        let over = every.extract_if(.., |arriving| which(arriving));
        over.collect()
    });
    for mut arriving in over {
        for (when, piece) in std::mem::take(&mut arriving.if_it_ends) {
            if Some(when.as_str()) == early {
                apply(&piece, None);
            }
        }
        let had_focus = first(&document(), "[data-stop]:focus").is_some();
        prepare(&document());
        // The button that was pressed is gone, and the next question is written there.
        let field = first(&arriving.form, "textarea, input:not([type=hidden])");
        if let Some(field) = field.filter(|_| had_focus) {
            attempt(field.focus());
        }
    }
}

/// Says whether an answer is arriving whose form is like this.
pub fn is_arriving(form: impl Fn(&HtmlFormElement) -> bool) -> bool {
    ARRIVING.with_borrow(|every| every.iter().any(|arriving| form(&arriving.form)))
}

/// Somebody goes to another page and does not wait for the rest of an answer, unless its form is kept:
/// then the conversation goes on beside the next page.
pub fn leave() {
    end(Some("stopped"), |arriving| {
        around(&arriving.form, "[data-keep]").is_none()
    });
}

/// Another page is there. An answer whose form is gone has nowhere to arrive any more. A piece can take
/// its form away as well, such as the button that opens a panel, and then the rest still comes.
pub fn look_for_form() {
    end(Some("stopped"), |arriving| !arriving.form.is_connected());
}

/// Says whether somebody pressed the button that stops the answer to a question.
pub fn click(target: &Element) -> bool {
    let is_stop = around(target, "[data-stop]").is_some();
    if is_stop {
        end(Some("stopped"), |arriving| is_question(&arriving.form));
    }
    is_stop
}

/// What somebody writes in a form.
fn texts(form: &HtmlFormElement) -> Vec<HtmlElement> {
    all(form, "textarea, [type=text]")
}

/// Whether somebody asks something with this form. One without a text only opens or closes something.
fn is_question(form: &HtmlFormElement) -> bool {
    !texts(form).is_empty()
}

/// Whether there is nothing to ask: nobody has written anything but spaces.
pub fn is_blank(form: &HtmlFormElement) -> bool {
    is_question(form)
        && texts(form).iter().all(|field| {
            let text = field.unchecked_ref::<Field>().value();
            crate::text::trimmed(&text.unwrap_or_default()).is_empty()
        })
}
