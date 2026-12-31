//! What opens in front of a page or beside it, and where the focus is.

use std::cell::{Cell, RefCell};

use wasm_bindgen::prelude::*;
use web_sys::{
    Element, Event, FocusOptions, HtmlDialogElement, HtmlElement, KeyboardEvent, MouseEvent, Node,
    ToggleEvent,
};

use super::page::{
    all, around, attempt, children, document, first, focused, is, named, part, remove, says, set,
};
use super::{Arrival, lists, live, marks};
use crate::keys::Pressed;
use crate::matching::{Neighbour, next_home};

/// What somebody can press or write into with the keyboard.
const CONTROLS: &str = "a[href], button, input:not([type=hidden]), select, textarea, summary, \
                        [tabindex]:not([tabindex='-1'])";

/// What speaks up by itself. It is never put out of reach, because then nobody would hear it.
const HEARD: &str = "[role=status], [role=alert], [role=log], output, [aria-live], \
                     [data-connection], [data-client]";

/// Something the page has opened, and where the focus goes when it closes.
#[derive(Clone)]
struct Opened {
    element: HtmlElement,
    opener: Option<HtmlElement>,
}

thread_local! {
    static OPENED: RefCell<Vec<Opened>> = const { RefCell::new(Vec::new()) };
    /// What is out of reach because something stands in front of it.
    static SHUT: RefCell<Vec<HtmlElement>> = const { RefCell::new(Vec::new()) };
    /// Whether the pointer went down beside a dialog. Somebody who marks a text in it and lets go
    /// outside does not want to close it.
    static WAS_PRESSED_BESIDE: Cell<bool> = const { Cell::new(false) };
}

/// The dialog or drawer in front of everything else, if there is one.
fn front() -> Option<HtmlElement> {
    let mut open = all(
        &document(),
        "dialog[data-modal][open], [popover][data-modal]",
    );
    open.retain(|element| is(element, "dialog") || is(element, ":popover-open"));
    // What the browser itself has opened stands in front of what the page has.
    let by_browser = |element: &&HtmlElement| is_by_browser(element);
    let foremost = open.iter().rfind(by_browser).or(open.last());
    foremost.cloned()
}

fn is_by_browser(element: &Element) -> bool {
    is(element, ":modal") || is(element, ":popover-open")
}

/// Where the focus was before the page changed, and what stood around it.
#[derive(Default)]
pub struct Place {
    focused: Option<HtmlElement>,
    around: Vec<Level>,
}

/// An element and the ones it stood among.
struct Level {
    parent: Element,
    among: Vec<Element>,
    at: usize,
}

impl Place {
    pub fn note() -> Self {
        Self::of(focused())
    }

    /// The same for something that has just lost the focus.
    fn of(focused: Option<HtmlElement>) -> Self {
        let mut around = Vec::new();
        let mut inner: Option<Element> = focused.clone().map(Into::into);
        while let Some(element) = inner {
            let Some(parent) = element.parent_element() else {
                break;
            };
            let among = children(&parent);
            let at = among.iter().position(|child| *child == element);
            inner = Some(parent.clone());
            around.push(Level {
                parent,
                among,
                at: at.unwrap_or_default(),
            });
        }
        Self { focused, around }
    }

    /// Where the focus goes when what had it is gone.
    fn next(&self) -> Option<HtmlElement> {
        let level = self
            .around
            .iter()
            .find(|level| level.parent.is_connected())?;
        let neighbours: Vec<Neighbour> = level
            .among
            .iter()
            .map(|child| Neighbour {
                stays: child.parent_element().as_ref() == Some(&level.parent) && is_shown(child),
                is_control: is(child, CONTROLS),
            })
            .collect();
        let next = next_home(&neighbours, level.at).and_then(|place| level.among.get(place));
        let next = next.unwrap_or(&level.parent);
        (!is(next, "body, html")).then(|| next.clone().unchecked_into())
    }
}

/// Whether somebody can see that it has the focus. A place where something may appear takes no room
/// while it is empty. A control may take none and be drawn by what stands around it.
fn is_shown(element: &Element) -> bool {
    let area = element.get_bounding_client_rect();
    (area.width() > 0.0 && area.height() > 0.0)
        || (is(element, CONTROLS) && element.get_client_rects().length() > 0)
}

fn can_have_focus(element: &HtmlElement) -> bool {
    element.is_connected() && !is(element, ":disabled, [inert], [inert] *") && is_shown(element)
}

/// Gives an element the focus. Something that nobody can press gets it for as long as it has it.
fn give_focus(element: &HtmlElement, stays_in_view: bool) {
    let options = FocusOptions::new();
    options.set_prevent_scroll(stays_in_view);
    attempt(element.focus_with_options(&options));
    if focused().as_ref() != Some(element) {
        set(element, "tabindex", "-1");
        attempt(element.focus_with_options(&options));
    }
}

/// Leads somebody to a place on the page, as the browser does with an address that names one.
pub fn go_to(place: &HtmlElement) {
    place.scroll_into_view();
    if can_have_focus(place) {
        give_focus(place, true);
    }
}

/// Closes the dialogs and menus the browser has opened over a page that is about to change. The
/// browser gives the focus back to what opened them.
pub fn close_what_the_browser_opened() {
    for element in all(&document(), "dialog[open], [popover]") {
        if is(&element, ":modal") {
            element.unchecked_ref::<HtmlDialogElement>().close();
        } else if is(&element, ":popover-open") {
            attempt(element.hide_popover());
        }
    }
}

/// Puts everything within reach again.
pub fn open_up() {
    for element in SHUT.take() {
        element.set_inert(false);
    }
}

/// Puts everything but what is in front out of reach.
fn shut_the_rest() {
    open_up();
    let Some(front) = front().filter(|front| !is(front, ":modal")) else {
        return;
    };
    let mut shut = Vec::new();
    if let Some(body) = document().body() {
        shut_around(&body, &front, &mut shut);
    }
    SHUT.set(shut);
}

fn shut_around(element: &Element, front: &HtmlElement, shut: &mut Vec<HtmlElement>) {
    for child in children(element) {
        let child: HtmlElement = child.unchecked_into();
        if child == *front || is(&child, HEARD) || child.inert() {
            continue;
        }
        if child.contains(Some(front)) || first(&child, HEARD).is_some() {
            shut_around(&child, front, shut);
        } else {
            child.set_inert(true);
            shut.push(child);
        }
    }
}

/// Looks at what the page has opened and closed, and puts the focus where it belongs.
pub fn settle(arrival: &Arrival, place: Place) {
    let mut now = all(&document(), "dialog[data-modal][open], [data-panel]");
    now.retain(|element| !is(element, ":modal"));
    let (new, closed) = OPENED.with_borrow_mut(|opened| {
        let is_open = |known: &mut Opened| now.contains(&known.element);
        let mut before = std::mem::take(opened);
        let closed: Vec<Opened> = before.extract_if(.., |known| !is_open(known)).collect();
        let is_new = |element: &&HtmlElement| before.iter().all(|known| known.element != **element);
        // What opened it may have been in the dialog that it takes the place of.
        let opener = arrival.opener.clone();
        let opener = opener.filter(|opener| same_again(opener).is_some());
        let opener = opener.or_else(|| closed.first()?.opener.clone());
        let new: Vec<Opened> = now
            .iter()
            .filter(is_new)
            .map(|element| Opened {
                element: element.clone(),
                opener: opener.clone(),
            })
            .collect();
        before.extend(new.iter().cloned());
        *opened = before;
        (new, closed)
    });
    dress_drawers();
    shut_the_rest();

    // A page that is loaded with a panel beside it has not opened it for anybody just now.
    let new = new.into_iter().map(|opened| opened.element);
    let new = new.filter(|element| arrival.opener.is_some() || is(element, "dialog"));
    let front = front();
    let whole: Node = match &front {
        Some(front) => front.clone().into(),
        None => document().into(),
    };
    if let Some(element) = new.last() {
        // Somebody may have been writing in it since before the program was there.
        let focused = super::page::focused();
        if !focused.is_some_and(|focused| element.contains(Some(&focused))) {
            give_focus(&first(&element, "[autofocus]").unwrap_or(element), false);
        }
        return;
    }
    // Whoever closes a dialog goes on where they were, whatever the page below would like.
    let openers = closed.into_iter().filter_map(|closed| closed.opener);
    let opener = openers
        .filter_map(|opener| same_again(&opener))
        .find(can_have_focus);
    // A panel that was open before has the focus when somebody goes into it, and not with every page beside it.
    let wanted = || {
        arrival
            .takes_focus
            .then(|| first(&whole, "[autofocus]:not([data-panel] *)"))
            .flatten()
    };
    if let Some(element) = opener.or_else(|| wanted().filter(can_have_focus)) {
        give_focus(&element, false);
        return;
    }
    let Some(focused) = &place.focused else {
        return;
    };
    if let Some(focused) = same_again(focused).filter(can_have_focus) {
        if super::page::focused().as_ref() != Some(&focused) {
            give_focus(&focused, true);
        }
        return;
    }
    // A part of the page may have led it on already, as a button does that waits for the text of a field.
    if super::page::focused().is_some_and(|now| whole.contains(Some(&now)) && can_have_focus(&now))
    {
        return;
    }
    let next = (!arrival.is_another_page).then(|| place.next()).flatten();
    let next = next.filter(|next| whole.contains(Some(next)) && can_have_focus(next));
    if let Some(next) = next.or(front).or_else(|| first(&document(), "main")) {
        give_focus(&next, true);
    }
}

/// The element itself, or the one that has its `id` now.
fn same_again(element: &HtmlElement) -> Option<HtmlElement> {
    if element.is_connected() {
        return Some(element.clone());
    }
    let id = element.id();
    (!id.is_empty()).then(|| named(&document(), &id)).flatten()
}

/// Closes what the page has opened, the way it says that it is closed.
fn close(element: &HtmlElement) -> bool {
    match first(element, "[data-close]") {
        Some(way_out) => {
            way_out.click();
            true
        }
        None => false,
    }
}

/// Whether the pointer is beside what stands in front of the page.
fn is_beside(front: &HtmlElement, event: &MouseEvent, target: &Element) -> bool {
    let is_on_it = front.is_same_node(Some(target));
    if !is_by_browser(front) {
        // Everything beside it is out of reach, so only what stands around it can be hit.
        return !is_on_it && target.contains(Some(front));
    }
    // What is beside a dialog the browser has opened belongs to the dialog as well.
    let place = front.get_bounding_client_rect();
    let (x, y) = (f64::from(event.client_x()), f64::from(event.client_y()));
    let is_inside =
        (place.left()..=place.right()).contains(&x) && (place.top()..=place.bottom()).contains(&y);
    is_on_it && !is_inside
}

/// The pointer went down.
pub fn note_press(event: &MouseEvent, target: &Element) {
    WAS_PRESSED_BESIDE.set(front().is_some_and(|front| is_beside(&front, event, target)));
}

/// Says whether a click was one beside a dialog or on a button that opens one.
pub fn click(event: &MouseEvent, target: &Element) -> bool {
    // Safari gives the focus to no button that somebody clicks, and it goes back to whatever has it now. A key that
    // stands for the button leaves it where somebody was writing.
    let opens = around(target, "button[popovertarget], button[commandfor]");
    if let Some(button) = opens.filter(|_| event.detail() > 0) {
        attempt(button.focus());
    }
    if let Some(button) = around(target, "button[commandfor]") {
        return command(&button);
    }
    let Some(front) = front().filter(|front| says(front, "closedby") == "any") else {
        return false;
    };
    if !WAS_PRESSED_BESIDE.get() || !is_beside(&front, event, target) {
        return false;
    }
    if !is_by_browser(&front) {
        return close(&front);
    }
    // A browser that knows `closedby` does it itself.
    let dialog: &HtmlDialogElement = front.unchecked_ref();
    if part(dialog, "closedBy").is_none() {
        dialog.close();
    }
    false
}

/// Does what `command` says in a browser that does not know it yet.
fn command(button: &HtmlElement) -> bool {
    let dialog = named(&document(), &says(button, "commandfor"));
    let dialog = dialog.and_then(|dialog| dialog.dyn_into::<HtmlDialogElement>().ok());
    let Some(dialog) = dialog else {
        return false;
    };
    if part(button, "command").is_some() {
        return false;
    }
    match says(button, "command").as_str() {
        "show-modal" if !dialog.open() => {
            attempt(dialog.show_modal());
        }
        "close" | "request-close" => dialog.close(),
        _ => return false,
    }
    true
}

/// The keys that close something, go round in it, or press something from anywhere.
pub fn press(event: &KeyboardEvent, target: &Element) -> bool {
    let key = event.key();
    let front = front();
    match key.as_str() {
        "Escape" => match &front {
            Some(front) => !is_by_browser(front) && close(front),
            None => around(target, "[data-panel]").is_some_and(|panel| close(&panel)),
        },
        "Tab" => front.is_some_and(|front| go_round(&front, event.shift_key())),
        _ => {
            let pressed = Pressed {
                key: &key,
                ctrl: event.ctrl_key(),
                meta: event.meta_key(),
                alt: event.alt_key(),
                shift: event.shift_key(),
            };
            let is_typing = is(target, "input, textarea, select, [contenteditable]");
            let mut elements = all(&document(), "[data-key]").into_iter();
            // What a dialog stands in front of cannot be pressed. The key that opened it closes it.
            let is_within_reach = |element: &HtmlElement| match &front {
                Some(front) => front.contains(Some(element)) || opens(element, front),
                None => true,
            };
            let element = elements.find(|element| {
                pressed.is(&says(element, "data-key"), is_typing) && is_within_reach(element)
            });
            let Some(element) = element else {
                return false;
            };
            match front.filter(|front| opens(&element, front)) {
                _ if event.repeat() => {}
                Some(front) => front.unchecked_ref::<HtmlDialogElement>().close(),
                None => element.click(),
            }
            true
        }
    }
}

fn opens(button: &HtmlElement, dialog: &HtmlElement) -> bool {
    !dialog.id().is_empty() && says(button, "commandfor") == dialog.id()
}

/// Keeps the Tab key inside what is in front.
fn go_round(front: &HtmlElement, backwards: bool) -> bool {
    let mut stops = all(front, CONTROLS);
    stops.retain(|stop| !is(stop, "[tabindex='-1']") && can_have_focus(stop));
    let focused = focused().filter(|focused| front.contains(Some(focused)));
    let (end, other_end) = if backwards {
        (stops.first(), stops.last())
    } else {
        (stops.last(), stops.first())
    };
    let is_in_the_middle = focused.is_some()
        && focused.as_ref() != end
        && !(backwards && focused.as_ref() == Some(front));
    if is_in_the_middle && end.is_some() {
        return false;
    }
    give_focus(other_end.unwrap_or(front), false);
    true
}

/// While a drawer is open it is a dialog, and the rest of the time it is the navigation.
fn dress_drawers() {
    for drawer in all(&document(), "[popover][data-modal]") {
        if is(&drawer, ":popover-open") {
            set(&drawer, "role", "dialog");
            set(&drawer, "aria-modal", "true");
        }
    }
}

/// The browser has opened a drawer.
pub fn opened(element: &Element) {
    if is(element, "[popover][data-modal]") && is(element, ":popover-open") {
        dress_drawers();
        shut_the_rest();
        if let Some(stop) = first(element, CONTROLS) {
            give_focus(&stop, false);
        }
    }
}

/// The browser is about to close a drawer. The rest of the page has to be within reach before it
/// gives the focus back.
pub fn closing(element: &Element, event: &Event) {
    let is_closing = event.unchecked_ref::<ToggleEvent>().new_state() == "closed";
    if is_closing && is(element, "[popover][data-modal]") {
        remove(element, "role");
        remove(element, "aria-modal");
        open_up();
    }
}

/// The browser has closed a dialog.
pub fn closed(dialog: &HtmlElement) {
    if marks::keeps(dialog) {
        // It does not always ask first. Nobody knows yet what becomes of what was sent in it, so it stands there again.
        let place = Place::of(focused());
        set(dialog, "open", "");
        settle(&Arrival::default(), place);
        return;
    }
    let is_known = |opened: &Vec<Opened>| opened.iter().any(|known| known.element == *dialog);
    if OPENED.with_borrow(is_known) {
        // The page has opened this one. A browser that knows `closedby` closes it after a press beside
        // it, and does not know that the page has a way of its own to say so.
        let focused = focused().unwrap_or_else(|| dialog.clone());
        settle(&Arrival::default(), Place::of(Some(focused)));
        close(dialog);
    } else if is(dialog, "dialog[data-modal]") {
        // Whoever opens it again finds it as the page made it.
        for form in super::fields::reset(dialog) {
            live::answer_while_typing(&form, true);
        }
        live::catch_up(true);
        lists::start_again();
    }
}
