//! What every other part needs to read the page and to change it.

use std::future::Future;

use wasm_bindgen::prelude::*;
use web_sys::{
    Document, Element, Event, HtmlElement, Node, NodeList, ScrollIntoViewOptions,
    ScrollLogicalPosition, Window,
};

/// What this program puts into the page itself. The server knows nothing about it, so a new page
/// must not take it away.
pub const OURS: &str = "data-client";

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(thread_local_v2, js_name = window)]
    static WINDOW: Window;
    #[wasm_bindgen(thread_local_v2, js_name = document)]
    static DOCUMENT: Document;

    /// Something with elements inside: a page, an element, or the content of a template.
    type Whole;
    #[wasm_bindgen(method, js_name = querySelector)]
    fn query_selector(this: &Whole, selector: &str) -> Option<HtmlElement>;
    #[wasm_bindgen(method, js_name = querySelectorAll)]
    fn query_selector_all(this: &Whole, selector: &str) -> NodeList;
}

pub fn window() -> Window {
    WINDOW.with(Window::clone)
}

pub fn document() -> Document {
    DOCUMENT.with(Document::clone)
}

/// The first element inside `whole` that the selector describes. Selectors are constants of this
/// program and never text from a page, because a wrong one is an error in the browser.
pub fn first(whole: &Node, selector: &str) -> Option<HtmlElement> {
    whole.unchecked_ref::<Whole>().query_selector(selector)
}

/// Every element inside `whole` that the selector describes, in the order of the page.
pub fn all(whole: &Node, selector: &str) -> Vec<HtmlElement> {
    nodes(&whole.unchecked_ref::<Whole>().query_selector_all(selector))
        .into_iter()
        .map(JsCast::unchecked_into)
        .collect()
}

pub fn nodes(list: &NodeList) -> Vec<Node> {
    (0..list.length())
        .filter_map(|place| list.item(place))
        .collect()
}

/// The element that an attribute such as `data-into="#results"` names.
pub fn named(whole: &Document, reference: &str) -> Option<HtmlElement> {
    whole
        .get_element_by_id(reference.trim_start_matches('#'))
        .map(JsCast::unchecked_into)
}

/// The nearest element around this one, or itself, that the selector describes.
pub fn around(element: &Element, selector: &str) -> Option<HtmlElement> {
    attempt(element.closest(selector))
        .flatten()
        .map(JsCast::unchecked_into)
}

/// Whether a selector describes this element. A browser that does not know one yet, such as
/// `:popover-open`, has nothing that it could describe.
pub fn is(element: &Element, selector: &str) -> bool {
    element.matches(selector).unwrap_or(false)
}

/// What an attribute says, which is nothing when it is not there.
pub fn says(element: &Element, attribute: &str) -> String {
    element.get_attribute(attribute).unwrap_or_default()
}

pub fn set(element: &Element, attribute: &str, value: &str) {
    if element.get_attribute(attribute).as_deref() != Some(value) {
        attempt(element.set_attribute(attribute, value));
    }
}

pub fn remove(element: &Element, attribute: &str) {
    attempt(element.remove_attribute(attribute));
}

/// Sets or takes away an attribute that says something by being there.
pub fn mark(element: &Element, attribute: &str, is_so: bool) {
    if is_so {
        set(element, attribute, "");
    } else {
        remove(element, attribute);
    }
}

/// Writes a text, unless it is there already: a screen reader reads out what is written again.
pub fn write(element: &Element, text: &str) {
    if element.text_content().as_deref() != Some(text) {
        element.set_text_content(Some(text));
    }
}

/// The element with the focus. A page where nothing has it says that its body does.
pub fn focused() -> Option<HtmlElement> {
    document()
        .active_element()
        .filter(|element| !is(element, "body, html"))
        .map(JsCast::unchecked_into)
}

/// The elements directly inside this one.
pub fn children(element: &Element) -> Vec<Element> {
    let children = element.children();
    (0..children.length())
        .filter_map(|place| children.item(place))
        .collect()
}

/// Something a browser may not have, such as the clipboard of its navigator.
pub fn part(whole: &JsValue, name: &str) -> Option<JsValue> {
    let part = js_sys::Reflect::get(whole, &name.into()).ok()?;
    (!part.is_undefined() && !part.is_null()).then_some(part)
}

/// The words of a button, replaced for a while. Dropping this puts back what was there.
pub struct Label {
    button: HtmlElement,
    words: String,
    before: Vec<Node>,
}

impl Label {
    pub fn set(button: &HtmlElement, words: String) -> Self {
        let before = nodes(&button.child_nodes());
        write(button, &words);
        Self {
            button: button.clone(),
            words,
            before,
        }
    }
}

impl Drop for Label {
    fn drop(&mut self) {
        // The page may have said something else in the meantime.
        if self.button.text_content().as_ref() == Some(&self.words) {
            let before = self.before.iter().collect();
            self.button.replace_children_with_node(&before);
        }
    }
}

/// Scrolls as far as it takes to have an element in the window, and not at all if it is there.
pub fn bring_into_view(element: &Element) {
    let nearest = ScrollIntoViewOptions::new();
    nearest.set_block(ScrollLogicalPosition::Nearest);
    element.scroll_into_view_with_scroll_into_view_options(&nearest);
}

/// Has the browser load the page again. Its own way of doing that would send a form a second time if
/// the page is the answer to one.
pub fn load_again() {
    let location = window().location();
    let address = [location.pathname(), location.search()].map(attempt);
    attempt(location.replace(&address.map(Option::unwrap_or_default).concat()));
}

/// Goes on when something the browser was asked to do has not worked, and says so in its console.
pub fn attempt<T>(result: Result<T, JsValue>) -> Option<T> {
    result
        .map_err(|reason| web_sys::console::error_1(&reason))
        .ok()
}

/// Stops the program when the browser refuses something a page cannot do without. What happens
/// then is written in [`super::clear_up`].
pub fn insist<T>(result: Result<T, JsValue>) -> T {
    result.unwrap_or_else(|reason| wasm_bindgen::throw_val(reason))
}

/// Lets something happen by itself that takes time.
pub fn begin(work: impl Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(work);
}

/// What the browser calls when something happens, for as long as it is kept.
pub type Listener = Closure<dyn Fn(Event)>;

/// Something that happens later, unless this is dropped before.
pub struct Timer {
    number: i32,
    _then: Closure<dyn FnMut()>,
}

impl Timer {
    pub fn after(milliseconds: f64, then: impl FnOnce() + 'static) -> Option<Self> {
        let then = Closure::once(then);
        // A browser counts in whole milliseconds, and runs a timer beyond its range at once.
        let milliseconds = milliseconds.clamp(0.0, 2_000_000_000.0).ceil() as i32;
        let number = attempt(
            window().set_timeout_with_callback_and_timeout_and_arguments_0(
                then.as_ref().unchecked_ref(),
                milliseconds,
            ),
        )?;
        Some(Self {
            number,
            _then: then,
        })
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        window().clear_timeout_with_handle(self.number);
    }
}

/// Now, in milliseconds.
pub fn now() -> f64 {
    js_sys::Date::now()
}

/// The place on the page where this program says what somebody could otherwise only see.
fn voice() -> Option<HtmlElement> {
    let document = document();
    let selector = "[data-client][role=status]";
    first(&document, selector).or_else(|| {
        let voice = attempt(document.create_element("div"))?;
        set(&voice, OURS, "");
        set(&voice, "role", "status");
        set(&voice, "class", "or-visually-hidden");
        attempt(document.body()?.append_child(&voice));
        Some(voice.unchecked_into())
    })
}

/// Takes back what was said when it is not true any more. Whoever reads the page through would still find it.
pub fn unsay(words: &str) {
    if let Some(voice) = voice().filter(|voice| voice.text_content().as_deref() == Some(words)) {
        write(&voice, "");
    }
}

/// Has a screen reader say something. The place has to be on the page before its words are, so
/// [`super::start`] calls this with nothing to say.
pub fn announce(words: &str) {
    let Some(voice) = voice() else { return };
    // The same words twice are no change, and nothing would be said the second time. A space that
    // nobody hears makes them one.
    let said = voice.text_content().unwrap_or_default();
    if said == words && !words.is_empty() {
        write(&voice, &format!("{words}\u{a0}"));
    } else {
        write(&voice, words);
    }
}
