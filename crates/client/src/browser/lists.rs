//! Lists somebody picks from with the keys while the focus stays in the field, and strips and lists
//! the arrow keys move along.

use std::cell::RefCell;

use js_sys::Reflect;
use wasm_bindgen::prelude::*;
use web_sys::{Document, Element, HtmlDialogElement, HtmlElement, KeyboardEvent, Node};

use super::fields::Field;
use super::live;
use super::page::{
    all, around, attempt, bring_into_view, document, first, is, mark, named, remove, says, set,
    write,
};
use crate::options::{Letters, Move, answering};
use crate::slash;
use crate::text::{length, trimmed};

/// The command somebody is typing, or has opened the list of commands for.
struct Typed {
    field: Field,
    typed: String,
    start: usize,
}

thread_local! {
    /// The `id` of the option somebody moved to since they typed last. Until they do, the first one
    /// is meant, whichever that is by then.
    static MOVED_TO: RefCell<String> = const { RefCell::new(String::new()) };
    static COMMAND: RefCell<Option<Typed>> = const { RefCell::new(None) };
}

/// One stop for the whole strip of tabs, and for a field with its list: the arrow keys lead to the rest. Without this
/// program the options are links and buttons like any other.
pub fn prepare(page: &Document) {
    for option in all(
        page,
        "[role=listbox] a[role=option], [role=listbox] button[role=option]",
    ) {
        set(&option, "tabindex", "-1");
    }
    for strip in all(page, "[role=tablist]") {
        if first(&strip, "[role=tab][aria-selected=true]").is_some() {
            for tab in all(&strip, "[role=tab]:not([aria-selected=true])") {
                set(&tab, "tabindex", "-1");
            }
        }
    }
}

/// Brings every list up to date with what is in its field.
pub fn settle() {
    for field in all(&document(), "[role=combobox][aria-controls]") {
        renew(&field, false);
    }
    draw_commands();
}

/// Somebody is done with a list. The next time it begins with its first option again.
pub fn start_again() {
    MOVED_TO.take();
    settle();
}

/// The focus came into a field. The list of a dialog that opens again may still be scrolled.
pub fn enter(field: &Element) {
    if is(field, "[role=combobox]") {
        renew(field.unchecked_ref(), true);
    }
}

/// Somebody typed.
pub fn type_into(field: &Field) {
    if is(field, "[role=combobox]") {
        MOVED_TO.take();
        renew(field, true);
    } else if field.has_attribute("data-slash") {
        MOVED_TO.take();
        let command = slash::command(&field.value().unwrap_or_default(), caret(field));
        COMMAND.set(command.map(|command| Typed {
            field: field.clone(),
            typed: command.typed,
            start: command.start,
        }));
        draw_commands();
    }
}

fn caret(field: &Field) -> usize {
    match field.selection_end() {
        Some(caret) => caret as usize,
        None => length(&field.value().unwrap_or_default()),
    }
}

/// A key was pressed. Says whether it was meant for a list. With Ctrl, Cmd or Alt it is one of the
/// browser's own, such as the one that goes back; Shift changes nothing here.
pub fn press(event: &KeyboardEvent, target: &Element) -> bool {
    if event.ctrl_key() || event.meta_key() || event.alt_key() {
        return false;
    }
    let key = event.key();
    if typed_in(target).is_some() {
        return press_in_commands(&key, target);
    }
    if is(target, "[role=combobox]") {
        return press_in_options(&key, target);
    }
    if let Some(tab) = around(target, "[role=tab]") {
        return press_on_tab(&key, &tab);
    }
    match around(target, "[data-arrows]") {
        Some(list) if !is(target, "input, select, textarea") => press_in_rows(&key, target, &list),
        _ => false,
    }
}

fn press_in_options(key: &str, field: &Element) -> bool {
    let Some(list) = named(&document(), &says(field, "aria-controls")) else {
        return false;
    };
    if key == "Enter" {
        if let Some(option) = active(field, &list).filter(|option| !is_too_old(field, option)) {
            pressable(&option).click();
        }
        return true;
    }
    Move::along_a_list(key).is_some_and(|way| go(way, field, &list))
}

/// Whether the server has found an option for something else than what is in the field by now. Whoever
/// types fast and presses Enter would get the wrong one. Somebody who has moved to it means it.
fn is_too_old(field: &Element, option: &HtmlElement) -> bool {
    let is_from_server =
        !field.has_attribute("data-filter") || around(option, "[data-found]").is_some();
    is_from_server
        && MOVED_TO.with_borrow(String::is_empty)
        && live::form_of(field.unchecked_ref()).is_some_and(|form| live::is_behind(&form))
}

/// Moves to another option and says whether there is a list to move in.
fn go(way: Move, field: &Element, list: &HtmlElement) -> bool {
    let options = shown(list);
    let at = active(field, list);
    let at = at.and_then(|at| options.iter().position(|option| *option == at));
    if let Some(option) = way
        .from(at, options.len())
        .and_then(|place| options.get(place))
    {
        MOVED_TO.set(option.id());
        activate(field, list, Some(option), true);
    }
    true
}

fn press_on_tab(key: &str, tab: &HtmlElement) -> bool {
    let (Some(way), Some(strip)) = (Move::along_a_strip(key), around(tab, "[role=tablist]")) else {
        return false;
    };
    let tabs = all(&strip, "[role=tab]:not([aria-disabled=true])");
    let at = tabs.iter().position(|other| other == tab);
    let next = way.from(at, tabs.len()).filter(|next| Some(*next) != at);
    let Some(next) = next.and_then(|next| tabs.get(next)) else {
        return false;
    };
    attempt(next.focus());
    next.click();
    true
}

fn press_in_rows(key: &str, target: &Element, list: &HtmlElement) -> bool {
    let Some(way) = Move::along_a_list(key) else {
        return false;
    };
    let rows: Vec<HtmlElement> = super::page::children(list)
        .iter()
        .map(|row| pressable(row.unchecked_ref()))
        .filter(|row| is(row, "a, button"))
        .collect();
    let at = rows.iter().position(|row| row.contains(Some(target)));
    if let Some(row) = way.from(at, rows.len()).and_then(|place| rows.get(place)) {
        attempt(row.focus());
    }
    true
}

/// The options that can be chosen now.
fn shown(list: &HtmlElement) -> Vec<HtmlElement> {
    all(
        list,
        "[role=option]:not([hidden], [hidden] *, [aria-disabled=true])",
    )
}

/// The option that Enter would choose.
fn active(field: &Element, list: &HtmlElement) -> Option<HtmlElement> {
    let id = says(field, "aria-activedescendant");
    shown(list).into_iter().find(|option| option.id() == id)
}

fn activate(field: &Element, list: &HtmlElement, option: Option<&HtmlElement>, is_moving: bool) {
    for other in all(list, "[role=option]") {
        let is_it = Some(&other) == option;
        set(
            &other,
            "aria-selected",
            if is_it { "true" } else { "false" },
        );
    }
    let Some(option) = option else {
        remove(field, "aria-activedescendant");
        return;
    };
    set(field, "aria-activedescendant", &option.id());
    if is_moving {
        // The browser keeps the focus in view, and this is not where the focus is.
        bring_into_view(option);
    }
}

fn renew(field: &HtmlElement, is_moving: bool) {
    let Some(list) = named(&document(), &says(field, "aria-controls")) else {
        return;
    };
    if field.has_attribute("data-filter") {
        let typed = field.unchecked_ref::<Field>().value().unwrap_or_default();
        let may_stand_apart = says(field, "data-filter") == "apart";
        filter(&list, trimmed(&typed), |entries, typed| {
            let entries = entries.iter().map(|entry| {
                // The wrong page is soon left again, whereas what a button does is done, and a file stays on the
                // device.
                let letters = if may_stand_apart && entry.is_page {
                    Letters::Apart
                } else {
                    Letters::Together
                };
                (&*entry.label, &*entry.words, letters)
            });
            answering(entries, typed)
        });
    }
    let options = shown(&list);
    let moved_to = MOVED_TO.with_borrow(Clone::clone);
    let option = options.iter().find(|option| option.id() == moved_to);
    activate(field, &list, option.or(options.first()), is_moving);
}

/// What an option can be found by, and what choosing it leads to.
struct Entry {
    label: String,
    /// More words.
    words: String,
    /// Whether it leads to a page, and neither does something nor saves a file.
    is_page: bool,
}

/// Shows the options that answer what was typed, and says how many do. `answer` says which ones, by
/// their place, and in which order.
fn filter(list: &HtmlElement, typed: &str, answer: impl Fn(&[Entry], &str) -> Vec<usize>) -> usize {
    let mut parents: Vec<Element> = Vec::new();
    for option in all(list, "[role=option]") {
        let parent = option.parent_element();
        parents.extend(parent.filter(|parent| !parents.contains(parent)));
    }
    // A group can be empty until the server has filled it.
    let groups = all(list, "[role=group]").into_iter().map(Element::from);
    let empty: Vec<Element> = groups.filter(|group| !parents.contains(group)).collect();
    parents.extend(empty);

    let mut count = 0;
    for parent in parents {
        let options: Vec<HtmlElement> = super::page::children(&parent)
            .into_iter()
            .filter(|child| is(child, "[role=option]"))
            .map(JsCast::unchecked_into)
            .collect();
        // The server has chosen these itself, and may know them by a name that is not on the page.
        let found = if parent.has_attribute("data-found") {
            options.len()
        } else {
            choose_among(&parent, &options, typed, &answer)
        };
        let group = around(&parent, "[role=group]");
        if let Some(group) = group.filter(|group| list.contains(Some(group))) {
            mark(&group, "hidden", found == 0);
            if let Some(counter) = first(&group, "[data-count]") {
                write(&counter, &found.to_string());
            }
        }
        count += found;
    }
    let behind = || {
        let next = list.next_element_sibling()?;
        is(&next, "[data-none]").then(|| next.unchecked_into())
    };
    if let Some(none) = first(list, "[data-none]").or_else(behind) {
        mark(&none, "hidden", count > 0);
        if let Some(words) = first(&none, "[data-typed]") {
            write(&words, typed);
        }
    }
    count
}

/// Does that for the options of one parent, and says how many answer.
fn choose_among(
    parent: &Element,
    options: &[HtmlElement],
    typed: &str,
    answer: &impl Fn(&[Entry], &str) -> Vec<usize>,
) -> usize {
    let given = in_given_order(options);
    let entry = |option: &HtmlElement| Entry {
        label: label(option),
        words: says(option, "data-words"),
        is_page: is(&pressable(option), "a:not([download])"),
    };
    let entries: Vec<Entry> = given.iter().map(entry).collect();
    let found = answer(&entries, typed);
    for (place, option) in given.iter().enumerate() {
        mark(option, "hidden", !found.contains(&place));
    }
    put_in_order(parent, options, &given, &found);
    found.len()
}

fn label(option: &HtmlElement) -> String {
    match option.get_attribute("data-label") {
        Some(label) => label,
        None => trimmed(&option.text_content().unwrap_or_default()).to_owned(),
    }
}

/// Where the page put an option, written down on the element where nothing else sees it, because an
/// earlier ranking may have moved it.
const PLACE: &str = "openrunicPlace";

/// The page has changed, so every option stands where it says.
pub fn forget_order(whole: &Node) {
    for option in all(whole, "[role=option]") {
        attempt(Reflect::delete_property(&option, &PLACE.into()));
    }
}

fn in_given_order(options: &[HtmlElement]) -> Vec<HtmlElement> {
    let place = |option: &HtmlElement| Reflect::get(option, &PLACE.into()).ok()?.as_f64();
    let places: Option<Vec<f64>> = options.iter().map(place).collect();
    let mut order: Vec<(f64, HtmlElement)> = match places {
        Some(places) => places.into_iter().zip(options.iter().cloned()).collect(),
        None => (0_u32..)
            .map(f64::from)
            .zip(options.iter().cloned())
            .collect(),
    };
    order.sort_by(|(one, _), (other, _)| one.total_cmp(other));
    for (place, option) in &order {
        attempt(Reflect::set(option, &PLACE.into(), &(*place).into()));
    }
    order.into_iter().map(|(_, option)| option).collect()
}

/// Puts what was found first, in its order, and what was not behind it.
fn put_in_order(parent: &Element, current: &[HtmlElement], given: &[HtmlElement], found: &[usize]) {
    let others = (0..given.len()).filter(|place| !found.contains(place));
    let order: Vec<&HtmlElement> = found
        .iter()
        .copied()
        .chain(others)
        .filter_map(|place| given.get(place))
        .collect();
    if order.iter().copied().eq(current.iter()) {
        return;
    }
    let behind = current.last().and_then(|last| last.next_sibling());
    for option in order {
        attempt(parent.insert_before(option, behind.as_ref()));
    }
}

/// What a choice presses: the link or the button in the option, or the option itself.
fn pressable(option: &HtmlElement) -> HtmlElement {
    let inside = (!is(option, "a, button")).then(|| first(option, "a[href], button"));
    inside.flatten().unwrap_or_else(|| option.clone())
}

/// Somebody pressed something. Says whether it was an option that this has chosen for them.
pub fn choose(target: &Element) -> bool {
    let Some(option) = around(target, "[role=option]") else {
        return false;
    };
    if option.has_attribute("data-insert") && insert(&option) {
        return true;
    }
    if let Some(dialog) = around(&option, "dialog").filter(|dialog| is(dialog, ":modal")) {
        // First, because what the option leads to may want the focus.
        dialog.unchecked_ref::<HtmlDialogElement>().close();
    }
    let way = pressable(&option);
    if way.contains(Some(target)) {
        // It is being pressed already.
        return false;
    }
    way.click();
    true
}

/// The pointer moves over an option.
pub fn point_at(target: &Element) {
    let option = around(
        target,
        "[role=option]:not([aria-selected=true], [aria-disabled=true])",
    );
    let Some((option, list)) = option.and_then(|option| {
        let list = around(&option, "[role=listbox]")?;
        Some((option, list))
    }) else {
        return;
    };
    let mut fields = all(&document(), "[aria-controls]").into_iter();
    if let Some(field) = fields.find(|field| says(field, "aria-controls") == list.id()) {
        MOVED_TO.set(option.id());
        activate(&field, &list, Some(&option), false);
    }
}

/// Opens the whole list of commands with the button beside the field.
pub fn open_commands(target: &Element) -> bool {
    let Some(button) = around(target, "[data-slash-open]") else {
        return false;
    };
    if let Some(field) = named(&document(), &says(&button, "data-slash-open")) {
        attempt(field.focus());
        let field: Field = field.unchecked_into();
        MOVED_TO.take();
        COMMAND.set(Some(Typed {
            start: caret(&field),
            typed: String::new(),
            field,
        }));
        draw_commands();
    }
    true
}

/// What is typed behind the slash in this field, if somebody is typing a command there.
fn typed_in(field: &Element) -> Option<String> {
    COMMAND.with_borrow(|command| {
        let command = command.as_ref()?;
        let is_here = command.field.is_same_node(Some(field));
        is_here.then(|| command.typed.clone())
    })
}

fn press_in_commands(key: &str, field: &Element) -> bool {
    let Some(list) = named(&document(), &says(field, "data-slash")) else {
        return false;
    };
    match key {
        "Escape" => {
            COMMAND.take();
            draw_commands();
            true
        }
        "Enter" => active(field, &list).is_some_and(|option| insert(&option)),
        "ArrowDown" => go(Move::Next, field, &list),
        "ArrowUp" => go(Move::Previous, field, &list),
        _ => false,
    }
}

/// Puts the text of a command where the slash was, and then presses what is in the option. Says
/// whether a command was being typed.
fn insert(option: &HtmlElement) -> bool {
    let Some(Typed { field, start, .. }) = COMMAND.take() else {
        return false;
    };
    let text = field.value().unwrap_or_default();
    let (text, caret) = slash::insert(&text, start, caret(&field), &says(option, "data-insert"));
    attempt(field.focus());
    field.fill(&text, Some(caret));
    draw_commands();
    let way = pressable(option);
    if way != *option {
        way.click();
    }
    true
}

/// Shows the commands that answer what is typed behind the slash, and hides the list when nobody
/// is typing one.
fn draw_commands() {
    let document = document();
    for field in all(&document, "[data-slash]") {
        let Some(list) = named(&document, &says(&field, "data-slash")) else {
            continue;
        };
        let typed = typed_in(&field);
        let mut found = String::new();
        // First of all, because an option in a hidden list is none that could be marked.
        mark(&list, "hidden", typed.is_none());
        let mut counters = all(&document, "[data-found]").into_iter();
        let counter = counters
            .find(|counter| says(counter, "data-found").trim_start_matches('#') == list.id());
        if let Some(typed) = &typed {
            let count = filter(&list, typed, |entries, typed| {
                let answers = |(_, entry): &(usize, &Entry)| {
                    slash::answers(&entry.words, &entry.label, typed)
                };
                let entries = entries.iter().enumerate().filter(answers);
                entries.map(|(place, _)| place).collect()
            });
            set(&field, "aria-controls", &list.id());
            let moved_to = MOVED_TO.with_borrow(Clone::clone);
            let options = shown(&list);
            let option = options.iter().find(|option| option.id() == moved_to);
            activate(&field, &list, option.or(options.first()), false);
            if let Some(counter) = &counter {
                let words = if count == 1 { "data-one" } else { "data-other" };
                found = says(counter, words).replace("{count}", &count.to_string());
            }
        } else {
            remove(&field, "aria-controls");
            remove(&field, "aria-activedescendant");
        }
        if let Some(counter) = &counter {
            write(counter, &found);
        }
    }
}
