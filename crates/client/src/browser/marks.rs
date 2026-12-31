//! What a page shows while something is on its way.

use std::cell::RefCell;

use web_sys::{HtmlElement, HtmlFormElement};

use super::page::{Label, Timer, all, announce, around, document, first, remove, says, set, unsay};

/// After how long something that is on its way is shown to be, and after how long it is said, in
/// milliseconds.
const SLOW: f64 = 150.0;
const VERY_SLOW: f64 = 1000.0;

/// What can be closed, and the ways out of it that can be pressed.
const DIALOG: &str = "dialog[data-modal], [popover][data-modal]";
const WAYS_OUT: &str = "[data-close]:not([aria-disabled])";

/// A form that is being sent, and the button that sent it.
struct Marked {
    form: HtmlFormElement,
    button: Option<HtmlElement>,
    label: Option<Label>,
    /// Whether it changes something. Then its dialog stays until the answer is there: whoever pressed `Keep the
    /// payment` meanwhile would believe that nothing has happened.
    is_change: bool,
    shut: Vec<HtmlElement>,
}

thread_local! {
    static MARKED: RefCell<Vec<Marked>> = const { RefCell::new(Vec::new()) };
}

impl Marked {
    fn put_on(&mut self) {
        set(&self.form, "aria-busy", "true");
        if let Some(button) = &self.button {
            set(button, "aria-disabled", "true");
            let words = button.get_attribute("data-busy");
            self.label = words.map(|words| Label::set(button, words));
        }
        let dialog = self.dialog().filter(|_| self.is_change);
        self.shut = dialog
            .map(|dialog| all(&dialog, WAYS_OUT))
            .unwrap_or_default();
        for way_out in &self.shut {
            set(way_out, "aria-disabled", "true");
        }
    }

    /// The dialog that the form stands in, or its button, or that stands in the form.
    fn dialog(&self) -> Option<HtmlElement> {
        let of_button = self
            .button
            .as_ref()
            .and_then(|button| around(button, DIALOG));
        of_button
            .or_else(|| around(&self.form, DIALOG))
            .or_else(|| first(&self.form, DIALOG))
    }

    fn take_off(&mut self) {
        self.label = None;
        remove(&self.form, "aria-busy");
        if let Some(button) = &self.button {
            remove(button, "aria-disabled");
        }
        for way_out in self.shut.drain(..) {
            remove(&way_out, "aria-disabled");
        }
    }
}

/// Says on a form that it is being sent, for as long as this is kept.
pub struct Busy(HtmlFormElement);

impl Busy {
    pub fn set(form: &HtmlFormElement, button: Option<&HtmlElement>, is_change: bool) -> Self {
        let mut marked = Marked {
            form: form.clone(),
            button: button.cloned(),
            label: None,
            is_change,
            shut: Vec::new(),
        };
        marked.put_on();
        MARKED.with_borrow_mut(|every| every.push(marked));
        Self(form.clone())
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        MARKED.with_borrow_mut(|every| {
            for mut marked in every.extract_if(.., |marked| marked.form == self.0) {
                marked.take_off();
            }
        });
    }
}

/// Whether a form is being sent.
pub fn is_busy(form: &HtmlFormElement) -> bool {
    MARKED.with_borrow(|every| every.iter().any(|marked| marked.form == *form))
}

/// Whether something is being changed in this dialog, and nobody knows yet what becomes of it.
pub fn keeps(dialog: &HtmlElement) -> bool {
    MARKED.with_borrow(|every| {
        let is_it = |marked: &Marked| marked.is_change && marked.dialog().as_ref() == Some(dialog);
        every.iter().any(is_it)
    })
}

/// Changes the page while none of these marks are on it, and puts them back. A page from the server
/// has none, so it would take them off and somebody could send the form a second time.
pub fn without<T>(change: impl FnOnce() -> T) -> T {
    MARKED.with_borrow_mut(|every| every.iter_mut().for_each(Marked::take_off));
    let result = change();
    MARKED.with_borrow_mut(|every| every.iter_mut().for_each(Marked::put_on));
    result
}

/// Shows after a moment that something is on its way and says so after another one, for as long as
/// this is kept.
pub struct Slow {
    _shown: Option<Timer>,
    _said: Option<Timer>,
}

impl Slow {
    pub fn start() -> Self {
        let shown = Timer::after(SLOW, || {
            if let Some(root) = document().document_element() {
                set(&root, "data-loading", "");
            }
        });
        let said = Timer::after(VERY_SLOW, || {
            if let Some(body) = document().body() {
                announce(&says(&body, "data-wait"));
            }
        });
        Self {
            _shown: shown,
            _said: said,
        }
    }
}

impl Drop for Slow {
    fn drop(&mut self) {
        if let Some(root) = document().document_element() {
            remove(&root, "data-loading");
        }
        if let Some(body) = document().body() {
            unsay(&says(&body, "data-wait"));
        }
    }
}
