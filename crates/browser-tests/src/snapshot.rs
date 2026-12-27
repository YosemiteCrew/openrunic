//! What is on a page at one moment: its elements, what they say, and where they are.

use crate::find::tidy;
use crate::told::{at, list};
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;

/// Where something is, in the pixels a stylesheet counts in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    /// From the left edge of the window.
    pub left: f64,
    /// From its upper edge.
    pub top: f64,
    /// How wide it is.
    pub width: f64,
    /// How high it is.
    pub height: f64,
}

impl Area {
    /// The smallest area with both in it.
    pub(crate) fn with(self, other: Self) -> Self {
        let left = self.left.min(other.left);
        let top = self.top.min(other.top);
        Self {
            left,
            top,
            width: (self.left + self.width).max(other.left + other.width) - left,
            height: (self.top + self.height).max(other.top + other.height) - top,
        }
    }

    /// Whether there is anything to see of it.
    pub(crate) fn has_size(&self) -> bool {
        self.width > 0.0 && self.height > 0.0
    }
}

/// One element or one piece of text.
struct Part {
    /// The browser's own number for it.
    node: i64,
    inside: Option<usize>,
    is_text: bool,
    /// Whether it has a place of its own, and does not only stand within a line.
    stands_apart: bool,
    /// What is written in it, as far as it can be seen.
    says: String,
    /// Whether it is drawn, and if so whether anything of it can be seen.
    can_be_seen: Option<bool>,
}

pub(crate) struct Snapshot {
    /// In the order they are read, so that whatever is inside something comes after it.
    parts: Vec<Part>,
}

impl Snapshot {
    /// The styles to ask the browser for: the two that hide something and leave its place, and the one
    /// that says whether something stands within a line. [`Self::read`] goes by this order.
    pub(crate) const STYLES: &[&str] = &["visibility", "opacity", "display"];

    /// Takes in what the browser tells. It gives lists of the same length, and numbers that stand
    /// for places in one list of words.
    pub(crate) fn read(told: &Value) -> Self {
        let strings = list(told, "/strings");
        let words = |place: &Value| {
            let place = place.as_u64().and_then(|place| usize::try_from(place).ok());
            let words = place.and_then(|place| strings.get(place));
            words.and_then(Value::as_str).unwrap_or_default()
        };
        let document = at(told, "/documents/0");
        // What is drawn: whether it has a size and is not hidden, whether it is transparent, and whether
        // it stands within a line.
        let drawn: HashMap<u64, [bool; 3]> = list(document, "/layout/nodeIndex")
            .iter()
            .zip(list(document, "/layout/bounds"))
            .zip(list(document, "/layout/styles"))
            .filter_map(|((part, bounds), styles)| {
                let has_size = ["/2", "/3"].iter().all(|length| {
                    at(bounds, length)
                        .as_f64()
                        .is_some_and(|length| length > 0.0)
                });
                let is_visible = words(at(styles, "/0")) == "visible";
                let is_transparent = words(at(styles, "/1")) == "0";
                let is_within_a_line = words(at(styles, "/2")) == "inline";
                let how = [has_size && is_visible, is_transparent, is_within_a_line];
                Some((part.as_u64()?, how))
            })
            .collect();
        // Whatever is inside something transparent cannot be seen either.
        let mut transparent: Vec<bool> = Vec::new();
        let mut parts: Vec<Part> = list(document, "/nodes/backendNodeId")
            .iter()
            .zip(list(document, "/nodes/parentIndex"))
            .zip(list(document, "/nodes/nodeType"))
            .zip(list(document, "/nodes/nodeName"))
            .zip(list(document, "/nodes/nodeValue"))
            .zip(0..)
            .map(|(((((node, inside), kind), name), says), number)| {
                let is_text = *kind == 3;
                let inside = inside.as_u64().and_then(|at| usize::try_from(at).ok());
                let how = drawn.get(&number);
                let name = words(name);
                // A box to tick is often transparent itself, and the stylesheet draws one in its place.
                let is_transparent = name != "INPUT" && how.is_some_and(|[_, is, _]| *is)
                    || inside.is_some_and(|at| transparent.get(at) == Some(&true));
                transparent.push(is_transparent);
                let can_be_seen = how.map(|[can_be, ..]| *can_be && !is_transparent);
                let says = match (is_text && can_be_seen == Some(true), name) {
                    (true, _) => words(says),
                    (false, "BR") => " ",
                    _ => "",
                };
                Part {
                    node: node.as_i64().unwrap_or_default(),
                    inside,
                    is_text,
                    stands_apart: !is_text && how.is_some_and(|[.., within_a_line]| !within_a_line),
                    says: says.to_owned(),
                    can_be_seen,
                }
            })
            .collect();
        // From the last to the first, so that everything is complete before it is added to what it is
        // inside of.
        for at in (0..parts.len()).rev() {
            let Some((before, [part, ..])) = parts.split_at_mut_checked(at) else {
                continue;
            };
            let Some(outer) = part.inside.and_then(|at| before.get_mut(at)) else {
                continue;
            };
            // Two buttons beside each other are not one word.
            let apart = if part.stands_apart { " " } else { "" };
            outer.says = format!("{apart}{}{apart}{}", part.says, outer.says);
            // Something without a box of its own is seen by what is inside it.
            if outer.can_be_seen.is_none() && part.can_be_seen == Some(true) {
                outer.can_be_seen = Some(true);
            }
        }
        Self { parts }
    }

    /// The innermost elements that say something of this kind and can be seen, with what they say.
    pub(crate) fn saying(&self, pattern: &Regex, scope: Option<i64>) -> Vec<(i64, String)> {
        let fits: Vec<bool> = self
            .parts
            .iter()
            .map(|part| !part.is_text && pattern.is_match(&tidy(&part.says)))
            .collect();
        let mut has_inner = vec![false; fits.len()];
        for (part, fits) in self.parts.iter().zip(&fits) {
            if let (true, Some(outer)) = (*fits, part.inside.and_then(|at| has_inner.get_mut(at))) {
                *outer = true;
            }
        }
        self.parts
            .iter()
            .zip(fits)
            .zip(has_inner)
            .filter(|((part, fits), has_inner)| {
                *fits && !has_inner && part.can_be_seen == Some(true) && self.is_in(part, scope)
            })
            .map(|((part, _), _)| (part.node, tidy(&part.says)))
            .collect()
    }

    /// What is written in an element, as far as it can be seen.
    pub(crate) fn says(&self, node: i64) -> String {
        let mut parts = self.parts.iter();
        let part = parts.find(|part| part.node == node);
        part.map(|part| tidy(&part.says)).unwrap_or_default()
    }

    /// Which place an element has on the page, or in another element. What a browser puts into a field by
    /// itself, such as the parts of a date, has none, and nothing is inside itself.
    pub(crate) fn place(&self, node: i64, scope: Option<i64>) -> Option<usize> {
        let place = self.parts.iter().position(|part| part.node == node)?;
        let part = self.parts.get(place)?;
        self.is_in(part, scope).then_some(place)
    }

    /// Whether anything of an element can be seen.
    pub(crate) fn shows(&self, node: i64) -> bool {
        self.parts
            .iter()
            .any(|part| part.node == node && part.can_be_seen == Some(true))
    }

    /// Everything that is written on the page.
    pub(crate) fn words(&self) -> String {
        self.parts
            .first()
            .map(|all| tidy(&all.says))
            .unwrap_or_default()
    }

    fn is_in(&self, part: &Part, scope: Option<i64>) -> bool {
        let Some(scope) = scope else {
            return true;
        };
        let mut outer = part.inside.and_then(|at| self.parts.get(at));
        while let Some(part) = outer {
            if part.node == scope {
                return true;
            }
            outer = part.inside.and_then(|at| self.parts.get(at));
        }
        false
    }
}
