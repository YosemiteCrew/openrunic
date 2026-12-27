//! The control somebody speaks into. What it decides is in [`crate::dictation`]; this shows it and
//! opens the microphone.

use std::cell::RefCell;

use wasm_bindgen::prelude::*;
use web_sys::{Element, HtmlElement};

use super::fields::Field;
use super::microphone::{self, Microphone};
use super::page::{all, around, attempt, begin, document, first, is, mark, named, says, write};
use crate::dictation::{Dictation, Hearing, Report, add, note};
use crate::service::Service;

/// What speech is made of or turned into text with.
#[derive(Clone, PartialEq)]
pub struct Speech {
    /// The language of the page around the control.
    pub language: String,
    /// The practice's own service, if there is one.
    pub service: Option<Service>,
    /// Where a pass for that service is given out, and who decides there where a stretch of speech
    /// ends.
    pub mint: String,
    pub turns: String,
}

impl Speech {
    pub fn of(control: &HtmlElement) -> Self {
        let language = around(control, "[lang]").map(|element| says(&element, "lang"));
        Self {
            language: language.unwrap_or_default(),
            service: Service::read(
                &says(control, "data-service"),
                &says(control, "data-agreement"),
                &says(control, "data-languages"),
            ),
            mint: says(control, "data-mint"),
            turns: says(control, "data-turns"),
        }
    }
}

struct Control {
    element: HtmlElement,
    /// Whose record it is about.
    record: String,
    speech: Speech,
    hearing: Hearing,
    state: Dictation,
    microphone: Option<Microphone>,
}

thread_local! {
    static CONTROLS: RefCell<Vec<Control>> = const { RefCell::new(Vec::new()) };
}

fn with<T>(element: &HtmlElement, act: impl FnOnce(&mut Control) -> T) -> Option<T> {
    CONTROLS.with_borrow_mut(|controls| {
        let mut controls = controls.iter_mut();
        controls
            .find(|control| control.element == *element)
            .map(act)
    })
}

/// Looks at which controls there are now, and what for. Whatever hears or speaks calls into the
/// browser when it is dropped, so that never happens while the controls are borrowed.
pub fn settle() {
    let elements = all(&document(), "[data-dictate]");
    let gone = CONTROLS.with_borrow_mut(|controls| {
        let gone = controls.extract_if(.., |control| !elements.contains(&control.element));
        gone.collect::<Vec<_>>()
    });
    drop(gone);
    for element in elements {
        let record = says(&element, "data-for");
        let mut speech = Speech::of(&element);
        speech.service = speech.service.filter(microphone::can_reach);
        let known = with(&element, |control| {
            let same = (control.record == record, control.speech == speech);
            // Another record, or another ear: nothing that was allowed for the one before counts.
            let open = (same != (true, true)).then(|| {
                control.state.revoke();
                control.microphone.take()
            });
            control.record.clone_from(&record);
            control.speech = speech.clone();
            (same, open.flatten())
        });
        let (same_record, same_speech) = match known {
            Some((same, open)) => {
                drop(open);
                same
            }
            None => {
                CONTROLS.with_borrow_mut(|controls| {
                    controls.push(Control {
                        element: element.clone(),
                        record,
                        speech: speech.clone(),
                        hearing: Hearing::Missing,
                        state: Dictation::default(),
                        microphone: None,
                    });
                });
                (false, false)
            }
        };
        if !same_speech {
            begin(ask_what_it_hears(element, speech));
        } else if !same_record {
            draw(&element);
        }
    }
}

async fn ask_what_it_hears(element: HtmlElement, speech: Speech) {
    let hearing = microphone::hearing(&speech).await;
    with(&element, |control| {
        // An answer about another language says nothing about this one.
        if control.speech == speech {
            control.hearing = hearing;
        }
    });
    draw(&element);
}

/// Closes every microphone. Nothing opens one again but a press.
pub fn stop_everything() {
    let open = CONTROLS.with_borrow_mut(|controls| {
        let close = |control: &mut Control| {
            control.state.revoke();
            (control.element.clone(), control.microphone.take())
        };
        controls.iter_mut().map(close).collect::<Vec<_>>()
    });
    for (element, microphone) in open {
        drop(microphone);
        draw(&element);
    }
}

/// Says whether somebody pressed one of the two buttons of such a control.
pub fn click(target: &Element) -> bool {
    let Some(element) = around(target, "[data-dictate]") else {
        return false;
    };
    if around(target, "[data-part=start]").is_some() {
        ask(&element);
    } else if around(target, "[data-part=stop]").is_some() {
        // What was said before the press still counts, so this ends when the last word is there.
        let open = with(&element, |control| {
            control.microphone.as_ref().map(Microphone::stop)
        });
        if let Some(stop) = open.flatten() {
            stop();
        }
    } else {
        return false;
    }
    true
}

fn ask(element: &HtmlElement) {
    let asked = with(element, |control| {
        let is_ready = control.hearing == Hearing::Ready;
        let session = is_ready.then(|| control.state.ask()).flatten()?;
        Some((session, control.speech.clone()))
    });
    let Some((session, speech)) = asked.flatten() else {
        return;
    };
    draw(element);
    let control = element.clone();
    let microphone = Microphone::open(&speech, move |report| hear(&control, session, report));
    // It may have said already that it cannot be opened.
    let left_over = with(element, |control| {
        if control.state.is_open() {
            control.microphone.replace(microphone)
        } else {
            Some(microphone)
        }
    });
    drop(left_over);
}

fn hear(element: &HtmlElement, session: u32, report: Report) {
    let heard = with(element, |control| {
        let words = control.state.report(session, report);
        let is_over = !control.state.is_open();
        (words, is_over.then(|| control.microphone.take()).flatten())
    });
    let Some((words, over)) = heard else { return };
    drop(over);
    if let Some(words) = words {
        write_down(element, &words);
    }
    draw(element);
}

/// Puts what was said where typed words would be. Sending it takes the same press as ever, because
/// a name or a number may have been heard wrongly.
fn write_down(control: &HtmlElement, words: &str) {
    if let Some(field) = named(&document(), &says(control, "data-dictate")) {
        let field: Field = field.unchecked_into();
        let limit = says(&field, "maxlength").parse().ok();
        let text = field.value().unwrap_or_default();
        field.fill(&add(&text, words, limit), None);
    }
}

fn draw(element: &HtmlElement) {
    let drawn = with(element, |control| {
        (
            note(control.hearing, control.speech.service.is_some()),
            control.hearing == Hearing::Ready,
            control.state.is_open(),
            control.state.says(),
            control.state.heard().to_owned(),
        )
    });
    let Some((note, is_ready, is_open, status, heard)) = drawn else {
        return;
    };
    mark(element, "hidden", note.is_none());
    let start = first(element, "[data-part=start]");
    let stop = first(element, "[data-part=stop]");
    if let (Some(start), Some(stop)) = (start, stop) {
        let (shown, hidden) = if is_open {
            (&stop, &start)
        } else {
            (&start, &stop)
        };
        mark(&start, "disabled", !is_ready);
        mark(shown, "hidden", false);
        if is(hidden, ":focus") {
            // One button takes the place of the other under somebody's finger.
            attempt(shown.focus());
        }
        mark(hidden, "hidden", true);
    }
    let sentence = |name: Option<&str>| name.map(|name| says(element, name)).unwrap_or_default();
    if let Some(place) = first(element, "[data-part=status]") {
        write(&place, &sentence(status));
    }
    if let Some(place) = first(element, "[data-part=note]") {
        write(&place, &sentence(note));
    }
    if let Some(place) = first(element, "[data-part=heard]") {
        mark(&place, "hidden", heard.is_empty());
        write(&place, &heard);
    }
}
