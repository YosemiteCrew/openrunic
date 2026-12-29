//! Turns what is on the screen into what has arrived, and does not touch what is the same.

use std::hash::{DefaultHasher, Hash, Hasher};

use wasm_bindgen::prelude::*;
use web_sys::{Element, Node};

use super::fields::Change;
use super::page::{OURS, all, focused, insist, is, nodes, remove, says, set};
use crate::matching::{self, Child, Origin, origins};

/// The controls that say what a connection, a microphone or a voice is doing. The server cannot
/// know, so what the program wrote there stays.
const OUR_CONTROLS: &str = "[data-connection], [data-dictate], [data-read-aloud]";

/// Whether what is in an element stays although the page changes: in one of our controls, and in a
/// conversation the server does not repeat. What a page says for browsers without scripts was read
/// as text here and as elements there, and nobody sees either.
///
/// Where nothing is yet there is nothing to keep, and it begins with what has arrived.
fn keeps_its_content(element: &Element) -> bool {
    is(element, OUR_CONTROLS) || is(element, "[data-keep], noscript")
}

/// Turns `old`, which is on the page, into `new`, which has arrived. When nobody waits for it, messages
/// that still have their time stay.
pub fn change(old: &Element, new: &Element, why: &Change<'_>) {
    if old.is_equal_node(Some(new)) {
        return;
    }
    let keeps = old.has_child_nodes() && keeps_its_content(old) && keeps_its_content(new);
    change_attributes(old, new);
    if !keeps {
        change_children(old, new, why);
    }
}

pub fn change_attributes(old: &Element, new: &Element) {
    let is_ours = is(old, OUR_CONTROLS);
    let stays = |name: &str| is_ours && matches!(name, "hidden" | "data-status");
    for name in attributes(new) {
        if !stays(&name) {
            set(old, &name, &says(new, &name));
        }
    }
    for name in attributes(old) {
        let stays = stays(&name)
            || match name.as_str() {
                // The browser opened this dialog and has to close it itself, or everything else on
                // the page stays out of reach.
                "open" => is(old, "dialog:modal"),
                // Something that only has the focus because of it would lose it.
                "tabindex" => is(old, ":focus") && !is(old, FOCUSABLE),
                _ => false,
            };
        if !stays && !new.has_attribute(&name) {
            remove(old, &name);
        }
    }
}

/// What can have the focus without anybody saying so.
const FOCUSABLE: &str = "a[href], button, input, select, summary, textarea";

fn attributes(element: &Element) -> Vec<String> {
    let names = element.get_attribute_names();
    names.iter().filter_map(|name| name.as_string()).collect()
}

pub fn change_children(parent: &Element, new: &Element, why: &Change<'_>) {
    let mut old = nodes(&parent.child_nodes());
    old.retain(|node| !has(node, OURS));
    let mut new = nodes(&new.child_nodes());

    // Most pages differ in one place, so what is the same around it is put aside first.
    let is_same = |(old, new): &(&Node, &Node)| old.is_equal_node(Some(new));
    let front = old.iter().zip(&new).take_while(is_same).count();
    let mut before = old.drain(..front).next_back();
    new.drain(..front);
    let pairs = old.iter().rev().zip(new.iter().rev());
    let back = pairs.take_while(is_same).count();
    old.truncate(old.len() - back);
    new.truncate(new.len() - back);

    let is_clear = old.len() < 2 && new.len() < 2;
    let describe = |nodes: &[Node]| -> Vec<Child> {
        let children = nodes.iter();
        children.map(|node| describe(node, is_clear, why)).collect()
    };
    let focused = focused();
    let holding =
        focused.and_then(|focused| old.iter().position(|node| node.contains(Some(&focused))));
    let plan = origins(&describe(&old), &describe(&new), holding);

    for (place, node) in old.iter().enumerate() {
        let is_named = plan.contains(&Origin::Stays(place)) || plan.contains(&Origin::Moves(place));
        let has_time_left = !why.is_awaited && has(node, "data-dismiss-after");
        if !is_named && !has_time_left {
            insist(parent.remove_child(node));
        }
    }
    for (new, origin) in new.iter().zip(plan) {
        let node = match origin {
            Origin::New => new,
            Origin::Stays(place) | Origin::Moves(place) => match old.get(place) {
                Some(known) => {
                    become_new(known, new, why);
                    known
                }
                None => new,
            },
        };
        if !matches!(origin, Origin::Stays(_)) {
            let next = match &before {
                Some(before) => before.next_sibling(),
                None => parent.first_child(),
            };
            insist(parent.insert_before(node, next.as_ref()));
        }
        before = Some(node.clone());
    }
}

fn become_new(old: &Node, new: &Node, why: &Change<'_>) {
    match (old.dyn_ref::<Element>(), new.dyn_ref::<Element>()) {
        (Some(old), Some(new)) => change(old, new, why),
        _ => old.set_node_value(new.node_value().as_deref()),
    }
}

fn has(node: &Node, attribute: &str) -> bool {
    node.dyn_ref::<Element>()
        .is_some_and(|element| element.has_attribute(attribute))
}

/// Describes a child for [`origins`]. `is_clear` says that there is only one it could be, so that
/// its content does not have to be looked at.
fn describe(node: &Node, is_clear: bool, why: &Change<'_>) -> Child {
    let Some(element) = node.dyn_ref::<Element>() else {
        return Child {
            kind: node.node_name(),
            ..Child::default()
        };
    };
    let kind = element.local_name();
    // Read from the attribute, because a field that is called `id` hides the one of its form.
    let id = says(element, "id");
    let inside: Vec<String> = if id.is_empty() {
        all(element, "[id]")
            .iter()
            .map(|inside| says(inside, "id"))
            .collect()
    } else {
        Vec::new()
    };
    let content = if is_clear || !id.is_empty() || !inside.is_empty() {
        0
    } else {
        let mut hasher = DefaultHasher::new();
        element.outer_html().hash(&mut hasher);
        hasher.finish()
    };
    Child {
        id,
        purpose: match kind.as_str() {
            "form" => why.purpose(element.unchecked_ref()),
            _ => {
                let text = || element.text_content().unwrap_or_default();
                matching::purpose(&kind, |name| says(element, name), text)
            }
        },
        inside,
        content,
        kind,
    }
}
